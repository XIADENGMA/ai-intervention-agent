"""R963 回归护栏：设置里写着支持的提示音格式，在浏览器报出的各种类型下都能上传。

背景：上传按钮写着“≤ 700 KB，mp3/wav/ogg/m4a/flac”，格式不对时的提示也说“请使用 mp3、
wav、ogg、m4a 或 flac”。``saveCustomSoundFromFile`` 只按 ``file.type`` 查一张 MIME 白名单，
可浏览器是按扩展名推出 ``file.type`` 的，而且各家说法不一：Chromium 的硬编码表
（``net/base/mime_util.cc`` 的 ``kPrimaryMappings``，优先于操作系统）把 ``.m4a`` 定为
``audio/x-m4a``，Safari 也是；Firefox 先问操作系统（``audio/x-m4a`` 或 ``audio/mp4``），问不到
时用自带表里的第一条 ``video/mp4``；FLAC 和 WAV 也有 ``audio/x-flac``、``audio/vnd.wave``。
白名单里只有 ``audio/mp4``，所以在 Chrome、Edge、Safari 里选一个 m4a 文件，得到的就是
“请使用……m4a……”。

现在白名单补上了这些类型，扩展名在支持的格式里也算数；真正的检查仍是后面的解码
（解码不了就报 ``decode_failed``）。这个模块在 Node 里运行真实的 ``notification-manager.js``，
只替换 FileReader、localStorage 和音频解码（``atob`` 用 Node 自带的；R1022 起页面直接从
data URI 里取字节，不再 ``fetch``，因为页面的 CSP 不许 ``fetch`` 一个 ``data:`` 地址）。
"""

from __future__ import annotations

import json
import shutil
import subprocess
import textwrap
import unittest
from pathlib import Path
from typing import Any

REPO_ROOT = Path(__file__).resolve().parents[1]
STATIC = REPO_ROOT / "src" / "ai_intervention_agent" / "static"
NOTIFICATION_MANAGER_JS = STATIC / "js" / "notification-manager.js"
LIMIT = 700 * 1024


def _node_available() -> bool:
    return shutil.which("node") is not None


def _save_all(files: list[dict[str, Any]]) -> list[Any]:
    script = textwrap.dedent(
        f"""
        const fs = require('fs');
        const vm = require('vm');
        const code = fs.readFileSync({str(NOTIFICATION_MANAGER_JS)!r}, 'utf8')
          + '\\nglobalThis.__notificationManager = notificationManager;';
        const store = {{}};
        const quiet = () => {{}};
        const sandbox = {{
          Audio: function Audio() {{}},
          Blob: function Blob() {{}},
          CustomEvent: function CustomEvent() {{}},
          Date, Error, JSON, Map, Math, Number, Object, Promise, RegExp, String,
          console: {{ debug: quiet, warn: quiet, error: quiet, info: quiet, log: quiet }},
          document: {{ title: 'AI Intervention Agent', addEventListener() {{}}, removeEventListener() {{}} }},
          localStorage: {{
            getItem(key) {{ return key in store ? store[key] : null; }},
            setItem(key, value) {{ store[key] = String(value); }},
            removeItem(key) {{ delete store[key]; }},
          }},
          navigator: {{ userAgent: 'node' }},
          FileReader: function FileReader() {{
            this.readAsDataURL = (file) => {{
              this.result = 'data:' + (file.type || 'application/octet-stream') + ';base64,AAAA';
              this.onload();
            }};
          }},
          atob: globalThis.atob,
          setInterval() {{ return 1; }},
          clearInterval() {{}},
          setTimeout(fn) {{ fn(); return 1; }},
          clearTimeout() {{}},
          dispatchEvent() {{}},
          isSecureContext: true,
        }};
        sandbox.window = sandbox;
        vm.createContext(sandbox);
        vm.runInContext(code, sandbox);
        const manager = sandbox.__notificationManager;
        manager.audioContext = {{ decodeAudioData: async () => ({{ duration: 1.5 }}) }};
        (async () => {{
          const out = [];
          for (const file of {json.dumps(files)}) {{
            const result = await manager.saveCustomSoundFromFile(file);
            out.push(result.success ? 'saved' : result.error);
          }}
          process.stdout.write(JSON.stringify(out));
        }})().catch((err) => {{ process.stderr.write(String(err && err.stack || err)); process.exit(1); }});
        """
    )
    proc = subprocess.run(
        ["node", "-e", script], capture_output=True, text=True, timeout=30, check=False
    )
    if proc.returncode != 0:
        raise AssertionError(proc.stderr)
    return json.loads(proc.stdout)


def _file(name: str, mime: str, size: int = 20_000) -> dict[str, Any]:
    return {"name": name, "type": mime, "size": size}


@unittest.skipUnless(_node_available(), "node runtime unavailable")
class TestTheNamedFormatsAreTaken(unittest.TestCase):
    def test_m4a_as_each_browser_reports_it(self) -> None:
        files = [
            _file(
                "chime.m4a", "audio/x-m4a"
            ),  # Chrome, Edge, Safari; Firefox on macOS / Windows
            _file("chime.m4a", "audio/mp4"),  # Firefox on Linux
            _file("chime.m4a", "audio/m4a"),
            _file("chime.m4a", "video/mp4"),  # Firefox when the system has no answer
            _file("CHIME.M4A", ""),
        ]
        self.assertEqual(_save_all(files), ["saved"] * len(files))

    def test_flac_and_wav_variants(self) -> None:
        files = [
            _file("chime.flac", "audio/flac"),
            _file("chime.flac", "audio/x-flac"),
            _file("chime.wav", "audio/wav"),
            _file("chime.wav", "audio/x-wav"),
            _file("chime.wav", "audio/vnd.wave"),
        ]
        self.assertEqual(_save_all(files), ["saved"] * len(files))

    def test_a_file_without_an_extension_counts_by_its_type(self) -> None:
        # Safari takes the type from the file's metadata, so a name without an extension can still carry one
        files = [_file("voice memo", "audio/x-m4a"), _file("take", "audio/x-flac")]
        self.assertEqual(_save_all(files), ["saved", "saved"])

    def test_mp3_and_ogg_as_before(self) -> None:
        files = [_file("chime.mp3", "audio/mpeg"), _file("chime.ogg", "audio/ogg")]
        self.assertEqual(_save_all(files), ["saved", "saved"])


@unittest.skipUnless(_node_available(), "node runtime unavailable")
class TestTheGateStillStands(unittest.TestCase):
    def test_other_files_are_refused(self) -> None:
        files = [
            _file("notes.txt", "text/plain"),
            _file("chime.m4a.exe", "application/x-msdownload"),
            _file("chime", ""),
            _file("photo.png", "image/png"),
            _file("movie.mp4", "video/mp4"),
            _file(".m4a", ""),
        ]
        self.assertEqual(_save_all(files), ["invalid_mime"] * len(files))

    def test_the_size_limit_still_applies(self) -> None:
        self.assertEqual(
            _save_all(
                [
                    _file("chime.mp3", "audio/mpeg", LIMIT + 1),
                    _file("chime.mp3", "audio/mpeg", LIMIT),
                ]
            ),
            ["too_large", "saved"],
        )


class TestTheTextsNameTheSameFormats(unittest.TestCase):
    def test_upload_hint_and_error_name_m4a_in_every_language(self) -> None:
        for locale in ("en", "zh-CN", "zh-TW"):
            with self.subTest(locale=locale):
                data = json.loads(
                    (STATIC / "locales" / f"{locale}.json").read_text("utf-8")
                )
                sound = data["settings"]["customSound"]
                for text in (sound["uploadTitle"], sound["errors"]["invalidMime"]):
                    for fmt in ("mp3", "wav", "ogg", "m4a", "flac"):
                        self.assertIn(fmt, text)


if __name__ == "__main__":
    unittest.main()

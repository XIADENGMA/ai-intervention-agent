"""自定义提示音上传：MIME 白名单须接受各浏览器对 m4a/wav/flac 等扩展名报出的 ``file.type``。

Chromium/Safari 常报 ``audio/x-m4a``；Firefox 可能报 ``video/mp4``。白名单须覆盖这些类型，
扩展名仍在支持列表里时也应通过；解码失败仍报 ``decode_failed``。在 Node 里运行
``notification-manager.js``，替换 FileReader、localStorage 和解码；字节从 data URI 读取
（页面 CSP 不允许 ``fetch`` data URL）。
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

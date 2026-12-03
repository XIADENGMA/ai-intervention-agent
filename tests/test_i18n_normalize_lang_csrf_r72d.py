"""``normalizeLang`` 须把未知输入折叠到 ``DEFAULT_LANG``，避免路径片段进入 locale URL。

已知 ``pseudo`` / ``zh-*`` / ``en-*`` 返回 canonical tag。Node vm 加载 ``i18n.js`` 断言返回值；
VS Code 镜像须与 static 等价。

After the cutover the Web UI copy of ``i18n.js`` is gone. This file tests the VS Code copy, which stays.
"""

from __future__ import annotations

import json
import shutil
import subprocess
import unittest
from pathlib import Path

_PROJECT_ROOT = Path(__file__).resolve().parents[1]
_I18N_JS_VSCODE = _PROJECT_ROOT / "packages" / "vscode" / "i18n.js"
_RUN_NORMALIZE_HARNESS = """
const fs = require('fs');
const vm = require('vm');
const i18nPath = {i18n_path};
const code = fs.readFileSync(i18nPath, 'utf8');
const sandbox = {{ window: {{}}, document: {{}}, location: {{ search: '' }} }};
sandbox.globalThis = sandbox;
sandbox.global = sandbox;
vm.createContext(sandbox);
vm.runInContext(code, sandbox);
// 两份 i18n.js 用了不同的 export 路径：
//   - static/js/i18n.js:                    window.AIIA_I18N = api（写死 window）
//   - packages/vscode/i18n.js:              globalThis.AIIA_I18N = api（走 globalThis，try-catch fallback 到 window）
// vm.runInContext 让 globalThis === sandbox，所以 vscode 版的 api 落在 sandbox.AIIA_I18N
// 而**不是** sandbox.window.AIIA_I18N。harness 如果只读 sandbox.window.AIIA_I18N，
// 在 vscode 这条 export 路径下永远拿不到，于是 ``test_packages_vscode_i18n_consistency``
// 总是 skip ——CSRF 加固的"vscode 镜像也必须有"这条契约表面上有测试，实际从未跑过。
// 同时 fallback ``sandbox.AIIA_I18N``（或任意 ``window.AIIA_I18N``）满足两份文件。
const api = sandbox.window.AIIA_I18N || sandbox.AIIA_I18N;
if (!api || typeof api.normalizeLang !== 'function') {{
  process.stderr.write('FAIL: normalizeLang not exported from ' + i18nPath);
  process.exit(1);
}}
process.stdout.write(api.normalizeLang({raw_arg}));
"""


def _run_normalize(i18n_path: Path, raw: str) -> str | None:
    """Invoke ``api.normalizeLang(raw)`` from a JS sandbox, return its output."""
    node = shutil.which("node")
    if node is None:
        return None
    harness = _RUN_NORMALIZE_HARNESS.format(
        i18n_path=json.dumps(str(i18n_path)),
        raw_arg=json.dumps(raw),
    )
    proc = subprocess.run(
        [node, "-e", harness],
        capture_output=True,
        text=True,
        timeout=10,
    )
    if proc.returncode != 0:
        return f"NODE_FAIL: {proc.stderr.strip()}"
    return proc.stdout


@unittest.skipIf(shutil.which("node") is None, "node not on PATH; skip JS unit tests")
class TestNormalizeLangCsrfHardening(unittest.TestCase):
    """`normalizeLang` 必须把未知输入折叠到 DEFAULT_LANG（=en）。"""

    KNOWN_GOOD = (
        # (input, expected canonical)
        # zh-TW / zh-HK / zh-MO / zh-Hant* 折叠到
        # ``zh-TW``；其他 zh-* 继续走 ``zh-CN``。CSRF/SSRF 加固语义不变：
        # 未知 lang 仍走 DEFAULT_LANG (en) 而不是原样回传到 fetch URL。
        ("zh-CN", "zh-CN"),
        ("zh-cn", "zh-CN"),
        ("zh-TW", "zh-TW"),
        ("zh-tw", "zh-TW"),
        ("zh-HK", "zh-TW"),
        ("zh-MO", "zh-TW"),
        ("zh-Hant", "zh-TW"),
        ("zh-Hant-TW", "zh-TW"),
        ("zh-Hans", "zh-CN"),
        ("zh-SG", "zh-CN"),
        ("ZH", "zh-CN"),
        ("en", "en"),
        ("en-US", "en"),
        ("EN-GB", "en"),
        ("pseudo", "pseudo"),
        ("PSEUDO", "pseudo"),
        ("xx-AC", "pseudo"),
        ("xx", "pseudo"),
        ("  pseudo  ", "pseudo"),
    )

    UNKNOWN_OR_HOSTILE = (
        # 路径穿越 attempt 必须被绑到 DEFAULT_LANG
        "evil/path",
        "../../../etc/passwd",
        "%2e%2e%2fpasswd",
        "../../../private",
        # 协议混入
        "javascript:alert(1)",
        # 其他真实但项目不支持的 BCP-47 tag
        "fr-FR",
        "ja-JP",
        "es-ES",
        # 空字符串 / null / 噪声
        "",
        "   ",
        "null",
        "undefined",
        "Object.prototype",
        "constructor",
    )

    def _assert_default_lang(self, i18n_path: Path) -> None:
        for raw in self.UNKNOWN_OR_HOSTILE:
            with self.subTest(file=i18n_path.name, raw=raw):
                got = _run_normalize(i18n_path, raw)
                self.assertEqual(
                    got,
                    "en",
                    f"{i18n_path.name}: normalizeLang({raw!r}) should fold to "
                    f"DEFAULT_LANG (en), got {got!r}",
                )

    def _assert_known_canonical(self, i18n_path: Path) -> None:
        for raw, expected in self.KNOWN_GOOD:
            with self.subTest(file=i18n_path.name, raw=raw):
                got = _run_normalize(i18n_path, raw)
                self.assertEqual(
                    got,
                    expected,
                    f"{i18n_path.name}: normalizeLang({raw!r}) should be "
                    f"{expected!r}, got {got!r}",
                )

    def test_packages_vscode_i18n_consistency(self) -> None:
        """``packages/vscode/i18n.js`` 须与 static 侧 ``normalizeLang`` 白名单与 DEFAULT_LANG 折叠一致。

        Harness 读取 ``sandbox.window.AIIA_I18N`` 或 ``sandbox.AIIA_I18N``；跑 KNOWN_GOOD 与 HOSTILE 用例集。
        """
        # 找不到 ``packages/vscode/i18n.js`` 时直接 fail。
        if not _I18N_JS_VSCODE.exists():
            try:
                rel = _I18N_JS_VSCODE.relative_to(_PROJECT_ROOT).as_posix()
            except ValueError:
                rel = str(_I18N_JS_VSCODE)
            self.fail(
                f"packages/vscode/i18n.js missing: {rel}\n"
                f"  Absolute path: {_I18N_JS_VSCODE}\n"
                f"  A missing file is a failure, not a skip.\n"
                f"  If the file moved, update _I18N_JS_VSCODE in\n"
                f"  tests/test_i18n_normalize_lang_csrf_r72d.py.\n"
                f"  If someone deleted it by mistake, restore it."
            )
        # NODE_FAIL 表示导出或语法问题，应 fail 而非 silent skip。
        sentinel = _run_normalize(_I18N_JS_VSCODE, "evil/path")
        self.assertIsNotNone(
            sentinel,
            msg=(
                "_run_normalize returned None despite class-level node-skip "
                "guard. This indicates a regression in the test harness itself."
            ),
        )
        if isinstance(sentinel, str) and sentinel.startswith("NODE_FAIL"):
            self.fail(
                f"packages/vscode/i18n.js failed to export normalizeLang.\n"
                f"  Sentinel: {sentinel}\n"
                f"  This is a real export/wiring bug (not a missing-Node skip).\n"
                f"  Harness reads sandbox.window.AIIA_I18N OR sandbox.AIIA_I18N.\n"
                f"  If NODE_FAIL still happens, either:\n"
                f"    1. i18n.js has a syntax error / runtime exception, or\n"
                f"    2. the export path drifted again (e.g. someone renamed\n"
                f"       AIIA_I18N → AIIA_I18N_API), or\n"
                f"    3. normalizeLang got renamed / deleted."
            )
        # 等价 coverage：与 static 侧保持一致的双集合断言。
        self._assert_known_canonical(_I18N_JS_VSCODE)
        self._assert_default_lang(_I18N_JS_VSCODE)


if __name__ == "__main__":
    unittest.main()

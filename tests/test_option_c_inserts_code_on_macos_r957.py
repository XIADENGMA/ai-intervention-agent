"""R957 回归护栏：macOS 上页面写着的 Option+C 真的能插入代码。

背景：页面在“常用快捷键”里写着插入代码是 ``Option+C``（macOS）/ ``Alt+C``
（``updateShortcutDisplay``），``handleGlobalKeydown`` 判断的却是 ``event.key === "c"``。macOS 上
Option+C 打出的是“ç”，``event.key`` 是 ``"ç"``（``event.code`` 才是 ``"KeyC"``），所以这个
快捷键在 macOS 上从来不起作用，按下去反而在输入框里多一个“ç”。现在 macOS 上也认
``event.code === "KeyC"``；Windows / Linux 照旧只看 ``event.key``，别的布局不会多出一个触发键。
"""

from __future__ import annotations

import json
import textwrap
import unittest
from pathlib import Path

from tests.test_multi_task_poll_controller_lifecycle_r452 import (
    _node_available,
    _run_node,
)
from tests.test_vscode_task_local_cache_prune_r452 import _extract_function

APP_JS = (
    Path(__file__).resolve().parents[1]
    / "src"
    / "ai_intervention_agent"
    / "static"
    / "js"
    / "app.js"
)


def _web_source() -> str:
    return APP_JS.read_text(encoding="utf-8")


def _press(platform: str, key: str, code: str, *, alt: bool = True) -> dict:
    source = _web_source()
    script = (
        textwrap.dedent(
            f"""
            console.debug = () => {{}};
            let inserted = 0;
            let selectedImages = [];
            function detectPlatform() {{ return {json.dumps(platform)}; }}
            function submitFeedback() {{}}
            function insertCodeFromClipboard() {{ inserted += 1; }}
            function clearAllImages() {{}}
            function testNotification() {{}}
            function _isAriaModalOpen() {{ return false; }}  // R1063: no dialog is over the page here
            const document = {{ getElementById() {{ return null; }} }};
            """
        )
        + (
            _extract_function(source, "isEditableTarget") + "\n"
            if "function isEditableTarget(" in source
            else ""
        )
        + _extract_function(source, "handleGlobalKeydown")
        + textwrap.dedent(
            f"""
            const event = {{
              key: {json.dumps(key)}, code: {json.dumps(code)}, altKey: {json.dumps(alt)},
              metaKey: false, ctrlKey: false, shiftKey: false, repeat: false, target: null,
              defaultPrevented: false, preventDefault() {{ this.defaultPrevented = true; }},
            }};
            handleGlobalKeydown(event);
            process.stdout.write(JSON.stringify({{ inserted, prevented: event.defaultPrevented }}));
            """
        )
    )
    return json.loads(_run_node(script))


@unittest.skipUnless(_node_available(), "node runtime unavailable")
class TestOptionCInsertsCode(unittest.TestCase):
    def test_option_c_on_macos_inserts_code_and_types_no_c_cedilla(self) -> None:
        self.assertEqual(_press("mac", "ç", "KeyC"), {"inserted": 1, "prevented": True})

    def test_control_option_c_on_macos_that_reports_c_still_works(self) -> None:
        self.assertEqual(_press("mac", "c", "KeyC")["inserted"], 1)

    def test_control_alt_c_elsewhere_still_works(self) -> None:
        self.assertEqual(_press("windows", "c", "KeyC")["inserted"], 1)

    def test_control_elsewhere_the_letter_decides_not_the_key(self) -> None:
        # Dvorak on Windows: the key where QWERTY has C types "j"
        self.assertEqual(
            _press("windows", "j", "KeyC"), {"inserted": 0, "prevented": False}
        )

    def test_control_option_with_another_key_does_nothing(self) -> None:
        self.assertEqual(
            _press("mac", "∂", "KeyD"), {"inserted": 0, "prevented": False}
        )

    def test_control_c_without_option_is_just_typing(self) -> None:
        self.assertEqual(
            _press("mac", "c", "KeyC", alt=False), {"inserted": 0, "prevented": False}
        )

    def test_the_page_says_option_c_on_macos(self) -> None:
        source = _web_source()
        script = (
            "const shown = {};\n"
            "const document = { getElementById(id) { return { set textContent(v) { shown[id] = v; } }; } };\n"
            + _extract_function(source, "setShortcutText")
            + "\n"
            + _extract_function(source, "updateShortcutDisplay")
            + "\nupdateShortcutDisplay('mac');\nprocess.stdout.write(JSON.stringify(shown));"
        )
        self.assertEqual(json.loads(_run_node(script))["shortcut-code"], "Option+C")


if __name__ == "__main__":
    unittest.main()

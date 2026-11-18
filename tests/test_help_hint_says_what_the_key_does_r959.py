"""设置面板快捷键提示须与 ``keyboard-shortcuts.js`` 行为一致。

提示应说明 Ctrl+/ 或 Cmd+/ 打开速查表（输入框内外均可），
``?`` 在输入框外打开；不应声称“任意位置”或依赖控制台打印。
vm 中验证页面与输入框内 Cmd+/ 均打开 overlay。
"""

from __future__ import annotations

import json
import shutil
import subprocess
import unittest
from pathlib import Path

REPO_ROOT = Path(__file__).resolve().parents[1]
STATIC = REPO_ROOT / "src" / "ai_intervention_agent" / "static"
SHORTCUTS_JS = STATIC / "js" / "keyboard-shortcuts.js"
KEY = ("settings", "shortcutsFullHelpHint")


def _node_available() -> bool:
    return shutil.which("node") is not None


def _hint(locale: str) -> str:
    data = json.loads((STATIC / "locales" / f"{locale}.json").read_text("utf-8"))
    return data[KEY[0]][KEY[1]]


HARNESS = """
const fs = require('fs');
const vm = require('vm');
const code = fs.readFileSync(__JS__, 'utf8');
const listeners = {};
const printed = [];
let overlays = 0;
const sandbox = {
  navigator: { platform: 'MacIntel' },
  console: { debug(...a) { printed.push(a.join(' ')); }, log(...a) { printed.push(a.join(' ')); }, warn() {}, error() {}, info() {} },
  document: {
    addEventListener(type, fn) { (listeners[type] = listeners[type] || []).push(fn); },
    removeEventListener() {},
    getElementById() { return null; },
    querySelectorAll() { return []; },
  },
  AIIA_KEYBOARD_SHORTCUT_HELP: { showOverlay() { overlays += 1; } },
};
sandbox.window = sandbox;
vm.createContext(sandbox);
vm.runInContext(code, sandbox);
(listeners.DOMContentLoaded || []).forEach((fn) => fn());
function press(tagName) {
  const event = {
    key: '/', code: 'Slash', metaKey: true, ctrlKey: false, altKey: false, shiftKey: false,
    target: { tagName, isContentEditable: false },
    preventDefault() {}, stopPropagation() {},
  };
  (listeners.keydown || []).forEach((fn) => fn(event));
}
press(__TAG__);
process.stdout.write(JSON.stringify({ overlays, printed: printed.filter((line) => line.includes('║')).length }));
"""


def _press(tag: str) -> dict:
    script = HARNESS.replace("__JS__", json.dumps(str(SHORTCUTS_JS))).replace(
        "__TAG__", json.dumps(tag)
    )
    proc = subprocess.run(
        ["node", "-e", script], capture_output=True, text=True, timeout=30, check=False
    )
    if proc.returncode != 0:
        raise AssertionError(proc.stderr)
    return json.loads(proc.stdout)


class TestTheHintText(unittest.TestCase):
    def test_every_language_names_the_cheatsheet_and_the_text_field_exception(
        self,
    ) -> None:
        for locale, cheatsheet, field in (
            ("en", "more shortcuts", "text box"),
            ("zh-CN", "更多快捷键", "输入框"),
            ("zh-TW", "更多快捷鍵", "輸入框"),
        ):
            with self.subTest(locale=locale):
                text = _hint(locale)
                self.assertIn(cheatsheet, text)
                self.assertIn(field, text)
                self.assertNotIn("console", text.lower())
                self.assertNotIn("控制台", text)
                self.assertIn("Ctrl+/", text)
                self.assertIn("Cmd+/", text)
                self.assertIn("?", text)


class TestTheCheatsheetSubtitle(unittest.TestCase):
    """The subtitle inside the cheat sheet names both ways to open it, like the settings hint."""

    def test_every_language_names_the_binding_and_the_question_mark(self) -> None:
        for locale in ("en", "zh-CN", "zh-TW"):
            with self.subTest(locale=locale):
                data = json.loads(
                    (STATIC / "locales" / f"{locale}.json").read_text("utf-8")
                )
                text = data["shortcuts"]["helpSubtitle"]
                self.assertIn("Ctrl+/", text)
                self.assertIn("Cmd+/", text)
                self.assertIn("?", text)

    def test_the_cheatsheet_lists_the_binding_as_a_row(self) -> None:
        source = (STATIC / "js" / "keyboard_shortcut_help.js").read_text("utf-8")
        self.assertIn('keys: ["Ctrl", "/"]', source)


@unittest.skipUnless(_node_available(), "node runtime unavailable")
class TestWhatTheKeyDoes(unittest.TestCase):
    def test_cmd_slash_on_the_page_opens_the_cheatsheet_and_prints_nothing(
        self,
    ) -> None:
        self.assertEqual(_press("BODY"), {"overlays": 1, "printed": 0})

    def test_cmd_slash_in_a_text_field_opens_the_cheatsheet_too(self) -> None:
        for tag in ("TEXTAREA", "INPUT"):
            with self.subTest(tag=tag):
                self.assertEqual(_press(tag), {"overlays": 1, "printed": 0})


if __name__ == "__main__":
    unittest.main()

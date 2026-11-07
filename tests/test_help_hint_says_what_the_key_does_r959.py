"""R959 回归护栏：设置面板里的快捷键提示说的就是按键真正做的事。

背景：设置面板“常用快捷键”下面的提示（R223，``settings.shortcutsFullHelpHint``）写着
“在页面任意位置按 Ctrl+/（macOS 用 Cmd+/）即可在浏览器控制台打印完整的键盘快捷键参考”。
R267 起这个快捷键打开的是速查表（``AIIA_KEYBOARD_SHORTCUT_HELP.showOverlay``），控制台只是
速查表脚本缺失时的退路；而快捷键注册表在输入框里不响应它（``shouldIgnore``，回答框正是
光标最常待的地方），“任意位置”也不成立。R223 的测试还把“提示要提到控制台”锁成了契约。

R959 让三种语言的提示说：按 ? 或 Ctrl+/（macOS 用 Cmd+/）打开完整的快捷键速查，光标在输入框
里时不生效。R975（用户的决定 9）让 Ctrl+/ / Cmd+/ 在输入框里也打开速查表（它不像单独的 ? 那样
会输入字符），提示随之改成：在任何地方按 Ctrl+/（macOS 用 Cmd+/），或在输入框之外按 ?。这个模块
把提示和真实行为绑在一起：在 vm 里运行 ``keyboard-shortcuts.js``，页面上和输入框里的 Cmd+/ 都
打开速查表、不往控制台打印。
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
            ("en", "cheatsheet", "text field"),
            ("zh-CN", "速查", "输入框"),
            ("zh-TW", "速查", "輸入框"),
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

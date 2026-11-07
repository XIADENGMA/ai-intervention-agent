"""R977 回归护栏：任务标签的快捷键是 ``[`` 和 ``]``，Tab 只用来移动焦点。

背景：页面用 Tab / Shift+Tab 切换任务标签。Tab 是键盘用户在页面上移动焦点的键：任务多于一个时，
焦点一离开输入框，每按一次 Tab 就换一个任务，用键盘到不了按钮上。用户选定（决定 1）改成 ``[``
（上一个任务）和 ``]``（下一个任务）：在输入框里不触发（那里是在打字），有对话框打开时不触发，
方括号要配合 Option / AltGr 才能打出来的布局（德语、法语等）也能用。

按键行为由 R733 / R555 在 Node 里运行 ``keyboard-shortcuts.js`` 锁定。本模块锁定说明这些按键的
地方：速查表的两行（运行完整的 ``keyboard_shortcut_help.js``），速查表组件不可用时 ``showHelp``
打印到控制台的表和发出的帮助通知（运行 ``keyboard-shortcuts.js``，用真实的语言文件翻译），以及
三种语言的通知正文；另外锁定注册表里只剩方括号，没有 ``tab`` / ``shift+tab``。
"""

from __future__ import annotations

import json
import shutil
import subprocess
import unittest
from pathlib import Path
from typing import Any

from tests.test_cheatsheet_says_cmd_on_macos_r958 import HARNESS as CHEATSHEET_HARNESS
from tests.test_cheatsheet_says_cmd_on_macos_r958 import JS as CHEATSHEET_JS

REPO_ROOT = Path(__file__).resolve().parents[1]
STATIC = REPO_ROOT / "src" / "ai_intervention_agent" / "static"
SHORTCUTS_JS = STATIC / "js" / "keyboard-shortcuts.js"
LOCALES = STATIC / "locales"

I18N_SETUP = """
const locale = JSON.parse(fs.readFileSync(__LOCALE__, 'utf8'));
sandbox.AIIA_I18N = {
  t(key, params) {
    let value = key.split('.').reduce((node, part) => (node && typeof node === 'object' ? node[part] : undefined), locale);
    if (typeof value !== 'string') return key;
    for (const [name, sub] of Object.entries(params || {})) value = value.split('{{' + name + '}}').join(String(sub));
    return value;
  },
};
"""

CHEATSHEET_TAIL = """const keys = [];
const walk = (n) => { if (n.tagName === 'KBD') keys.push(n.textContent); n.children.forEach(walk); };
walk(body);
process.stdout.write(JSON.stringify(keys));
"""

ROWS_TAIL = """const rows = [];
const walk = (n) => {
  if (n.className === 'aiia-kshelp-row') {
    const row = { keys: [], label: '' };
    const inner = (m) => {
      if (m.tagName === 'KBD') row.keys.push(m.textContent);
      if (m.className === 'aiia-kshelp-label') row.label = m.textContent;
      m.children.forEach(inner);
    };
    inner(n);
    rows.push(row);
    return;
  }
  n.children.forEach(walk);
};
walk(body);
process.stdout.write(JSON.stringify(rows));
"""

SHOW_HELP_HARNESS = """
const fs = require('fs');
const vm = require('vm');
const code = fs.readFileSync(__JS__, 'utf8');
const printed = [];
const notifications = [];
const sandbox = {
  Array, JSON, Map, Object, Set, String,
  console: {
    debug(...a) { printed.push(a.join(' ')); }, log() {}, info() {}, warn() {},
    error(...a) { process.stderr.write(a.join(' ') + '\\n'); },
  },
  document: {
    addEventListener() {}, removeEventListener() {}, getElementById() { return null; },
    querySelector() { return null; }, querySelectorAll() { return []; },
  },
  navigator: { platform: 'MacIntel' },
  module: { exports: {} },
  notificationManager: { sendNotification(title, body) { notifications.push({ title, body }); } },
};
sandbox.window = sandbox;
__I18N__
vm.createContext(sandbox);
vm.runInContext(code, sandbox);
const KeyboardShortcuts = sandbox.module.exports;
KeyboardShortcuts.init();
const registered = [...KeyboardShortcuts.getAll().keys()];
printed.length = 0;
KeyboardShortcuts.showHelp();
process.stdout.write(JSON.stringify({ registered, printed, notifications }));
"""


def _node_available() -> bool:
    return shutil.which("node") is not None


def _node(script: str) -> Any:
    proc = subprocess.run(
        ["node", "-e", script], capture_output=True, text=True, timeout=30, check=False
    )
    if proc.returncode != 0:
        raise AssertionError(proc.stderr)
    return json.loads(proc.stdout)


def _i18n(locale: str) -> str:
    return I18N_SETUP.replace("__LOCALE__", json.dumps(str(LOCALES / locale)))


def _cheatsheet_rows() -> list[dict]:
    assert CHEATSHEET_TAIL in CHEATSHEET_HARNESS
    assert "sandbox.window = sandbox;\n" in CHEATSHEET_HARNESS
    script = (
        CHEATSHEET_HARNESS.replace(CHEATSHEET_TAIL, ROWS_TAIL)
        .replace(
            "sandbox.window = sandbox;\n",
            "sandbox.window = sandbox;\n" + _i18n("en.json"),
        )
        .replace("__JS__", json.dumps(str(CHEATSHEET_JS)))
        .replace("__PLATFORM__", json.dumps("MacIntel"))
    )
    return _node(script)


def _show_help() -> dict:
    script = SHOW_HELP_HARNESS.replace("__JS__", json.dumps(str(SHORTCUTS_JS))).replace(
        "__I18N__", _i18n("en.json")
    )
    return _node(script)


@unittest.skipUnless(_node_available(), "node runtime unavailable")
class TestTheCheatsheet(unittest.TestCase):
    def test_the_task_rows_show_the_brackets(self) -> None:
        rows = {row["label"]: row["keys"] for row in _cheatsheet_rows()}
        self.assertEqual(rows.get("Next task"), ["]"], rows)
        self.assertEqual(rows.get("Previous task"), ["["], rows)

    def test_no_row_shows_tab(self) -> None:
        for row in _cheatsheet_rows():
            self.assertNotIn("Tab", row["keys"], row)


@unittest.skipUnless(_node_available(), "node runtime unavailable")
class TestTheHelpWithoutTheCheatsheet(unittest.TestCase):
    def test_the_console_table_names_the_brackets(self) -> None:
        table = "\n".join(_show_help()["printed"])
        lines = table.splitlines()
        self.assertTrue(
            any(line.startswith("║  ]") and "Next task" in line for line in lines),
            table,
        )
        self.assertTrue(
            any(line.startswith("║  [") and "Previous task" in line for line in lines),
            table,
        )
        self.assertNotIn("Tab", table)

    def test_the_notification_names_the_brackets(self) -> None:
        notifications = _show_help()["notifications"]
        self.assertEqual(len(notifications), 1)
        body = notifications[0]["body"]
        self.assertIn("[ / ] tasks", body)
        self.assertIn("⌘+/ help", body)
        self.assertNotIn("Tab", body)

    def test_only_the_brackets_are_registered_for_the_tasks(self) -> None:
        registered = set(_show_help()["registered"])
        for key in ("]", "[", "alt+]", "alt+[", "ctrl+alt+]", "ctrl+alt+["):
            self.assertIn(key, registered)
        self.assertNotIn("tab", registered)
        self.assertNotIn("shift+tab", registered)


class TestTheNotificationText(unittest.TestCase):
    def test_every_language_names_the_brackets(self) -> None:
        for locale in ("en.json", "zh-CN.json", "zh-TW.json"):
            with self.subTest(locale=locale):
                data = json.loads((LOCALES / locale).read_text(encoding="utf-8"))
                body = data["shortcuts"]["notifyBody"]
                self.assertIn("[ / ]", body)
                self.assertNotIn("Tab", body)


if __name__ == "__main__":
    unittest.main()

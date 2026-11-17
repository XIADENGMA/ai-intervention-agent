"""``?`` 快捷键表与 ``Cmd+/`` 共用 modal overlay；SHORTCUTS 须含全部 10 条系统快捷键。

``KeyboardShortcuts.showHelp`` 优先 ``showOverlay``；
``_resolveShortcutLabel`` 保留四条 literal i18n 分支供静态分析。
"""

from __future__ import annotations

import unittest
from pathlib import Path

REPO_ROOT = Path(__file__).resolve().parent.parent
CHEATSHEET_JS = (
    REPO_ROOT
    / "src"
    / "ai_intervention_agent"
    / "static"
    / "js"
    / "keyboard_shortcut_help.js"
)
SHORTCUTS_JS = (
    REPO_ROOT
    / "src"
    / "ai_intervention_agent"
    / "static"
    / "js"
    / "keyboard-shortcuts.js"
)


class TestCheatsheetCoversSystemShortcuts(unittest.TestCase):
    """``?`` cheatsheet 的 SHORTCUTS 含全部 system 级快捷键。"""

    @classmethod
    def setUpClass(cls) -> None:
        cls.js = CHEATSHEET_JS.read_text(encoding="utf-8")

    def test_shortcuts_array_contains_open_settings(self) -> None:
        self.assertIn(
            '"shortcuts.openSettings"',
            self.js,
            "cheatsheet SHORTCUTS 数组必须含 shortcuts.openSettings（Cmd+,）",
        )

    def test_shortcuts_array_contains_next_task(self) -> None:
        self.assertIn(
            '"shortcuts.nextTask"',
            self.js,
            "cheatsheet SHORTCUTS 数组必须含 shortcuts.nextTask（Tab）",
        )

    def test_shortcuts_array_contains_prev_task(self) -> None:
        self.assertIn(
            '"shortcuts.prevTask"',
            self.js,
            "cheatsheet SHORTCUTS 数组必须含 shortcuts.prevTask（Shift+Tab）",
        )

    def test_shortcuts_array_contains_toggle_theme(self) -> None:
        self.assertIn(
            '"shortcuts.toggleTheme"',
            self.js,
            "cheatsheet SHORTCUTS 数组必须含 shortcuts.toggleTheme（T）",
        )


class TestResolveShortcutLabelHandlesNewKeys(unittest.TestCase):
    """``_resolveShortcutLabel`` 对四条新 key 使用 literal 分支。"""

    @classmethod
    def setUpClass(cls) -> None:
        cls.js = CHEATSHEET_JS.read_text(encoding="utf-8")

    def test_resolve_handles_open_settings(self) -> None:
        self.assertIn(
            'if (i18nKey === "shortcuts.openSettings")',
            self.js,
            "_resolveShortcutLabel 缺 shortcuts.openSettings literal 分支",
        )

    def test_resolve_handles_toggle_theme(self) -> None:
        self.assertIn(
            'if (i18nKey === "shortcuts.toggleTheme")',
            self.js,
            "_resolveShortcutLabel 缺 shortcuts.toggleTheme literal 分支",
        )


class TestShowHelpDelegatesToOverlay(unittest.TestCase):
    """``showHelp`` 优先调用 ``AIIA_KEYBOARD_SHORTCUT_HELP.showOverlay``。"""

    @classmethod
    def setUpClass(cls) -> None:
        cls.js = SHORTCUTS_JS.read_text(encoding="utf-8")

    def test_show_help_calls_overlay_showOverlay(self) -> None:
        self.assertIn(
            "window.AIIA_KEYBOARD_SHORTCUT_HELP.showOverlay()",
            self.js,
            "KeyboardShortcuts.showHelp() 必须调用 "
            "window.AIIA_KEYBOARD_SHORTCUT_HELP.showOverlay() —— "
            "Cmd+/ 不能停留在 console.debug-only 假死状态",
        )


if __name__ == "__main__":
    unittest.main()

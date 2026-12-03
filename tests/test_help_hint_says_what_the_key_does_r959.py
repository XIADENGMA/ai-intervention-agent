"""设置面板快捷键提示须与 ``keyboard-shortcuts.js`` 行为一致。

提示应说明 Ctrl+/ 或 Cmd+/ 打开速查表（输入框内外均可），
``?`` 在输入框外打开；不应声称“任意位置”或依赖控制台打印。
vm 中验证页面与输入框内 Cmd+/ 均打开 overlay。

After the cutover the Python product and the page scripts are gone. This file keeps the tests that read files that stay: the page template, the stylesheets, the locales, the guides and the VS Code panel.
"""

from __future__ import annotations

import json
import unittest
from pathlib import Path

REPO_ROOT = Path(__file__).resolve().parents[1]
STATIC = REPO_ROOT / "src" / "ai_intervention_agent" / "static"
KEY = ("settings", "shortcutsFullHelpHint")


def _hint(locale: str) -> str:
    data = json.loads((STATIC / "locales" / f"{locale}.json").read_text("utf-8"))
    return data[KEY[0]][KEY[1]]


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


if __name__ == "__main__":
    unittest.main()

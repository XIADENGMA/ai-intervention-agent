"""任务标签切换快捷键为 ``[`` / ``]``；Tab 仅用于焦点导航。

锁速查表、``showHelp`` 回退文案、通知正文与快捷键注册表（无 tab/shift+tab）。

The Rust cutover removed the Python code that this file tested. Only the locale text check stays. The record is docs/rust-rewrite/cutover/tests-done-b.tsv.
"""

from __future__ import annotations

import json
import unittest
from pathlib import Path

REPO_ROOT = Path(__file__).resolve().parents[1]
STATIC = REPO_ROOT / "src" / "ai_intervention_agent" / "static"
LOCALES = STATIC / "locales"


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

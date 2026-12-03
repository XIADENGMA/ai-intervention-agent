"""A Bark test notification must open a page that shows a localized "opened" toast.

``POST /api/test-bark`` adds ``aiia_test=1`` to the notification link. The page must not treat that
link as a task deep link, and must show a toast that the Bark test path works.

The toast is shown from ``initMultiTaskSupport`` (after ``app.js`` defines ``_showToast``), using
``status.barkTestOpened`` with an English fallback. Tests run real ``multi_task.js`` in Node in script
load order.

After the cutover the Python product and the page scripts are gone. This file keeps the tests that read files that stay: the page template, the stylesheets, the locales, the guides and the VS Code panel.
"""

from __future__ import annotations

import json
import unittest
from pathlib import Path
from typing import Any

REPO_ROOT = Path(__file__).resolve().parents[1]
LOCALES_DIR = REPO_ROOT / "src" / "ai_intervention_agent" / "static" / "locales"
ENGLISH = "You opened the Bark test push, and the page loaded fine."


def _locale(name: str) -> dict[str, Any]:
    return json.loads((LOCALES_DIR / name).read_text(encoding="utf-8"))


class TestTheWordsAreInTheLanguageFiles(unittest.TestCase):
    def test_every_language_file_has_them(self) -> None:
        for name in ("en.json", "zh-CN.json", "zh-TW.json", "_pseudo/pseudo.json"):
            with self.subTest(locale=name):
                words = _locale(name)["status"].get("barkTestOpened")
                assert isinstance(words, str)
                assert words.strip(), name

    def test_english_is_the_words_the_page_always_had(self) -> None:
        assert _locale("en.json")["status"]["barkTestOpened"] == ENGLISH

    def test_the_chinese_files_are_chinese(self) -> None:
        for name in ("zh-CN.json", "zh-TW.json"):
            with self.subTest(locale=name):
                words = _locale(name)["status"]["barkTestOpened"]
                assert words != ENGLISH
                assert any("\u4e00" <= ch <= "\u9fff" for ch in words), words
                assert "Bark" in words, words

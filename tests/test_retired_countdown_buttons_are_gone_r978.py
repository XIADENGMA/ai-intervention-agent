"""+60s and freeze countdown buttons are removed.

Web and VS Code must not ship button markup, styles, handlers, or i18n keys for those controls.

The Rust cutover removed the Python code that this file tested. The page script and the
route source are gone, so their checks went with them. The template, the stylesheet, the locales
and the panel stay. The record is docs/rust-rewrite/cutover/tests-done-b.tsv.
"""

from __future__ import annotations

import json
import unittest
from pathlib import Path

REPO_ROOT = Path(__file__).resolve().parents[1]
SRC = REPO_ROOT / "src" / "ai_intervention_agent"
WEB_UI_HTML = SRC / "templates" / "web_ui.html"
MAIN_CSS = SRC / "static" / "css" / "main.css"
WEB_LOCALES = SRC / "static" / "locales"
VSCODE = REPO_ROOT / "packages" / "vscode"
LANGUAGES = ("en", "zh-CN", "zh-TW")

PAGE_NAMES = (
    "countdown-extend-btn",
    "countdown-freeze-btn",
    "extendCountdown",
    "freezeCountdown",
    "updateCountdownExtendButton",
    "updateFreezeCountdownButton",
    "handleExtendCountdownClick",
    "handleFreezeCountdownClick",
    "__aiiaExtendBtnBound",
    "__aiiaFreezeBtnBound",
    "activeTaskForControls",
)
PANEL_NAMES = (
    "countdownControls",
    "countdownExtendBtn",
    "countdownFreezeBtn",
    "countdown-ctrl-btn",
    "updateCountdownControls",
    "handleCountdownExtendClick",
    "handleCountdownFreezeClick",
    "findActiveTaskFromAllTasks",
    "ui.countdown.extend",
    "ui.countdown.freeze",
)


def _read(path: Path) -> str:
    return path.read_text(encoding="utf-8")


class TestThePage(unittest.TestCase):
    def test_the_template_and_the_stylesheet_have_no_button_code(
        self,
    ) -> None:
        for path in (WEB_UI_HTML, MAIN_CSS):
            source = _read(path)
            for name in PAGE_NAMES:
                with self.subTest(file=path.name, name=name):
                    self.assertNotIn(name, source)

    def test_the_locales_have_no_button_text(self) -> None:
        for language in LANGUAGES:
            page = json.loads(_read(WEB_LOCALES / f"{language}.json"))["page"]
            with self.subTest(language=language):
                self.assertNotIn("extendCountdown", page)
                self.assertNotIn("freezeCountdown", page)


class TestThePanel(unittest.TestCase):
    def test_the_template_the_script_and_the_stylesheet_have_no_control_code(
        self,
    ) -> None:
        for name in ("webview.ts", "webview-ui.js", "webview.css"):
            source = _read(VSCODE / name)
            for needle in PANEL_NAMES:
                with self.subTest(file=name, name=needle):
                    self.assertNotIn(needle, source)
        self.assertNotIn(".countdown-controls", _read(VSCODE / "webview.css"))

    def test_the_locales_and_the_key_list_have_no_control_text(self) -> None:
        for language in LANGUAGES:
            countdown = json.loads(_read(VSCODE / "locales" / f"{language}.json"))[
                "ui"
            ]["countdown"]
            with self.subTest(language=language):
                self.assertEqual(set(countdown), {"remaining"})
        keys = _read(VSCODE / "i18n-keys.d.ts")
        self.assertNotIn("ui.countdown.extend", keys)
        self.assertNotIn("ui.countdown.freeze", keys)
        self.assertIn('"ui.countdown.remaining"', keys)


if __name__ == "__main__":
    unittest.main()

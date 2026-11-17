"""故障排查「收不到通知」一节引用的控件名须在页面文案中存在。

文档曾写「铃铛」等不存在控件；现按设置页真实名称（通知权限、静音模式等）
双语对齐，且不再提铃铛。页面上的权限提示同样不能提铃铛：页面没有这个控件，
权限请求挂在整页的点击、按键和触摸上。
"""

from __future__ import annotations

import json
import re
import unittest
from pathlib import Path

REPO_ROOT = Path(__file__).resolve().parents[1]
SRC = REPO_ROOT / "src" / "ai_intervention_agent"
LOCALES = SRC / "static" / "locales"
CASES = (("troubleshooting.md", "en"), ("troubleshooting.zh-CN.md", "zh-CN"))
KEYS = (
    "statusSection",
    "testDesktopBtn",
    "notifyPermission",
    "autoPermission",
    "soundSection",
    "muteMode",
    "volumeControl",
)


def _row(name: str, channel: str) -> str:
    text = (REPO_ROOT / "docs" / name).read_text("utf-8")
    start = text.index("\n## 4. ")
    section = text[start : text.index("\n## 5. ", start)]
    return next(
        line for line in section.splitlines() if line.startswith(f"| **{channel}")
    )


def _settings(locale: str) -> dict[str, object]:
    return json.loads((LOCALES / f"{locale}.json").read_text("utf-8"))["settings"]


class TestTheControlsExist(unittest.TestCase):
    def test_every_bold_name_in_the_web_and_sound_rows_is_on_screen(self) -> None:
        for name, locale in CASES:
            settings = _settings(locale)
            on_screen = {str(settings[k]).rstrip("：:") for k in KEYS}
            web_row = _row(name, "Web")
            sound_row = _row(name, "Sound" if locale == "en" else "声音")
            for row in (web_row, sound_row):
                bold = re.findall(r"\*\*([^*]+)\*\*", row)[1:]
                with self.subTest(doc=name, row=row[:20]):
                    self.assertTrue(bold)
                    for label in bold:
                        self.assertIn(label, on_screen)

    def test_the_web_row_names_the_test_button_and_the_permission_status(
        self,
    ) -> None:
        for name, locale in CASES:
            settings = _settings(locale)
            row = _row(name, "Web")
            with self.subTest(doc=name):
                self.assertIn(f"**{settings['testDesktopBtn']}**", row)
                self.assertIn(
                    f"**{str(settings['notifyPermission']).rstrip('：:')}**", row
                )
                status = json.loads((LOCALES / f"{locale}.json").read_text("utf-8"))[
                    "env"
                ]["permDenied"]
                self.assertIn(status, row)

    def test_there_is_no_bell(self) -> None:
        for name, _locale in CASES:
            row = _row(name, "Web")
            with self.subTest(doc=name):
                self.assertNotIn("bell", row.lower())
                self.assertNotIn("铃铛", row)

    def test_no_page_text_names_a_bell_the_page_does_not_have(self) -> None:
        for locale in ("en", "zh-CN", "zh-TW"):
            text = (LOCALES / f"{locale}.json").read_text("utf-8").lower()
            with self.subTest(locale=locale):
                self.assertIsNone(re.search(r"\bbell\b", text))
                for word in ("铃铛", "鈴鐺"):
                    self.assertNotIn(word, text)
        page = SRC / "templates" / "web_ui.html"
        self.assertIsNone(re.search(r"\bbell\b", page.read_text("utf-8").lower()))

    def test_the_permission_hint_names_a_trigger_the_page_has(self) -> None:
        source = (SRC / "static" / "js" / "notification-manager.js").read_text("utf-8")
        for event in ("click", "keydown", "touchstart"):
            self.assertIn(f"document.addEventListener('{event}', handler", source)
        hints = {
            locale: json.loads((LOCALES / f"{locale}.json").read_text("utf-8"))[
                "status"
            ]["notifFallbackPermDefault"]
            for locale in ("en", "zh-CN", "zh-TW")
        }
        self.assertIn("Click anywhere", hints["en"])
        self.assertIn("点一下页面", hints["zh-CN"])
        self.assertIn("點一下頁面", hints["zh-TW"])


if __name__ == "__main__":
    unittest.main()

"""故障排查「收不到通知」一节引用的控件名须在页面文案中存在。

文档曾写「铃铛」等不存在控件；现按设置页真实名称（通知权限、静音模式等）
双语对齐，且不再提铃铛。
"""

from __future__ import annotations

import json
import re
import unittest
from pathlib import Path

REPO_ROOT = Path(__file__).resolve().parents[1]
LOCALES = REPO_ROOT / "src" / "ai_intervention_agent" / "static" / "locales"
CASES = (("troubleshooting.md", "en"), ("troubleshooting.zh-CN.md", "zh-CN"))
KEYS = (
    "testSection",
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


if __name__ == "__main__":
    unittest.main()

"""R965 回归护栏：故障排查第 4 节（收不到通知）指给用户的控件，页面上真的有。

背景：Web 一行写着“点页面上的铃铛图标 → ‘允许通知’”（中文版：“页面右上角铃铛”）。页面上
没有铃铛：浏览器的通知权限要么在第一次点击页面时由“自动请求浏览器通知权限”（默认开）去要，
要么在设置里点“测试桌面通知”时要；设置里的“通知权限：”一行写着当前状态，被拒绝时显示
“已拒绝（请在浏览器网站设置中允许）”。声音一行写着“设置页 → 声音 → 关闭‘静音’”，控件
实际叫“声音通知”分组里的“静音模式”和“音量调节”。

现在两种语言都照界面上的名字写。这个模块检查第 4 节加粗引用的每个名字都是该语言页面文案
里的一项，并且不再提铃铛。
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

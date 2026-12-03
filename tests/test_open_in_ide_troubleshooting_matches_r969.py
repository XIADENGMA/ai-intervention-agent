"""故障排查文档中“Open in IDE”一节须与按钮和接口行为一致。

设置页先请求 ``/api/system/open-config-file/info``；不可用时按钮禁用并显示原因。
接口允许本机或有效 API 令牌；编辑器顺序为请求体 ``editor``、环境变量、自动探测列表
（含 code-insiders、zed、mate、idea 等），与 ``_AUTO_DETECT_EDITORS`` 一致。

中英文文档、界面文案与源码顺序由本模块绑定。

The Rust cutover removed the Python code that this file tested. The two tests of the editor order are gone, because the order came from the removed Python code. The tests of the guide text stay. The record is docs/rust-rewrite/cutover/tests-done-b.tsv.
"""

from __future__ import annotations

import json
import re
import unittest
from pathlib import Path

REPO_ROOT = Path(__file__).resolve().parents[1]
LOCALES = REPO_ROOT / "src" / "ai_intervention_agent" / "static" / "locales"
CASES = (("troubleshooting.md", "en"), ("troubleshooting.zh-CN.md", "zh-CN"))


def _section_6(name: str) -> str:
    text = (REPO_ROOT / "docs" / name).read_text("utf-8")
    start = text.index("\n## 6. ")
    return re.sub(r"\s+", " ", text[start : text.index("\n## 7. ", start)])


def _settings(locale: str) -> dict[str, str]:
    data = json.loads((LOCALES / f"{locale}.json").read_text("utf-8"))["settings"]
    return {k: v for k, v in data.items() if isinstance(v, str)}


class TestTheSectionMatchesThePage(unittest.TestCase):
    def test_the_button_is_named_as_on_screen(self) -> None:
        for name, locale in CASES:
            with self.subTest(doc=name):
                self.assertIn(
                    f"**{_settings(locale)['openConfigInIde']}**", _section_6(name)
                )

    def test_the_greyed_out_reasons_are_quoted_as_on_screen(self) -> None:
        for name, locale in CASES:
            section = _section_6(name)
            settings = _settings(locale)
            for key in ("openConfigInIdeRemoteBlocked", "openConfigInIdeNoEditor"):
                with self.subTest(doc=name, key=key):
                    self.assertIn(f"`{settings[key]}`", section)

    def test_no_stale_security_reference(self) -> None:
        for name, _locale in CASES:
            with self.subTest(doc=name):
                self.assertNotIn("SECURITY", _section_6(name))


class TestTheSectionMatchesTheEndpoint(unittest.TestCase):
    def test_the_request_field_comes_before_the_env_var(self) -> None:
        for name, _locale in CASES:
            section = _section_6(name)
            with self.subTest(doc=name):
                self.assertLess(
                    section.index("`editor`"),
                    section.index("`AI_INTERVENTION_AGENT_OPEN_WITH`"),
                )
                self.assertLess(
                    section.index("`AI_INTERVENTION_AGENT_OPEN_WITH`"),
                    section.index("`cursor`"),
                )
                self.assertIn("api_token", section)


if __name__ == "__main__":
    unittest.main()

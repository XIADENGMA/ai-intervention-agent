"""``external_base_url`` 为 ``0.0.0.0`` / ``::`` 时不得视为手机可打开的地址。

``0.0.0.0`` 是绑定通配符，不是对外可达 URL。``is_loopback_url`` 须把未指定地址与 loopback 同等处理，
供 base URL 解析、网络检测 API 与 Bark 点击链判断「另一台设备能否打开」。

The Rust cutover removed the Python code that this file tested. Only the checks over the troubleshooting guides stay. The record is docs/rust-rewrite/cutover/tests-done-b.tsv.
"""

from __future__ import annotations

import json
import re
import unittest
from pathlib import Path

REPO_ROOT = Path(__file__).resolve().parents[1]


def _section_8(path: Path) -> str:
    text = path.read_text("utf-8")
    start = text.index("\n## 8. ")
    return text[start : text.index("\n## 9. ", start)]


def _base_url_texts(locale: str) -> tuple[dict[str, str], dict[str, str]]:
    web = json.loads(
        (
            REPO_ROOT
            / "src"
            / "ai_intervention_agent"
            / "static"
            / "locales"
            / f"{locale}.json"
        ).read_text("utf-8")
    )["settings"]
    panel = json.loads(
        (REPO_ROOT / "packages" / "vscode" / "locales" / f"{locale}.json").read_text(
            "utf-8"
        )
    )["settings"]["bark"]
    pick = lambda d: {k: v for k, v in d.items() if k.startswith("baseUrl")}  # noqa: E731
    return pick(web), pick(panel)


class TestTheTroubleshootingQuotesTheScreen(unittest.TestCase):
    CASES = (
        (
            "troubleshooting.md",
            "en",
            ("Your phone can open", "The link in the push", "No ", "Put the address"),
        ),
        (
            "troubleshooting.zh-CN.md",
            "zh-CN",
            ("手机点击推送后", "推送里的链接", "没有找到", "把下面的局域网地址"),
        ),
    )

    def test_each_quoted_status_begins_a_text_of_the_web_page_and_the_panel(
        self,
    ) -> None:
        for name, locale, starts in self.CASES:
            section = _section_8(REPO_ROOT / "docs" / name)
            quotes = [
                q
                for q in re.findall(r"`([^`]+)`", section.replace("\n     ", " "))
                if q.startswith(starts)
            ]
            web, panel = _base_url_texts(locale)
            with self.subTest(doc=name):
                self.assertGreaterEqual(len(quotes), 5, quotes)
            for quote in quotes:
                lead = quote.replace("<url>", "{url}").split("…", 1)[0].rstrip()
                with self.subTest(doc=name, quote=quote):
                    self.assertTrue(any(v.startswith(lead) for v in web.values()))
                    self.assertTrue(any(v.startswith(lead) for v in panel.values()))

    def test_the_button_is_named_as_on_screen(self) -> None:
        for name, locale, _starts in self.CASES:
            section = _section_8(REPO_ROOT / "docs" / name)
            web, panel = _base_url_texts(locale)
            with self.subTest(doc=name):
                self.assertEqual(web["baseUrlCopyLan"], panel["baseUrlCopyLan"])
                self.assertIn(f"**{web['baseUrlCopyLan']}**", section)

    def test_the_channel_table_lists_the_wildcard_among_the_suppressed(self) -> None:
        for name, _locale, _starts in self.CASES:
            text = (REPO_ROOT / "docs" / name).read_text("utf-8")
            start = text.index("\n## 4. ")
            bark_row = next(
                line
                for line in text[start : text.index("\n## 5. ", start)].splitlines()
                if line.startswith("| **Bark**")
            )
            with self.subTest(doc=name):
                self.assertIn("`0.0.0.0`", bark_row)
                self.assertIn("`::`", bark_row)

    def test_bark_action_is_named_by_a_value_it_takes(self) -> None:
        for name, _locale, _starts in self.CASES:
            section = _section_8(REPO_ROOT / "docs" / name)
            with self.subTest(doc=name):
                self.assertNotIn('"default"', section)
                self.assertIn('bark_action = "none"', section.replace("\n   ", " "))


if __name__ == "__main__":
    unittest.main()

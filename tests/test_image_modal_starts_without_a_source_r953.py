"""图片预览框里的 ``<img>`` 一开始就没有 ``src``，与关闭预览后一致。

空 ``src`` 会触发 ``error``；``image-upload.js`` 用 ``removeAttribute("src")`` 表示无图。
模板不得写空的 ``src``、``href`` 或 ``srcset``。
"""

from __future__ import annotations

import re
import unittest
from html.parser import HTMLParser
from pathlib import Path

REPO_ROOT = Path(__file__).resolve().parents[1]
TEMPLATES = REPO_ROOT / "src" / "ai_intervention_agent" / "templates"
IMAGE_UPLOAD_JS = (
    REPO_ROOT / "src" / "ai_intervention_agent" / "static" / "js" / "image-upload.js"
)

URL_ATTRIBUTES = ("src", "href", "srcset")


class _Collector(HTMLParser):
    def __init__(self) -> None:
        super().__init__()
        self.empty: list[tuple[str, str, int]] = []
        self.modal_image: dict[str, str | None] | None = None

    def handle_starttag(self, tag: str, attrs: list[tuple[str, str | None]]) -> None:
        values = dict(attrs)
        for name in URL_ATTRIBUTES:
            if name in values and not (values[name] or "").strip():
                self.empty.append((tag, name, self.getpos()[0]))
        if values.get("id") == "modal-image":
            self.modal_image = values

    handle_startendtag = handle_starttag


def _collect(path: Path) -> _Collector:
    collector = _Collector()
    collector.feed(path.read_text(encoding="utf-8"))
    return collector


class TestTheImageModalStartsWithoutASource(unittest.TestCase):
    def test_no_template_has_an_empty_url_attribute(self) -> None:
        templates = sorted(TEMPLATES.glob("*.html"))
        self.assertTrue(templates)
        for path in templates:
            with self.subTest(template=path.name):
                self.assertEqual(_collect(path).empty, [])

    def test_the_modal_image_has_no_source_until_one_is_shown(self) -> None:
        modal_image = _collect(TEMPLATES / "web_ui.html").modal_image
        self.assertIsNotNone(modal_image)
        assert modal_image is not None
        self.assertNotIn("src", modal_image)
        self.assertEqual(modal_image.get("alt"), "")

    def test_closing_the_modal_returns_to_that_state(self) -> None:
        source = IMAGE_UPLOAD_JS.read_text(encoding="utf-8")
        self.assertRegex(source, re.compile(r'modalImage\.removeAttribute\("src"\)'))


if __name__ == "__main__":
    unittest.main()

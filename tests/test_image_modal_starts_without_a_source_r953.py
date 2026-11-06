"""R953 回归护栏：图片预览框里的 ``<img>`` 一开始就没有 ``src``，和关上之后一样。

背景：``web_ui.html`` 写着 ``<img id="modal-image" src="" alt="" />``。空的 ``src`` 按 HTML
规范直接是“坏图”，页面一加载就对这个元素派发一次 ``error`` 事件（真实 Chromium 里在捕获
阶段能看到 ``error``，``target.src`` 是页面自己的地址）；``image-upload.js`` 关闭预览时用的是
``removeAttribute("src")``，也就是说代码认定的“没有图片”是没有这个属性，模板的初始状态和它
不一致。现在模板里不写 ``src``，所有模板也不再有空的 ``src`` / ``href`` / ``srcset``。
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

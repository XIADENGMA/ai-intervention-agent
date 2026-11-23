"""MCP tool description must state that raw HTML in ``message`` is shown as plain text.

The page and the VS Code panel escape tags (only ``<br>`` breaks lines). Tests read
``tool.to_mcp_tool()`` output and match the live renderer contract.
"""

from __future__ import annotations

import asyncio
import re
from html.parser import HTMLParser
from typing import Any

import pytest

from ai_intervention_agent.server import mcp
from tests.test_raw_html_is_shown_as_text_r1058 import (
    VARIANT_PARAMS,
    Variant,
    needs_node,
)
from tests.test_raw_html_is_shown_as_text_r1058 import run as render_with

SENTENCE = (
    "Raw HTML is not rendered: every tag is shown as text, except that `<br>` is a "
    "line break, so write formatting in Markdown."
)


@pytest.fixture(scope="module")
def definition() -> dict[str, Any]:
    tool = asyncio.run(mcp.get_tool("interactive_feedback"))
    assert tool is not None
    return tool.to_mcp_tool().model_dump(mode="json", exclude_none=True, by_alias=True)


def _flat(text: str) -> str:
    return " ".join(text.split())


class _Elements(HTMLParser):
    def __init__(self) -> None:
        super().__init__()
        self.tags: list[str] = []
        self.text: list[str] = []

    def handle_starttag(self, tag: str, attrs: list[tuple[str, str | None]]) -> None:
        self.tags.append(tag)

    def handle_data(self, data: str) -> None:
        self.text.append(data)


def _read(html: str) -> _Elements:
    parser = _Elements()
    parser.feed(html)
    return parser


def test_the_message_parameter_says_raw_html_is_shown_as_text(
    definition: dict[str, Any],
) -> None:
    text = _flat(definition["inputSchema"]["properties"]["message"]["description"])

    assert SENTENCE in text


def test_the_sentence_sits_with_what_markdown_supports(
    definition: dict[str, Any],
) -> None:
    text = _flat(definition["inputSchema"]["properties"]["message"]["description"])

    supports = text.index("Supports CommonMark")
    html = text.index("Raw HTML is not rendered")
    images = text.index("To show a screenshot")
    assert supports < html < images


@needs_node
@pytest.mark.parametrize("variant", VARIANT_PARAMS)
def test_the_sentence_is_what_the_clients_render(variant: Variant) -> None:
    text = "Press <kbd>Esc</kbd> to stop<br>then <div>x</div>"
    html = render_with(variant, texts={"x": text})["html"]["x"]

    shown = _read(html)
    assert "kbd" not in shown.tags and "div" not in shown.tags, html
    assert "<kbd>Esc</kbd>" in "".join(shown.text), html
    assert "<div>x</div>" in "".join(shown.text), html
    assert shown.tags.count("br") == 1, html


@needs_node
@pytest.mark.parametrize("variant", VARIANT_PARAMS)
def test_the_sentence_names_the_one_tag_that_is_not_text(variant: Variant) -> None:
    named = re.findall(r"`<(\w+)>`", SENTENCE)

    assert named == ["br"]
    html = render_with(variant, texts={"x": "a<br>b<br/>c<BR />d<hr>e"})["html"]["x"]
    assert _read(html).tags.count("br") == 3, html
    assert "hr" not in _read(html).tags, html

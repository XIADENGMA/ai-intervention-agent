"""R1060: the tool description says what the feedback UI does with raw HTML in the message.

The ``message`` parameter said "Supports CommonMark / GitHub-Flavored Markdown" and nothing about
HTML.  An agent writes what it writes in a README: ``<kbd>Esc</kbd>``, ``<details>``,
``<div align=center>``.  Since R1058 every such tag is text on the web page, in the VS Code panel
and on the server (``Press <kbd>Esc</kbd>`` is printed as written), and only ``<br>`` is a line
break, but the one place the agent reads, the tool definition, did not say so, so it kept
wrapping text in tags that were then shown to the user.

The description now has one sentence for it, right after the list of what Markdown supports.  R873
keeps the description English, free of development ids and of this package's file names; the two
tests here read the definition the way a client receives it (``tool.to_mcp_tool()``) and hold the
sentence to the server's renderer, so that the day raw HTML is let through again the sentence
fails with it instead of staying behind as a promise nobody keeps.  (R1058 compares the three
renderers with each other.)

Pattern: A + runtime contract.
"""

from __future__ import annotations

import asyncio
import re
from html.parser import HTMLParser
from typing import Any

import pytest

from ai_intervention_agent.server import mcp
from ai_intervention_agent.web_ui import WebFeedbackUI

SENTENCE = (
    "Raw HTML is not rendered: every tag is shown as text, except that `<br>` is a "
    "line break, so write formatting in Markdown."
)


@pytest.fixture(scope="module")
def definition() -> dict[str, Any]:
    tool = asyncio.run(mcp.get_tool("interactive_feedback"))
    assert tool is not None
    return tool.to_mcp_tool().model_dump(mode="json", exclude_none=True, by_alias=True)


@pytest.fixture(scope="module")
def server() -> WebFeedbackUI:
    instance = WebFeedbackUI(prompt="r1060", task_id="r1060", port=19060)
    instance.app.config["TESTING"] = True
    instance.limiter.enabled = False
    return instance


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


def test_the_sentence_is_what_the_server_renders(server: WebFeedbackUI) -> None:
    html = server.render_markdown("Press <kbd>Esc</kbd> to stop<br>then <div>x</div>")

    shown = _read(html)
    assert "kbd" not in shown.tags and "div" not in shown.tags, html
    assert "<kbd>Esc</kbd>" in "".join(shown.text), html
    assert "<div>x</div>" in "".join(shown.text), html
    assert shown.tags.count("br") == 1, html


def test_the_sentence_names_the_one_tag_that_is_not_text(server: WebFeedbackUI) -> None:
    named = re.findall(r"`<(\w+)>`", SENTENCE)

    assert named == ["br"]
    html = server.render_markdown("a<br>b<br/>c<BR />d<hr>e")
    assert _read(html).tags.count("br") == 3, html
    assert "hr" not in _read(html).tags, html

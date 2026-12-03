"""Local ``<img src="...">`` in an MCP message becomes a Markdown image after upload.

Raw HTML renders as text in all clients, so the whole tag is replaced by ``![alt](/api/tasks/<id>/images/N)``
with a sanitized alt (one line, max 300 chars, escapes that would break Markdown).

After the cutover the Python product and the page scripts are gone. This file keeps the tests that read files that stay: the page template, the stylesheets, the locales, the guides and the VS Code panel.
"""

from __future__ import annotations

from pathlib import Path

import pytest

REPO_ROOT = Path(__file__).resolve().parent.parent


# --------------------------------------------------------------------------------------
# the documents say what happens


class TestTheDocsSayWhatHappens:
    @pytest.mark.parametrize(
        ("path", "sentence"),
        [
            (
                "docs/configuration.md",
                "shows a Markdown image in its place that keeps only the tag's `alt` text",
            ),
            (
                "docs/configuration.zh-CN.md",
                "标签会被一张 Markdown 图片取代，只保留标签的 `alt` 文本",
            ),
            (
                "docs/mcp_tools.md",
                "An `<img>` tag is shown as a Markdown image that keeps only its `alt` text",
            ),
            (
                "docs/mcp_tools.zh-CN.md",
                "`<img>` 标签会显示成一张只保留 `alt` 文本的 Markdown 图片",
            ),
            (
                "docs/mcp_tools.md",
                "Raw HTML is shown as text; only `<br>` breaks a line",
            ),
            (
                "docs/mcp_tools.zh-CN.md",
                "原始 HTML 按文字显示，只有 `<br>` 会换行",
            ),
        ],
    )
    def test_the_sentence_is_there(self, path: str, sentence: str) -> None:
        text = " ".join((REPO_ROOT / path).read_text(encoding="utf-8").split())
        assert sentence in text

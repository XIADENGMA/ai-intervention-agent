"""R1056: a single line break in the agent's message is a line break on the web page, as it is in the panel.

The same message is drawn by two renderers.  The VS Code panel shows the HTML that the server makes with
Python-Markdown and its ``nl2br`` extension (``web_ui._MD_EXTENSIONS``), and its fallback renderer is
``marked`` with ``breaks: true``; the browser page renders ``prompt`` itself with ``marked`` and configured it
with ``mangle`` and ``headerIds`` only, so ``breaks`` stayed at the default ``false``.  A message written as

    Step one: open the file
    Step two: edit it
    Step three: save

was three lines in the panel and one run-on paragraph (``Step one: open the file Step two: edit it ...``) on the
page.  Agents write their messages with single line breaks all the time, and CommonMark's rule that a single
newline is a space is not what they, or the person reading the page, expect.

Both places that configure ``marked`` for the page (``configureMarkedSecurity`` in ``app.js`` and
``configureMarkedSecurityOnce`` in ``multi_task.js``; whichever script runs first configures, the other is a
no-op) now pass ``breaks: true``.  What does not change: a blank line still separates paragraphs, two trailing
spaces are still one line break (not two), the lines of a code fence and the items of a list stay what they were.

Pattern: C + Node runtime (the real configuration functions run against the real ``marked.js``).
"""

from __future__ import annotations

import json
import re
import shutil
import subprocess
from pathlib import Path

import pytest

REPO_ROOT = Path(__file__).resolve().parent.parent
STATIC_JS = REPO_ROOT / "src" / "ai_intervention_agent" / "static" / "js"
MARKED_JS = STATIC_JS / "marked.js"
APP_JS = STATIC_JS / "app.js"
MULTI_TASK_JS = STATIC_JS / "multi_task.js"
APP_MIN_JS = STATIC_JS / "app.min.js"
MULTI_TASK_MIN_JS = STATIC_JS / "multi_task.min.js"

pytestmark = pytest.mark.skipif(
    shutil.which("node") is None, reason="node runtime unavailable"
)

# (file, the function that configures marked for the page)
CONFIGURATORS = [
    pytest.param(APP_JS, "configureMarkedSecurity", id="app.js"),
    pytest.param(MULTI_TASK_JS, "configureMarkedSecurityOnce", id="multi_task.js"),
]

HARNESS = r"""
const vm = require('vm');
const fs = require('fs');
const lib = vm.createContext({});
vm.runInContext(fs.readFileSync(process.env.R1056_MARKED, 'utf8'), lib);
const sandbox = vm.createContext({
  marked: lib.marked,
  window: {},
  console: { warn() {}, error() {}, log() {}, debug() {}, info() {} },
});
vm.runInContext(process.env.R1056_FUNCTION + '\n' + process.env.R1056_NAME + '();', sandbox);
const out = {};
for (const [name, text] of Object.entries(JSON.parse(process.env.R1056_TEXTS))) {
  out[name] = lib.marked.parse(text);
}
process.stdout.write(JSON.stringify({ out, flag: sandbox.window.__aiiaMarkedSecurityConfigured }));
"""


def extract_function(source: str, name: str) -> str:
    start = source.index(f"function {name}(")
    open_brace = source.index("{", start)
    depth = 1
    index = open_brace + 1
    while depth:
        char = source[index]
        depth += (char == "{") - (char == "}")
        index += 1
    return source[start:index]


def render(path: Path, name: str, texts: dict[str, str]) -> dict[str, str]:
    import os

    env = {
        **os.environ,
        "R1056_MARKED": str(MARKED_JS),
        "R1056_FUNCTION": extract_function(path.read_text(encoding="utf-8"), name),
        "R1056_NAME": name,
        "R1056_TEXTS": json.dumps(texts),
    }
    done = subprocess.run(
        ["node", "-e", HARNESS],
        env=env,
        capture_output=True,
        text=True,
        timeout=30,
        check=False,
    )
    assert done.returncode == 0, done.stderr
    result = json.loads(done.stdout)
    assert result["flag"] is True, "the configuration function did not finish"
    return result["out"]


def breaks(html: str) -> int:
    return len(re.findall(r"<br\s*/?>", html))


def paragraphs(html: str) -> int:
    return html.count("<p>")


TEXTS = {
    "steps": "Step one: open the file\nStep two: edit it\nStep three: save",
    "cjk": "第一行\n第二行",
    "paragraphs": "first paragraph\n\nsecond paragraph",
    "hard": "one  \ntwo",
    "hard_and_soft": "one  \ntwo\nthree",
    "fence": "```\nx = 1\ny = 2\n```",
    "list": "- a\n- b\n- c",
    "list_item_two_lines": "- a\n  continued\n- b",
    "quote": "> one\n> two",
    "table": "| a | b |\n|---|---|\n| 1 | 2 |",
    "heading_then_text": "# Title\nline",
    "trailing_newline": "one\ntwo\n",
}


@pytest.mark.parametrize(("path", "name"), CONFIGURATORS)
class TestEveryLineBreakIsDrawn:
    def test_single_line_breaks_are_line_breaks(self, path: Path, name: str) -> None:
        out = render(path, name, TEXTS)
        assert breaks(out["steps"]) == 2
        assert paragraphs(out["steps"]) == 1
        assert breaks(out["cjk"]) == 1
        assert breaks(out["quote"]) == 1

    def test_the_lines_stay_in_the_order_they_were_written(
        self, path: Path, name: str
    ) -> None:
        out = render(path, name, TEXTS)
        lines = re.split(r"<br\s*/?>\s*", re.sub(r"</?p>", "", out["steps"]).strip())
        assert [line.strip() for line in lines] == [
            "Step one: open the file",
            "Step two: edit it",
            "Step three: save",
        ]

    def test_a_blank_line_still_makes_a_new_paragraph(
        self, path: Path, name: str
    ) -> None:
        out = render(path, name, TEXTS)
        assert paragraphs(out["paragraphs"]) == 2
        assert breaks(out["paragraphs"]) == 0

    def test_two_trailing_spaces_are_one_line_break_not_two(
        self, path: Path, name: str
    ) -> None:
        out = render(path, name, TEXTS)
        assert breaks(out["hard"]) == 1
        assert breaks(out["hard_and_soft"]) == 2

    def test_code_lists_and_tables_do_not_gain_breaks(
        self, path: Path, name: str
    ) -> None:
        out = render(path, name, TEXTS)
        assert breaks(out["fence"]) == 0
        assert "x = 1\ny = 2" in out["fence"]
        assert breaks(out["list"]) == 0
        assert out["list"].count("<li>") == 3
        assert breaks(out["table"]) == 0
        assert breaks(out["heading_then_text"]) == 0

    def test_a_continued_list_item_breaks_inside_the_item(
        self, path: Path, name: str
    ) -> None:
        out = render(path, name, TEXTS)
        assert out["list_item_two_lines"].count("<li>") == 2
        assert breaks(out["list_item_two_lines"]) == 1

    def test_a_trailing_newline_adds_nothing(self, path: Path, name: str) -> None:
        out = render(path, name, TEXTS)
        assert breaks(out["trailing_newline"]) == 1


class TestThePageAndThePanelAgree:
    """The server draws the panel's message with Python-Markdown; the line structure must be the same."""

    @staticmethod
    def lines_of(html: str) -> list[str]:
        """What a reader sees line by line: only a break or the end of a block ends a line.

        The newlines that the renderers leave inside the text are spaces to a browser, so they are
        collapsed first; otherwise a page that ignores the line breaks would look the same as the panel.
        """
        line_end = "\x01"
        text = re.sub(r"<br\s*/?>", line_end, html)
        text = re.sub(r"</(p|li|h[1-6]|blockquote)>", line_end, text)
        text = re.sub(r"<[^>]+>", "", text)
        text = re.sub(r"\s+", " ", text)
        return [line.strip() for line in text.split(line_end) if line.strip()]

    @pytest.mark.parametrize("name", ["steps", "cjk", "hard_and_soft", "quote"])
    def test_the_same_lines_come_out(self, name: str) -> None:
        import markdown

        from ai_intervention_agent import web_ui

        server = markdown.Markdown(
            extensions=web_ui._MD_EXTENSIONS,
            extension_configs=web_ui._MD_EXTENSION_CONFIGS,
        ).convert(TEXTS[name])
        page = render(APP_JS, "configureMarkedSecurity", TEXTS)[name]
        assert self.lines_of(page) == self.lines_of(server)


class TestTheShippedFilesSayTheSame:
    @pytest.mark.parametrize(
        ("source", "minified"),
        [
            pytest.param(APP_JS, APP_MIN_JS, id="app"),
            pytest.param(MULTI_TASK_JS, MULTI_TASK_MIN_JS, id="multi_task"),
        ],
    )
    def test_setoptions_carries_breaks_in_source_and_in_the_minified_file(
        self, source: Path, minified: Path
    ) -> None:
        assert re.search(
            r"marked\.setOptions\(\{[^}]*\bbreaks:\s*true\b", source.read_text("utf-8")
        )
        assert re.search(
            r"marked\.setOptions\(\{[^}]*\bbreaks:true\b", minified.read_text("utf-8")
        )

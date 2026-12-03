"""面板的 ``marked`` 配置须把单行换行渲染为换行。

面板侧 ``configureMarkedOnce`` 设 ``breaks: true``。空行仍分段，代码块与
列表规则不变。Node 运行真实配置函数与 ``marked.min.js``。

The Rust cutover removed the Python code that this file tested. The checks that ran the page script and its minified copy are gone. The checks of the VS Code panel stay. The record is docs/rust-rewrite/cutover/tests-done-b.tsv.
"""

from __future__ import annotations

import json
import re
import shutil
import subprocess
from pathlib import Path

import pytest

REPO_ROOT = Path(__file__).resolve().parent.parent
PANEL = REPO_ROOT / "packages" / "vscode"

pytestmark = pytest.mark.skipif(
    shutil.which("node") is None, reason="node runtime unavailable"
)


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


PANEL_HARNESS = r"""
const vm = require('vm');
const fs = require('fs');
const sandbox = vm.createContext({ console: { warn() {}, error() {}, log() {}, debug() {}, info() {} } });
vm.runInContext(fs.readFileSync(process.env.R1056_MARKED, 'utf8'), sandbox);
vm.runInContext(
  'let markedOptionsConfigured = false\nfunction log() {}\n' + process.env.R1056_FUNCTIONS + '\nconfigureMarkedOnce()',
  sandbox
);
const out = {};
for (const [name, text] of Object.entries(JSON.parse(process.env.R1056_TEXTS))) {
  out[name] = sandbox.marked.parse(text);
}
process.stdout.write(JSON.stringify({ out, flag: vm.runInContext('markedOptionsConfigured', sandbox) }));
"""


def render_panel(texts: dict[str, str]) -> dict[str, str]:
    """Render with the panel's own ``configureMarkedOnce`` and the helpers it calls."""
    import os

    source = (PANEL / "webview-ui.js").read_text(encoding="utf-8")
    functions = "\n".join(
        extract_function(source, name)
        for name in ("cjkFriendlyEmphasis", "rawHtmlAsText", "configureMarkedOnce")
    )
    env = {
        **os.environ,
        "R1056_MARKED": str(PANEL / "marked.min.js"),
        "R1056_FUNCTIONS": functions,
        "R1056_TEXTS": json.dumps(texts),
    }
    done = subprocess.run(
        ["node", "-e", PANEL_HARNESS],
        env=env,
        capture_output=True,
        text=True,
        timeout=30,
        check=False,
    )
    assert done.returncode == 0, done.stderr
    result = json.loads(done.stdout)
    assert result["flag"] is True, "the panel configuration did not finish"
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


class TestEveryLineBreakIsDrawn:
    def test_single_line_breaks_are_line_breaks(self) -> None:
        out = render_panel(TEXTS)
        assert breaks(out["steps"]) == 2
        assert paragraphs(out["steps"]) == 1
        assert breaks(out["cjk"]) == 1
        assert breaks(out["quote"]) == 1

    def test_the_lines_stay_in_the_order_they_were_written(self) -> None:
        out = render_panel(TEXTS)
        lines = re.split(r"<br\s*/?>\s*", re.sub(r"</?p>", "", out["steps"]).strip())
        assert [line.strip() for line in lines] == [
            "Step one: open the file",
            "Step two: edit it",
            "Step three: save",
        ]

    def test_a_blank_line_still_makes_a_new_paragraph(self) -> None:
        out = render_panel(TEXTS)
        assert paragraphs(out["paragraphs"]) == 2
        assert breaks(out["paragraphs"]) == 0

    def test_two_trailing_spaces_are_one_line_break_not_two(self) -> None:
        out = render_panel(TEXTS)
        assert breaks(out["hard"]) == 1
        assert breaks(out["hard_and_soft"]) == 2

    def test_code_lists_and_tables_do_not_gain_breaks(self) -> None:
        out = render_panel(TEXTS)
        assert breaks(out["fence"]) == 0
        assert "x = 1\ny = 2" in out["fence"]
        assert breaks(out["list"]) == 0
        assert out["list"].count("<li>") == 3
        assert breaks(out["table"]) == 0
        assert breaks(out["heading_then_text"]) == 0

    def test_a_continued_list_item_breaks_inside_the_item(self) -> None:
        out = render_panel(TEXTS)
        assert out["list_item_two_lines"].count("<li>") == 2
        assert breaks(out["list_item_two_lines"]) == 1

    def test_a_trailing_newline_adds_nothing(self) -> None:
        out = render_panel(TEXTS)
        assert breaks(out["trailing_newline"]) == 1

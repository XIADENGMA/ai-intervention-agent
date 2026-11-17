"""``header_label`` 文档须与实现一致：任务标签页的短名称。

窗格顶栏已去掉；``header_label`` 只用于标签页标题（完整 ID 在 tooltip）。
``.header-info-container``、``.task-header-chip`` 在 CSS 里隐藏，但工具说明和文档仍写 chip。

文档与代码不一致时以代码为准：说明应写“标签页短名，省略则用任务 ID”。
本文件把文档/说明与网页、面板的标签命名代码对齐。
"""

from __future__ import annotations

import inspect
import re
import unittest
from pathlib import Path

from ai_intervention_agent import server_feedback

REPO = Path(__file__).resolve().parents[1]
PAGE_JS = REPO / "src" / "ai_intervention_agent" / "static" / "js" / "multi_task.js"
PANEL_JS = REPO / "packages" / "vscode" / "webview-ui.js"


def _read(rel: str) -> str:
    return (REPO / rel).read_text(encoding="utf-8")


def _description() -> str:
    source = inspect.getsource(server_feedback)
    block = re.search(
        r"header_label: str \| None = Field\(\s*default=None,\s*description=\((.*?)\),\s*\),",
        source,
        flags=re.S,
    )
    assert block, "the header_label field was not found"
    return "".join(re.findall(r'"((?:[^"\\]|\\.)*)"', block.group(1)))


def _lines(rel: str) -> list[str]:
    return [line for line in _read(rel).splitlines() if "header_label" in line]


class TestTheToolDescription(unittest.TestCase):
    def test_it_says_tab_and_task_id(self) -> None:
        text = _description()
        self.assertIn("tab", text)
        self.assertIn("task ID", text)
        self.assertIn("If omitted or empty, the tab shows the task ID.", text)

    def test_it_no_longer_promises_a_chip_above_the_prompt(self) -> None:
        text = _description().lower()
        for word in ("chip", "above the prompt", "task pane"):
            with self.subTest(word=word):
                self.assertNotIn(word, text)


class TestTheDocs(unittest.TestCase):
    def test_every_header_label_line_drops_the_chip(self) -> None:
        for rel in (
            "README.md",
            "README.zh-CN.md",
            "docs/mcp_tools.md",
            "docs/mcp_tools.zh-CN.md",
            "docs/architecture.md",
            "docs/architecture.zh-CN.md",
        ):
            for line in _lines(rel):
                with self.subTest(doc=rel, line=line[:60]):
                    self.assertNotIn("chip", line.lower())

    def test_the_summaries_name_the_tab(self) -> None:
        for rel, word in (
            ("README.md", "tab"),
            ("README.zh-CN.md", "标签页"),
            ("docs/architecture.md", "tab"),
            ("docs/architecture.zh-CN.md", "标签页"),
        ):
            with self.subTest(doc=rel):
                self.assertTrue(any(word in line for line in _lines(rel)))

    def test_the_example_result_describes_a_tab(self) -> None:
        self.assertIn("The user sees a tab named `Auth`", _read("docs/mcp_tools.md"))
        self.assertIn(
            "用户看到名为 `Auth` 的任务标签页", _read("docs/mcp_tools.zh-CN.md")
        )
        self.assertIn("Reads tab name + prompt", _read("docs/architecture.md"))
        self.assertIn("看标签页名称 + prompt", _read("docs/architecture.zh-CN.md"))


class TestTheCodeNamesTheTab(unittest.TestCase):
    def test_the_page_uses_the_label_and_keeps_the_id_in_the_tooltip(self) -> None:
        page = PAGE_JS.read_text(encoding="utf-8")
        self.assertIn("displayName = clampTabHeaderLabel(task.header_label);", page)
        self.assertIn("textSpan.title = `${task.task_id}\\n${tooltipSuffix}`;", page)

    def test_the_panel_uses_the_label_and_keeps_the_id_in_the_tooltip(self) -> None:
        panel = PANEL_JS.read_text(encoding="utf-8")
        self.assertRegex(
            panel,
            r"const tabLabel =\s*typeof task\.header_label === 'string' && "
            r"task\.header_label\.trim\(\) !== ''\s*\? clampTabHeaderLabel\(task\.header_label\)"
            r"\s*: task\.task_id",
        )
        self.assertIn("taskId.title = task.task_id", panel)


class TestTheHttpApiText(unittest.TestCase):
    def test_every_description_names_the_tab(self) -> None:
        source = _read("src/ai_intervention_agent/web_ui_routes/task.py")
        described = re.findall(
            r"^\s+header_label:\n(?:\s+(?:type|nullable|maxLength): .*\n)*"
            r"\s+description: (.*)$",
            source,
            flags=re.M,
        )
        self.assertGreaterEqual(len(described), 3, described)
        for text in described:
            with self.subTest(text=text[:40]):
                self.assertIn("标签页", text)
                self.assertNotIn("chip", text.lower())
                self.assertNotIn("渲染在", text)


class TestOnlyTheTabsReadIt(unittest.TestCase):
    def test_no_other_script_or_template_reads_the_label(self) -> None:
        sources = [
            *(REPO / "src" / "ai_intervention_agent" / "static" / "js").glob("*.js"),
            *(REPO / "src" / "ai_intervention_agent" / "templates").glob("*.html"),
            *(REPO / "packages" / "vscode").glob("*.js"),
            *(REPO / "packages" / "vscode").glob("*.ts"),
        ]
        readers = sorted(
            path.relative_to(REPO).as_posix()
            for path in sources
            if ".min." not in path.name
            and "header_label" in path.read_text(encoding="utf-8")
        )
        self.assertEqual(
            readers,
            [
                "packages/vscode/webview-ui.js",
                "src/ai_intervention_agent/static/js/multi_task.js",
            ],
        )


if __name__ == "__main__":
    unittest.main()

"""R998 回归护栏：``header_label`` 被说成它实际的样子——任务标签页的短名称。

背景：R699 / R700（用户决定）撤掉了任务窗格顶部那一行，``header_label`` 从此只用作任务标签页的
名字（完整 ID 留在标签页的提示里）；两边的“小标签”元素一直被 CSS 藏着（网页
``.header-info-container``、面板 ``.task-header-chip`` 都是 ``display: none``）。但 agent 读到的工具说明
仍写着“提示语上方的 chip，不传就不显示”，README 说“context chips”，``mcp_tools`` 的示例和“UX 效果”、
架构文档的参数表和时序图也都还是 chip。R896 已经这样修过 ``iteration_label`` 的说明。

文档与代码冲突时以代码为准：说明和文档改成“标签页的短名称，不传就显示任务 ID”；这里把它们和
网页、面板实际给标签页起名的代码绑在一起。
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
        self.assertIn("the user sees a tab named `Auth`", _read("docs/mcp_tools.md"))
        self.assertIn(
            "用户看到名为 `Auth` 的任务标签页", _read("docs/mcp_tools.zh-CN.md")
        )
        self.assertIn("Reads tab name + prompt", _read("docs/architecture.md"))
        self.assertIn("看标签页名称 + prompt", _read("docs/architecture.zh-CN.md"))


class TestTheCodeNamesTheTab(unittest.TestCase):
    def test_the_page_uses_the_label_and_keeps_the_id_in_the_tooltip(self) -> None:
        page = PAGE_JS.read_text(encoding="utf-8")
        self.assertIn("displayName = task.header_label.trim().slice(0, 16);", page)
        self.assertIn("textSpan.title = `${task.task_id}\\n${tooltipSuffix}`;", page)

    def test_the_panel_uses_the_label_and_keeps_the_id_in_the_tooltip(self) -> None:
        panel = PANEL_JS.read_text(encoding="utf-8")
        self.assertRegex(
            panel,
            r"const tabLabel =\s*typeof task\.header_label === 'string' && "
            r"task\.header_label\.trim\(\) !== ''\s*\? task\.header_label\.trim\(\)\.slice\(0, 16\)"
            r"\s*: task\.task_id",
        )
        self.assertIn("taskId.title = task.task_id", panel)


if __name__ == "__main__":
    unittest.main()

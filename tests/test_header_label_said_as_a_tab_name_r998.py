"""``header_label`` 文档须与实现一致：任务标签页的短名称。

窗格顶栏已去掉；``header_label`` 只用于标签页标题（完整 ID 在 tooltip）。
``.header-info-container``、``.task-header-chip`` 在 CSS 里隐藏，但工具说明和文档仍写 chip。

文档与代码不一致时以代码为准：说明应写“标签页短名，省略则用任务 ID”。
本文件把文档/说明与网页、面板的标签命名代码对齐。

After the cutover the Python product and the page scripts are gone. This file keeps the tests that read files that stay: the page template, the stylesheets, the locales, the guides and the VS Code panel.
"""

from __future__ import annotations

import unittest
from pathlib import Path

REPO = Path(__file__).resolve().parents[1]
PANEL_JS = REPO / "packages" / "vscode" / "webview-ui.js"


def _read(rel: str) -> str:
    return (REPO / rel).read_text(encoding="utf-8")


def _lines(rel: str) -> list[str]:
    return [line for line in _read(rel).splitlines() if "header_label" in line]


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
    def test_the_panel_uses_the_label_and_keeps_the_id_in_the_tooltip(self) -> None:
        panel = PANEL_JS.read_text(encoding="utf-8")
        self.assertRegex(
            panel,
            r"const tabLabel =\s*typeof task\.header_label === 'string' && "
            r"task\.header_label\.trim\(\) !== ''\s*\? clampTabHeaderLabel\(task\.header_label\)"
            r"\s*: task\.task_id",
        )
        self.assertIn("taskId.title = task.task_id", panel)


if __name__ == "__main__":
    unittest.main()

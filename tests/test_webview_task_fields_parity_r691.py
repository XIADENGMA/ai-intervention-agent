"""``/api/config`` 返回任务级 UI 字段，与 Web UI 一致。

``feedback_placeholder``、``header_label`` 等字段网页从 ``/api/tasks`` 拿到，
扩展 webview 走 ``/api/config``，以前缺这些键。

测试锁定后端 JSON 与扩展源码对这些字段的消费。

The Rust cutover removed the Python code that this file tested. Only the VS Code panel source checks stay. The record is docs/rust-rewrite/cutover/tests-done-b.tsv.
"""

from __future__ import annotations

import re
import unittest
from pathlib import Path

REPO_ROOT = Path(__file__).resolve().parents[1]
WEBVIEW_TS = REPO_ROOT / "packages" / "vscode" / "webview.ts"
WEBVIEW_UI_JS = REPO_ROOT / "packages" / "vscode" / "webview-ui.js"
WEBVIEW_CSS = REPO_ROOT / "packages" / "vscode" / "webview.css"


class TestWebviewSourceContract(unittest.TestCase):
    """扩展端必须消费三个字段（源码契约）。"""

    def setUp(self) -> None:
        self.ts = WEBVIEW_TS.read_text(encoding="utf-8")
        self.js = WEBVIEW_UI_JS.read_text(encoding="utf-8")

    def test_header_label_names_the_tab(self) -> None:
        match = re.search(r"const tabLabel =.*?: task\.task_id", self.js, re.DOTALL)
        assert match is not None
        self.assertIn("clampTabHeaderLabel(task.header_label)", match.group(0))

    def test_placeholder_updater_wired(self) -> None:
        self.assertIn("function updateFeedbackPlaceholder(", self.js)
        self.assertIn("updateFeedbackPlaceholder(config.feedback_placeholder)", self.js)

    def test_the_hidden_header_chip_is_gone(self) -> None:
        # Header chip above the prompt was removed; webview must not render it.
        self.assertNotIn("taskHeaderChip", self.ts)
        self.assertNotIn("updateHeaderChip", self.js)
        self.assertNotIn(".task-header-chip", WEBVIEW_CSS.read_text(encoding="utf-8"))


if __name__ == "__main__":
    unittest.main()

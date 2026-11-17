"""``/api/config`` 返回任务级 UI 字段，与 Web UI 一致。

``feedback_placeholder``、``header_label`` 等字段网页从 ``/api/tasks`` 拿到，
扩展 webview 走 ``/api/config``，以前缺这些键。

测试锁定后端 JSON 与扩展源码对这些字段的消费。
"""

from __future__ import annotations

import json
import re
import unittest
from pathlib import Path

REPO_ROOT = Path(__file__).resolve().parents[1]
WEBVIEW_TS = REPO_ROOT / "packages" / "vscode" / "webview.ts"
WEBVIEW_UI_JS = REPO_ROOT / "packages" / "vscode" / "webview-ui.js"
WEBVIEW_CSS = REPO_ROOT / "packages" / "vscode" / "webview.css"
LOCALES_DIR = REPO_ROOT / "packages" / "vscode" / "locales"

TASK_LEVEL_FIELDS = ("feedback_placeholder", "header_label")


class TestApiConfigCarriesTaskLevelFields(unittest.TestCase):
    """运行时行为：/api/config 必须返回三个任务级字段。"""

    @classmethod
    def setUpClass(cls) -> None:
        from ai_intervention_agent.task_queue_singleton import get_task_queue
        from ai_intervention_agent.web_ui import WebFeedbackUI

        cls.ui = WebFeedbackUI(
            prompt="R691 字段契约测试",
            task_id="r691-field-parity",
            port=8981,
        )
        cls.app = cls.ui.app
        cls.app.config["TESTING"] = True
        cls.client = cls.app.test_client()

        cls.task_queue = get_task_queue()
        cls.task_queue.add_task(
            task_id="r691-task",
            prompt="# R691",
            predefined_options=["A"],
            auto_resubmit_timeout=240,
            feedback_placeholder="Paste the stack trace",
            header_label="Auth",
        )
        cls.task_queue.set_active_task("r691-task")

    @classmethod
    def tearDownClass(cls) -> None:
        cls.task_queue.remove_task("r691-task")

    def test_active_task_branch_returns_all_three_fields(self) -> None:
        resp = self.client.get("/api/config")
        self.assertEqual(resp.status_code, 200)
        data = json.loads(resp.data)
        self.assertEqual(data.get("task_id"), "r691-task")
        for field in TASK_LEVEL_FIELDS:
            with self.subTest(field=field):
                self.assertIn(
                    field,
                    data,
                    f"/api/config 缺少任务级字段 {field}",
                )
        self.assertEqual(data.get("feedback_placeholder"), "Paste the stack trace")
        self.assertEqual(data.get("header_label"), "Auth")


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

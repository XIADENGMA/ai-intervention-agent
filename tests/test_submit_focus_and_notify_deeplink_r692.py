"""提交后聚焦下一任务输入框；插件通知在回到面板时切换到对应任务。

聚焦请求带时间戳，渲染下一任务时消费；过期作废。
隐藏 webview 时记下首个新任务 id，120s 内可见时发 ``switchToTask``。
本文件锁源码契约。
"""

from __future__ import annotations

import re
import unittest
from pathlib import Path

from tests.test_multi_task_poll_controller_lifecycle_r452 import MULTI_TASK_JS
from tests.test_multi_task_tab_active_sync_loop_r610 import _extract_function_body

REPO_ROOT = Path(__file__).resolve().parents[1]
WEBVIEW_TS = REPO_ROOT / "packages" / "vscode" / "webview.ts"
WEBVIEW_UI_JS = REPO_ROOT / "packages" / "vscode" / "webview-ui.js"


def _web_source() -> str:
    return MULTI_TASK_JS.read_text(encoding="utf-8")


class TestWebSubmitFocus(unittest.TestCase):
    """web 端：提交成功 → 登记聚焦请求 → 任务详情渲染后消费。"""

    def test_focus_helpers_defined(self) -> None:
        source = _web_source()
        self.assertIn("function requestFeedbackInputFocus(", source)
        self.assertIn("function maybeApplyPendingInputFocus(", source)

    def test_submit_success_requests_focus(self) -> None:
        body = _extract_function_body(_web_source(), "submitTaskFeedback")
        self.assertIn(
            "requestFeedbackInputFocus()",
            body,
            "提交成功路径必须登记聚焦请求",
        )

    def test_load_task_details_consumes_focus_request(self) -> None:
        body = _extract_function_body(_web_source(), "loadTaskDetails")
        self.assertIn(
            "maybeApplyPendingInputFocus()",
            body,
            "任务详情渲染完成后必须消费待处理的聚焦请求",
        )

    def test_focus_request_has_freshness_window(self) -> None:
        body = _extract_function_body(_web_source(), "maybeApplyPendingInputFocus")
        self.assertIn(
            "FOCUS_REQUEST_FRESH_MS",
            body,
            "聚焦请求必须有过期时间窗，防止迟到请求抢焦点",
        )

    def test_focus_skips_hidden_textarea(self) -> None:
        body = _extract_function_body(_web_source(), "maybeApplyPendingInputFocus")
        self.assertIn(
            'display === "none"',
            body,
            "textarea 隐藏时必须跳过聚焦",
        )


class TestVscodeSubmitFocus(unittest.TestCase):
    """插件端：手动提交成功 → 下一任务 updateUI 时聚焦。"""

    def setUp(self) -> None:
        self.source = WEBVIEW_UI_JS.read_text(encoding="utf-8")

    def test_submit_feedback_sets_pending_focus(self) -> None:
        match = re.search(
            r"async function submitFeedback\(\) \{.*?\n  \}", self.source, re.DOTALL
        )
        self.assertIsNotNone(match, "未找到 submitFeedback")
        assert match is not None
        self.assertIn(
            "pendingInputFocusAtMs = Date.now()",
            match.group(0),
            "手动提交成功后必须登记聚焦请求",
        )

    def test_update_ui_consumes_pending_focus_on_task_change(self) -> None:
        self.assertIn("PENDING_FOCUS_FRESH_MS", self.source)
        self.assertIn("pendingInputFocusAtMs", self.source)
        self.assertIn("focusTarget.focus()", self.source)


class TestVscodeNotifyDeepLink(unittest.TestCase):
    """插件端：隐藏期间的新任务通知 → 回到面板时直达该任务。"""

    def setUp(self) -> None:
        self.ts = WEBVIEW_TS.read_text(encoding="utf-8")
        self.js = WEBVIEW_UI_JS.read_text(encoding="utf-8")

    def test_dispatch_records_pending_task(self) -> None:
        match = re.search(
            r"async dispatchNewTaskNotification\(.*?\n  \}", self.ts, re.DOTALL
        )
        self.assertIsNotNone(match, "未找到 dispatchNewTaskNotification")
        assert match is not None
        self.assertIn(
            "_pendingNotifiedTaskId = ids[0]",
            match.group(0),
            "派发新任务通知时必须记录首个任务用于直达",
        )

    def test_visibility_handler_sends_switch_message_with_window(self) -> None:
        match = re.search(
            r"onDidChangeVisibility\(\(\) => \{.*?\n    \}\);", self.ts, re.DOTALL
        )
        self.assertIsNotNone(match, "未找到 onDidChangeVisibility 处理器")
        assert match is not None
        body = match.group(0)
        self.assertIn('type: "switchToTask"', body)
        self.assertIn(
            "PENDING_NOTIFY_DEEPLINK_FRESH_MS",
            body,
            "直达必须有时间窗（超时不抢用户当前操作）",
        )

    def test_webview_ui_handles_switch_to_task_message(self) -> None:
        self.assertIn("case 'switchToTask':", self.js)
        match = re.search(r"case 'switchToTask':.*?break", self.js, re.DOTALL)
        assert match is not None
        self.assertIn(
            "switchToTask(deepLinkTaskId)",
            match.group(0),
            "消息处理必须复用既有 switchToTask 切换逻辑",
        )


if __name__ == "__main__":
    unittest.main()

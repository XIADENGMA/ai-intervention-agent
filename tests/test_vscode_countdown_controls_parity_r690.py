"""VS Code webview 倒计时与任务标签行为。

延长/冻结控制行已从 UI 移除（服务端 ``/extend``、``/freeze`` 仍保留）。
本文件锁定：倒计时归零时用户仍在输入则不 auto-submit；
任务标签优先 ``header_label``，``task_id`` 作兜底。
"""

from __future__ import annotations

import unittest
from pathlib import Path

REPO_ROOT = Path(__file__).resolve().parents[1]
WEBVIEW_UI_JS = REPO_ROOT / "packages" / "vscode" / "webview-ui.js"


class TestTickTypingGuardR700(unittest.TestCase):
    """倒计时归零但用户仍在输入时，webview tick 不得触发 autoSubmit。

    ``extends_limit_reached`` 后改提交已输入内容；见
    ``test_typing_extension_keeps_the_task_alive_r883.py``。
    """

    def test_tick_zero_guard_present(self) -> None:
        js = WEBVIEW_UI_JS.read_text(encoding="utf-8")
        idx = js.find("if (remainingSeconds <= 0) {")
        self.assertGreater(idx, 0)
        snippet = js[idx : idx + 600]
        self.assertIn("isUserActivelyTyping()", snippet)
        self.assertIn("autoSubmit()", snippet)


class TestTabLabelPrefersHeaderLabelR700(unittest.TestCase):
    """任务标签优先 ``header_label``，``task_id`` 仅兜底（tooltip 保留全 ID）。"""

    def test_tab_label_logic(self) -> None:
        js = WEBVIEW_UI_JS.read_text(encoding="utf-8")
        idx = js.find("const tabLabel =")
        self.assertGreater(idx, 0)
        snippet = js[idx : idx + 400]
        self.assertIn("task.header_label", snippet)
        self.assertIn("task.task_id", snippet)
        self.assertIn("taskId.title = task.task_id", snippet)


if __name__ == "__main__":
    unittest.main()

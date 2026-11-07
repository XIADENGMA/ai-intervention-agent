"""R690 — VSCode webview 倒计时控制行与 web 端功能对齐（TODO#5）。

背景
----

R690 给插件 webview 补了与 web 端同构的 +60s 延长与冻结按钮（``#countdownControls``，
``updateCountdownControls`` 按 active 任务切换可见性与置灰，点击分别调用服务端
``/extend`` 与 ``/freeze``）。R700（与 web 端 R699 对齐）按用户决策在界面上隐藏这一行，
由“输入即延长”取代；R978（用户决定 2）把两端按钮的标记、样式、脚本和文案一并删除，
服务端接口保留。

本模块现在锁定 R700 留下的两条行为：倒计时归零时用户仍在输入就不自动提交，以及任务
标签优先显示 ``header_label``。
"""

from __future__ import annotations

import unittest
from pathlib import Path

REPO_ROOT = Path(__file__).resolve().parents[1]
WEBVIEW_UI_JS = REPO_ROOT / "packages" / "vscode" / "webview-ui.js"


class TestTickTypingGuardR700(unittest.TestCase):
    """R700：倒计时归零但用户仍在输入时，webview tick 不得触发 autoSubmit。

    例外（R883）：服务器已明确拒绝输入延长（``extends_limit_reached``）之后不再保持，
    转而提交已输入的内容；见 ``test_typing_extension_keeps_the_task_alive_r883.py``。
    """

    def test_tick_zero_guard_present(self) -> None:
        js = WEBVIEW_UI_JS.read_text(encoding="utf-8")
        idx = js.find("if (remainingSeconds <= 0) {")
        self.assertGreater(idx, 0)
        snippet = js[idx : idx + 600]
        self.assertIn("isUserActivelyTyping()", snippet)
        self.assertIn("autoSubmit()", snippet)


class TestTabLabelPrefersHeaderLabelR700(unittest.TestCase):
    """R700：任务标签优先显示 header_label，机器 ID 仅兜底（tooltip 保留全 ID）。"""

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

"""前端：输入时延长倒计时，归零时提交已输入内容。

Web（``multi_task.js``）做源码与 Node 运行时检查；VS Code webview 做源码检查
（完整运行在扩展宿主测试中）。

textarea 输入刷新活跃时间戳；tick 在窗口内触发 typing extend（见
``test_typing_extension_keeps_the_task_alive_r883.py``）；归零时先提交已输入
文本与勾选项，否则走 resubmit。

The Rust cutover removed the Python code that this file tested. The tests that read the removed page script are gone. The tests of the VS Code panel stay. The record is docs/rust-rewrite/cutover/tests-done-b.tsv.
"""

from __future__ import annotations

import re
import unittest
from pathlib import Path

REPO_ROOT = Path(__file__).resolve().parents[1]
WEBVIEW_UI_JS = REPO_ROOT / "packages" / "vscode" / "webview-ui.js"


def _vscode_source() -> str:
    return WEBVIEW_UI_JS.read_text(encoding="utf-8")


# VS Code webview 源码契约


class TestVscodeSourceContract(unittest.TestCase):
    def test_input_listener_records_typing_timestamp(self) -> None:
        source = _vscode_source()
        listener = re.search(
            r"textarea\.addEventListener\('input', \(\) => \{.*?\n        \}\)",
            source,
            re.DOTALL,
        )
        self.assertIsNotNone(listener, "未找到 textarea input 监听——测试需要更新")
        assert listener is not None
        self.assertIn(
            "lastFeedbackTypingAtMs",
            listener.group(0),
            "扩展端 input 监听必须刷新输入活跃时间戳",
        )

    def test_countdown_tick_invokes_typing_auto_extend(self) -> None:
        source = _vscode_source()
        tick = re.search(r"function tick\(\) \{.*?\n    \}", source, re.DOTALL)
        self.assertIsNotNone(tick, "未找到倒计时 tick——测试需要更新")
        assert tick is not None
        self.assertIn(
            "maybeAutoExtendCountdownForTyping",
            tick.group(0),
            "扩展端倒计时 tick 必须挂接 typing auto-extend",
        )

    def test_auto_submit_prefers_typed_content(self) -> None:
        source = _vscode_source()
        auto_submit = re.search(
            r"async function autoSubmit\(\) \{.*?\n  \}", source, re.DOTALL
        )
        self.assertIsNotNone(auto_submit, "未找到 autoSubmit——测试需要更新")
        assert auto_submit is not None
        body = auto_submit.group(0)
        self.assertIn(
            "collectTypedFeedbackForAutoSubmit",
            body,
            "扩展端归零自动提交必须优先提交用户已输入内容",
        )
        self.assertIn(
            "collectSelectedOptionsForAutoSubmit",
            body,
            "扩展端归零自动提交必须携带用户已勾选选项",
        )

    def test_auto_extend_helper_uses_server_extend_endpoint(self) -> None:
        source = _vscode_source()
        helper = re.search(
            r"function maybeAutoExtendCountdownForTyping\(.*?\n  \}",
            source,
            re.DOTALL,
        )
        self.assertIsNotNone(helper, "未找到扩展端 auto-extend helper——测试需要更新")
        assert helper is not None
        self.assertIn(
            "/extend",
            helper.group(0),
            "扩展端 typing-hold 必须复用服务端 extend endpoint",
        )


if __name__ == "__main__":
    unittest.main()

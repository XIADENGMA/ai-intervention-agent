"""``multi_task.js::fetchAndApplyTasks`` 须用 6s abort 超时，与 VS Code webview 对齐。

无超时时 ``fetch`` 可永久挂起并冻结轮询链。须声明 ``TASKS_POLL_TIMEOUT_MS``、
在函数内 ``setTimeout`` abort、``finally`` 里 ``clearTimeout``。
"""

from __future__ import annotations

import re
import unittest
from pathlib import Path

REPO_ROOT = Path(__file__).resolve().parents[1]
WEB_MULTI_TASK_JS = (
    REPO_ROOT / "src" / "ai_intervention_agent" / "static" / "js" / "multi_task.js"
)
VSCODE_WEBVIEW_UI_JS = REPO_ROOT / "packages" / "vscode" / "webview-ui.js"


def _read(path: Path) -> str:
    return path.read_text(encoding="utf-8")


def _extract_fetchAndApplyTasks_body(text: str) -> str:
    """提取 ``fetchAndApplyTasks`` 的函数体（含其内部代码块）。

    使用粗略策略：从 ``async function fetchAndApplyTasks`` 处起，按花括号
    平衡找到匹配的 ``}``。这对单一函数定义足够精确。
    """
    start_match = re.search(r"async\s+function\s+fetchAndApplyTasks\s*\(", text)
    if not start_match:
        return ""
    body_start = text.find("{", start_match.end())
    if body_start == -1:
        return ""
    depth = 1
    i = body_start + 1
    while i < len(text) and depth > 0:
        ch = text[i]
        if ch == "{":
            depth += 1
        elif ch == "}":
            depth -= 1
        i += 1
    return text[body_start : i if depth == 0 else len(text)]


class TestWebUITasksPollTimeoutInvariants(unittest.TestCase):
    """``fetchAndApplyTasks`` 须有 6s 硬超时。"""

    def setUp(self) -> None:
        self.assertTrue(
            WEB_MULTI_TASK_JS.is_file(),
            f"测试前置：{WEB_MULTI_TASK_JS} 必须存在",
        )
        self.text = _read(WEB_MULTI_TASK_JS)

    def test_constant_declared_with_six_second_default(self) -> None:
        """顶层常量声明：``TASKS_POLL_TIMEOUT_MS`` 必须存在且 = 6000。"""
        match = re.search(
            r"\bvar\s+TASKS_POLL_TIMEOUT_MS\s*=\s*(\d+)\b",
            self.text,
        )
        self.assertIsNotNone(
            match,
            "multi_task.js 必须声明 ``var TASKS_POLL_TIMEOUT_MS = <ms>``，"
            "用于硬超时护栏。",
        )
        # mypy/ty: 类型守卫
        assert match is not None
        self.assertEqual(
            int(match.group(1)),
            6000,
            "TASKS_POLL_TIMEOUT_MS 必须 = 6000ms，与 VS Code webview-ui.js 的"
            " POLL_TASKS_TIMEOUT_MS 对齐（行为一致性）。",
        )

    def test_fetchAndApplyTasks_schedules_setTimeout_with_abort(self) -> None:
        """``fetchAndApplyTasks`` 函数体内必须实际调度 setTimeout 来 abort。

        仅声明常量不够，必须真的有 ``setTimeout(... abort ...)`` 调用。
        """
        body = _extract_fetchAndApplyTasks_body(self.text)
        self.assertNotEqual(
            body,
            "",
            "未能定位 fetchAndApplyTasks 函数体——是否被重命名？",
        )

        # 1) 函数体必须出现 setTimeout
        self.assertRegex(
            body,
            r"\bsetTimeout\s*\(",
            "fetchAndApplyTasks 函数体内必须调度 setTimeout 用于硬超时 abort。",
        )

        # 2) setTimeout 的回调里必须调用 abort()
        # 多行 dotall 匹配：从 setTimeout( 到对应 ms 之间的 callback 必须含 abort
        st_match = re.search(
            r"setTimeout\s*\(\s*\(\s*\)\s*=>\s*\{(?P<cb>.*?)\}\s*,\s*"
            r"TASKS_POLL_TIMEOUT_MS\s*\)",
            body,
            re.DOTALL,
        )
        self.assertIsNotNone(
            st_match,
            "fetchAndApplyTasks 必须用 ``setTimeout(() => {{ ... }}, "
            "TASKS_POLL_TIMEOUT_MS)`` 形式调度超时（不允许硬编码 ms 数字）。",
        )
        assert st_match is not None
        callback = st_match.group("cb")
        self.assertIn(
            "abort",
            callback,
            "setTimeout 的回调必须调用 ``abort()`` 来取消 in-flight fetch。",
        )

    def test_finally_clears_timeout(self) -> None:
        """``finally`` 块必须 clearTimeout 释放 timer，避免泄漏。"""
        body = _extract_fetchAndApplyTasks_body(self.text)
        # 用 finally 区段定位
        finally_match = re.search(r"\bfinally\s*\{(?P<f>.*?)\}\s*\}", body, re.DOTALL)
        self.assertIsNotNone(
            finally_match,
            "fetchAndApplyTasks 必须有 finally 块来清理资源",
        )
        assert finally_match is not None
        finally_body = finally_match.group("f")
        self.assertIn(
            "clearTimeout",
            finally_body,
            "finally 块必须调用 clearTimeout(tasksTimeoutId) 清理硬超时定时器；"
            "否则 fetch 成功完成后 timer 仍会触发 abort（虽然此时 controller "
            "已被释放，但仍是不必要的副作用 + 测试性能开销）。",
        )

    def test_aligned_with_vscode_webview(self) -> None:
        """Web UI 与 VS Code webview 的硬超时数值必须对齐，否则跨端行为漂移。"""
        if not VSCODE_WEBVIEW_UI_JS.is_file():
            self.skipTest("packages/vscode/webview-ui.js 不存在")

        vscode_text = _read(VSCODE_WEBVIEW_UI_JS)
        vscode_match = re.search(
            r"\bPOLL_TASKS_TIMEOUT_MS\s*=\s*(\d+)\b",
            vscode_text,
        )
        self.assertIsNotNone(
            vscode_match,
            "VS Code webview-ui.js 必须声明 POLL_TASKS_TIMEOUT_MS（双端对齐前提）",
        )
        assert vscode_match is not None
        vscode_ms = int(vscode_match.group(1))

        web_match = re.search(
            r"\bTASKS_POLL_TIMEOUT_MS\s*=\s*(\d+)\b",
            self.text,
        )
        self.assertIsNotNone(web_match)
        assert web_match is not None
        web_ms = int(web_match.group(1))

        self.assertEqual(
            web_ms,
            vscode_ms,
            "TASKS_POLL_TIMEOUT_MS（Web UI）必须 = POLL_TASKS_TIMEOUT_MS"
            "（VS Code webview）；任一端调整都需双向同步，否则同样的网络环境"
            "下两端表现不一致（Web UI 永久 hang，VS Code 6s 超时）。",
        )

    def test_abort_callback_uses_request_owned_controller(self) -> None:
        """``setTimeout`` 回调必须 abort 本轮请求自己的 controller。

        不能在 callback 里重新读全局 ``tasksPollAbortController``，否则旧请求的
        timer 可能 abort 后启动的新请求。
        """
        body = _extract_fetchAndApplyTasks_body(self.text)
        st_match = re.search(
            r"setTimeout\s*\(\s*\(\s*\)\s*=>\s*\{(?P<cb>.*?)\}\s*,\s*"
            r"TASKS_POLL_TIMEOUT_MS\s*\)",
            body,
            re.DOTALL,
        )
        assert st_match is not None
        cb = st_match.group("cb")
        self.assertIn(
            "currentTasksPollController",
            cb,
            "setTimeout 回调里必须引用本轮请求的 currentTasksPollController，"
            "不能重新读取全局 tasksPollAbortController",
        )
        self.assertNotIn(
            "tasksPollAbortController",
            cb,
            "setTimeout 回调不能读取全局 tasksPollAbortController；旧 timer "
            "触发时全局变量可能已经指向更新的请求。",
        )
        # 必须有显式 if 判 null（防御性写法）或 try/catch（兜底）
        has_guard = ("if (currentTasksPollController" in cb) or ("try" in cb)
        self.assertTrue(
            has_guard,
            "setTimeout 回调必须在 abort 前用 ``if (currentTasksPollController)``"
            " 守卫或包在 try/catch 里——否则 finally 清空 controller 后 timer "
            "触发会抛 TypeError。",
        )


if __name__ == "__main__":
    unittest.main()

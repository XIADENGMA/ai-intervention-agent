"""跨进程热路径（SSE emit、任务状态、VS Code SSE）优化不变量。

1. ``_SSEBus.emit``：预序列化 ``_serialized``；``_lock`` 只快照订阅者，
   ``put_nowait`` 在锁外。
2. ``_on_task_status_change``：payload 带 ``stats``；``get_task_count`` 失败时省略该字段。
3. ``extension.ts::_connectSSE``：``task_changed`` 且带 ``ev.stats`` 时立即更新状态栏，
   再 debounce 拉 ``/api/tasks``。

断言源码与行为：generator 优先 ``_serialized``；锁不覆盖 ``put_nowait``；
异常时不写脏 ``stats``；extension 读取 ``ev.stats``。

After the cutover the Python product and the page scripts are gone. This file keeps the tests that read files that stay: the page template, the stylesheets, the locales, the guides and the VS Code panel.
"""

from __future__ import annotations

import re
import unittest
from pathlib import Path

REPO_ROOT = Path(__file__).resolve().parent.parent


class TestExtensionTsConsumesStats(unittest.TestCase):
    """``packages/vscode/extension.ts`` 必须读 ``ev.stats`` 做 optimistic 更新。"""

    EXT_PATH = REPO_ROOT / "packages" / "vscode" / "extension.ts"

    def setUp(self) -> None:
        self.src = self.EXT_PATH.read_text(encoding="utf-8")

    # _connectSSE 体量大，15000 字节窗口须覆盖 flushPendingEvent 内 optStats 分支。
    _CONNECT_SSE_BODY_WINDOW = 15000

    def test_sse_handler_reads_stats_field(self) -> None:
        # 不变量：SSE handler 函数体必须 reference ev.stats
        idx = self.src.find("_connectSSE")
        self.assertGreaterEqual(idx, 0)
        body = self.src[idx : idx + self._CONNECT_SSE_BODY_WINDOW]
        self.assertIn(
            "ev.stats",
            body,
            "extension.ts SSE handler 必须读 ev.stats",
        )

    def test_sse_handler_calls_apply_status_bar_presentation_optimistically(
        self,
    ) -> None:
        idx = self.src.find("_connectSSE")
        self.assertGreaterEqual(idx, 0)
        body = self.src[idx : idx + self._CONNECT_SSE_BODY_WINDOW]
        # optStats 与 lastConnected 嵌套；用 DOTALL 非贪婪 regex 匹配到 applyStatusBarPresentation。
        match = re.search(
            r"if\s*\(\s*optStats\s*\)\s*\{[\s\S]*?applyStatusBarPresentation",
            body,
        )
        self.assertIsNotNone(
            match,
            "extension.ts 必须在 ev.stats 存在时（if (optStats)）立即调用 "
            "applyStatusBarPresentation 做 optimistic 更新；否则 stats 字段白做了",
        )

    def test_sse_handler_still_schedules_status_poll(self) -> None:
        # optimistic 更新不能取代 fetch；scheduleStatusPoll(0) 仍须保留
        idx = self.src.find("_connectSSE")
        self.assertGreaterEqual(idx, 0)
        body = self.src[idx : idx + self._CONNECT_SSE_BODY_WINDOW]
        self.assertIn(
            "scheduleStatusPoll(0)",
            body,
            "scheduleStatusPoll(0) 不能删掉；fetch 仍是新任务检测的源头",
        )


if __name__ == "__main__":
    unittest.main()

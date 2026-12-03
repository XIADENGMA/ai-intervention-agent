"""SSE 心跳用 named event，``_heartbeat_total`` 可统计。

``_SSEBus`` 提供 ``_heartbeat_total``、``bump_heartbeat()`` 与 ``stats_snapshot()['heartbeat_total']``。
并发 bump 不丢计数。``/api/events`` 在 ``q.get`` 超时 yield ``event: heartbeat``，不是 ``: heartbeat``
注释行。``multi_task.js`` 与 ``extension.ts`` 均注册 listener。

The Rust cutover removed the Python code that this file tested. The tests of the Python event bus counters are gone. Only the check of the VS Code host stays. The record is docs/rust-rewrite/cutover/tests-done-b.tsv.
"""

from __future__ import annotations

import sys
import unittest
from pathlib import Path

REPO_ROOT = Path(__file__).resolve().parent.parent
if str(REPO_ROOT) not in sys.path:
    sys.path.insert(0, str(REPO_ROOT))


class TestFrontendHeartbeatListener(unittest.TestCase):
    """``static/js/multi_task.js`` 和 ``packages/vscode/extension.ts`` 都要注册 listener。"""

    def test_extension_ts_handles_heartbeat(self) -> None:
        path = REPO_ROOT / "packages" / "vscode" / "extension.ts"
        src = path.read_text(encoding="utf-8")
        self.assertRegex(
            src,
            r"evType === ['\"]heartbeat['\"]",
            "extension.ts 必须处理 evType === heartbeat 分支",
        )
        self.assertIn(
            "sse.heartbeat",
            src,
            "extension.ts heartbeat 分支应当 logger.event('sse.heartbeat', ...)",
        )


if __name__ == "__main__":
    unittest.main()

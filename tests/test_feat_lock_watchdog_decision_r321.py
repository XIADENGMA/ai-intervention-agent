"""任务队列写锁看门狗的两个常量：``_LOCK_WATCHDOG_TIMEOUT_S = 30.0`` 和
``_LOCK_WATCHDOG_SCAN_INTERVAL_S = 5.0``。

``_watched_write_lock`` 从申请写锁计到离开 ``with`` 块。超时后，看门狗线程按扫描
间隔（5 秒）把所有线程栈写入 ``logger.error``。本测试锁住字面量、类型，以及看门狗
代码确实读取它们。

写锁路径只做内存操作，正常耗时是毫秒级。超时过短会把进程换出、日志阻塞等误判为
死锁；过长则真死锁很晚才进日志。
"""

from __future__ import annotations

import re
import sys
from pathlib import Path

REPO_ROOT = Path(__file__).resolve().parent.parent
SRC = REPO_ROOT / "src"
if str(SRC) not in sys.path:
    sys.path.insert(0, str(SRC))

_TASK_QUEUE_PY = SRC / "ai_intervention_agent" / "task_queue.py"

EXPECTED_TIMEOUT_S = 30.0
EXPECTED_SCAN_INTERVAL_S = 5.0


class TestLockWatchdogConstants:
    """两个常量的字面量、类型和消费者。"""

    def test_task_queue_py_exists(self):
        assert _TASK_QUEUE_PY.is_file()

    def test_constant_defined_with_exact_value_and_type(self):
        text = _TASK_QUEUE_PY.read_text(encoding="utf-8")
        pattern = r"^_LOCK_WATCHDOG_TIMEOUT_S\s*:\s*float\s*=\s*30\.0\b"
        assert re.search(pattern, text, re.MULTILINE), (
            "task_queue.py 必须在模块级定义 `_LOCK_WATCHDOG_TIMEOUT_S: float = 30.0`"
        )

    def test_scan_interval_defined_with_exact_value(self):
        text = _TASK_QUEUE_PY.read_text(encoding="utf-8")
        pattern = r"^_LOCK_WATCHDOG_SCAN_INTERVAL_S\s*:\s*float\s*=\s*5\.0\b"
        assert re.search(pattern, text, re.MULTILINE), (
            "task_queue.py 必须在模块级定义 `_LOCK_WATCHDOG_SCAN_INTERVAL_S: float = 5.0`"
        )

    def test_runtime_value_matches_expected(self):
        from ai_intervention_agent.task_queue import (
            _LOCK_WATCHDOG_SCAN_INTERVAL_S,
            _LOCK_WATCHDOG_TIMEOUT_S,
        )

        assert _LOCK_WATCHDOG_TIMEOUT_S == EXPECTED_TIMEOUT_S
        assert _LOCK_WATCHDOG_SCAN_INTERVAL_S == EXPECTED_SCAN_INTERVAL_S
        assert isinstance(_LOCK_WATCHDOG_TIMEOUT_S, float)
        assert isinstance(_LOCK_WATCHDOG_SCAN_INTERVAL_S, float)

    def test_constant_actually_consumed_by_watchdog_code(self):
        """看门狗代码确实读这两个常量，防止改名或变成死代码。"""
        text = _TASK_QUEUE_PY.read_text(encoding="utf-8")
        assert re.search(r"> _LOCK_WATCHDOG_TIMEOUT_S", text), (
            "_LOCK_WATCHDOG_TIMEOUT_S 必须出现在比较表达式里，"
            "例如 `now - rec['start'] > _LOCK_WATCHDOG_TIMEOUT_S`"
        )
        assert re.search(
            r"_lock_watchdog_wake_event\.wait\(_LOCK_WATCHDOG_SCAN_INTERVAL_S\)",
            text,
        ), "_LOCK_WATCHDOG_SCAN_INTERVAL_S 必须传给看门狗循环里的 event.wait(...)"

"""``NotificationManager._process_event`` 与 ``shutdown`` 的竞态须静默处理。

``shutdown`` 后 ``executor.submit`` 可能抛 ``RuntimeError``；若 ``_shutdown_called``
为真则 DEBUG 返回，不得打 ERROR。用例含真实线程 race、假 shutdown 标志与部分 submit。
"""

from __future__ import annotations

import logging
import threading
import time
import unittest
from concurrent.futures import ThreadPoolExecutor
from typing import Any
from unittest.mock import MagicMock

from ai_intervention_agent.notification_manager import (
    NotificationEvent,
    NotificationManager,
    NotificationPriority,
    NotificationTrigger,
    NotificationType,
)


def _make_manager() -> NotificationManager:
    """构造一个最小可用的 ``NotificationManager``，绕开单例 + 配置文件。"""
    mgr = NotificationManager.__new__(NotificationManager)

    from ai_intervention_agent.notification_manager import NotificationConfig

    mgr.config = NotificationConfig()
    mgr._providers = {}
    mgr._providers_lock = threading.Lock()
    mgr._config_lock = threading.RLock()
    mgr._queue_lock = threading.Lock()
    mgr._executor = ThreadPoolExecutor(max_workers=4, thread_name_prefix="R114Worker")
    mgr._delayed_timers = {}
    mgr._delayed_timers_lock = threading.Lock()
    mgr._shutdown_called = False
    mgr._stats_lock = threading.Lock()
    mgr._stats = {
        "events_total": 0,
        "events_succeeded": 0,
        "events_failed": 0,
        "attempts_total": 0,
        "retries_scheduled": 0,
        "last_event_id": None,
        "last_event_at": None,
        "providers": {},
    }
    mgr._finalized_event_ids = {}
    mgr._finalized_max_size = 500
    mgr._callbacks_lock = threading.Lock()
    mgr._callbacks = {}
    mgr._initialized = True
    return mgr


def _make_event(**kw: Any) -> NotificationEvent:
    defaults: dict[str, Any] = {
        "id": "r114_test",
        "title": "R114 Race Test",
        "message": "Triggering TOCTOU window",
        "trigger": NotificationTrigger.IMMEDIATE,
        "types": [NotificationType.WEB],
        "metadata": {},
        "max_retries": 0,
        "priority": NotificationPriority.NORMAL,
    }
    defaults.update(kw)
    return NotificationEvent(**defaults)


class _GatedExecutor:
    """包装 ``ThreadPoolExecutor``，在第 N 次 ``submit`` 调用时调 ``hook``。

    用 ``hook`` 模拟"在 ``_process_event`` 即将 submit 时另一线程 shutdown"
    的真实时序，避免依赖 ``time.sleep`` 等概率性同步手段。
    """

    def __init__(self, real: ThreadPoolExecutor, *, hook_at_call: int, hook):
        self._real = real
        self._hook_at_call = hook_at_call
        self._hook = hook
        self._call_count = 0
        self._lock = threading.Lock()

    def submit(self, fn, *args, **kwargs):
        with self._lock:
            self._call_count += 1
            should_hook = self._call_count == self._hook_at_call
        if should_hook:
            self._hook()
        return self._real.submit(fn, *args, **kwargs)

    def shutdown(self, *args, **kwargs):
        return self._real.shutdown(*args, **kwargs)


class TestR114ShutdownRaceCondition(unittest.TestCase):
    """``_process_event`` 在 shutdown 窗口内的 submit 失败。"""

    def setUp(self) -> None:
        self.mgr = _make_manager()
        self.provider = MagicMock()
        self.provider.send.return_value = True
        self.mgr.register_provider(NotificationType.WEB, self.provider)

    def tearDown(self) -> None:
        try:
            self.mgr.shutdown(wait=True)
        except Exception:
            pass

    def test_real_shutdown_race_window_triggers_runtime_error(self) -> None:
        """在首次 submit 前触发 shutdown，``RuntimeError`` 须被吞掉。"""
        real_executor = self.mgr._executor

        def shutdown_in_other_thread() -> None:
            self.mgr._shutdown_called = True
            real_executor.shutdown(wait=False, cancel_futures=True)

        self.mgr._executor = _GatedExecutor(  # ty: ignore[invalid-assignment]
            real_executor,
            hook_at_call=1,
            hook=shutdown_in_other_thread,
        )

        event = _make_event(
            id="r114_real_race",
            types=[NotificationType.WEB, NotificationType.SOUND],
        )

        with self.assertLogs(
            "ai_intervention_agent.notification_manager", level="DEBUG"
        ) as cm:
            self.mgr._process_event(event)

        debug_lines = [m for m in cm.output if "submit 与 shutdown 竞态" in m]
        self.assertTrue(
            debug_lines,
            f"DEBUG 日志缺失，全部输出: {cm.output}",
        )

        error_lines = [
            m for m in cm.output if m.startswith("ERROR") and "处理通知事件失败" in m
        ]
        self.assertFalse(
            error_lines,
            f"修复后不应出现 ERROR 级'处理通知事件失败'日志: {error_lines}",
        )

    def test_submit_runtime_error_with_shutdown_flag_silenced(self) -> None:
        """mock 标志：check 时 False、确认时 True，走静默路径。"""

        class _LazyShutdownFlag:
            """``__bool__`` 第一次返回 False、之后返回 True，模拟并发翻转。"""

            def __init__(self) -> None:
                self._read_count = 0

            def __bool__(self) -> bool:
                self._read_count += 1
                return self._read_count > 1

        self.mgr._shutdown_called = _LazyShutdownFlag()  # ty: ignore[invalid-assignment]

        broken_executor = MagicMock()
        broken_executor.submit.side_effect = RuntimeError(
            "cannot schedule new futures after shutdown"
        )
        self.mgr._executor = broken_executor

        event = _make_event(id="r114_synthetic_race")

        with self.assertLogs(
            "ai_intervention_agent.notification_manager", level="DEBUG"
        ) as cm:
            self.mgr._process_event(event)

        self.assertTrue(
            any("submit 与 shutdown 竞态" in m for m in cm.output),
            f"应该看到 submit 与 shutdown 竞态的 DEBUG 日志: {cm.output}",
        )

        error_lines = [
            m for m in cm.output if m.startswith("ERROR") and "处理通知事件失败" in m
        ]
        self.assertFalse(
            error_lines,
            f"静默路径不应留下 ERROR 日志: {error_lines}",
        )

    def test_submit_runtime_error_without_shutdown_flag_propagates(self) -> None:
        """``_shutdown_called`` 为 False 时 ``RuntimeError`` 须继续上抛。"""
        broken_executor = MagicMock()
        broken_executor.submit.side_effect = RuntimeError(
            "totally unrelated runtime error"
        )
        self.mgr._executor = broken_executor

        event = _make_event(id="r114_unrelated_runtime_error")

        with self.assertLogs(
            "ai_intervention_agent.notification_manager", level="ERROR"
        ) as cm:
            self.mgr._process_event(event)

        self.assertTrue(
            any("处理通知事件失败" in m for m in cm.output),
            f"_shutdown_called=False 时 RuntimeError 必须走外层 except: {cm.output}",
        )

    def test_submit_partial_success_then_race_no_future_leak(self) -> None:
        """部分 submit 成功后 race：return 前不得阻塞 ``as_completed``。"""
        real_executor = self.mgr._executor

        submit_call_count = {"n": 0}

        def shutdown_after_first_submit() -> None:
            submit_call_count["n"] += 1
            if submit_call_count["n"] == 1:
                self.mgr._shutdown_called = True
                real_executor.shutdown(wait=False, cancel_futures=True)

        self.mgr._executor = _GatedExecutor(  # ty: ignore[invalid-assignment]
            real_executor,
            hook_at_call=2,
            hook=shutdown_after_first_submit,
        )

        event = _make_event(
            id="r114_partial_submit",
            types=[
                NotificationType.WEB,
                NotificationType.SOUND,
                NotificationType.SYSTEM,
            ],
        )

        start = time.monotonic()
        with self.assertLogs(
            "ai_intervention_agent.notification_manager", level="DEBUG"
        ) as cm:
            self.mgr._process_event(event)
        elapsed = time.monotonic() - start

        self.assertLess(
            elapsed,
            5.0,
            f"静默路径不应进 as_completed，但耗时 {elapsed:.2f}s 像是死等",
        )
        self.assertTrue(
            any("submit 与 shutdown 竞态" in m for m in cm.output),
            f"应该看到 submit 与 shutdown 竞态的 DEBUG 日志: {cm.output}",
        )

    def test_normal_path_no_r114_log_when_no_race(self) -> None:
        """无 race 时不应走 shutdown 静默路径。"""
        event = _make_event(id="r114_normal_path")

        with self.assertLogs(
            "ai_intervention_agent.notification_manager", level="DEBUG"
        ) as cm:
            self.mgr._process_event(event)

        self.assertFalse(
            any("submit 与 shutdown 竞态" in m for m in cm.output),
            f"无 race 时不应触发竞态 DEBUG 日志: {cm.output}",
        )
        self.provider.send.assert_called_once()


class TestR114DocumentationContract(unittest.TestCase):
    """守护 shutdown 与 submit 竞态的 RuntimeError 静默路径仍在源码中。"""

    def test_runtime_error_shutdown_race_handled_in_source(self) -> None:
        from pathlib import Path

        import ai_intervention_agent.notification_manager as nm

        src = Path(nm.__file__).read_text(encoding="utf-8")
        self.assertIn(
            "submit 与 shutdown 竞态",
            src,
            "notification_manager 必须保留 shutdown 竞态 DEBUG 日志文案",
        )
        self.assertIn(
            "except RuntimeError",
            src,
            "必须保留 except RuntimeError 分支",
        )


if __name__ == "__main__":
    logging.basicConfig(level=logging.DEBUG)
    unittest.main()

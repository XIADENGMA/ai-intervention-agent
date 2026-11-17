"""``send_notification`` snapshots one ``time.time()`` for event id and stats."""

from __future__ import annotations

import inspect
import re
import threading
import unittest
from concurrent.futures import ThreadPoolExecutor
from unittest.mock import patch

from ai_intervention_agent.notification_manager import (
    NotificationConfig,
    NotificationManager,
)
from ai_intervention_agent.notification_models import (
    NotificationTrigger,
    NotificationType,
)


def _make_manager() -> NotificationManager:
    mgr = NotificationManager.__new__(NotificationManager)
    mgr._initialized = True
    mgr.config = NotificationConfig()
    mgr._providers = {}
    mgr._providers_lock = threading.Lock()
    mgr._event_queue = []
    mgr._queue_lock = threading.Lock()
    mgr._config_lock = threading.Lock()
    mgr._config_file_mtime = 0.0
    mgr._worker_thread = None
    mgr._stop_event = threading.Event()
    mgr._executor = ThreadPoolExecutor(max_workers=2, thread_name_prefix="TestWorker")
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
    mgr._provider_latency_histograms = {}
    mgr._finalized_event_ids = {}
    mgr._finalized_max_size = 500
    mgr._callbacks_lock = threading.Lock()
    mgr._callbacks = {}
    mgr._inflight_persisted_ids = set()
    mgr._inflight_seen_at_startup = []
    return mgr


class TestNotificationEnqueueTimestampSnapshot(unittest.TestCase):
    def test_send_notification_uses_single_creation_time_snapshot(self) -> None:
        source = inspect.getsource(NotificationManager.send_notification)

        self.assertIn("created_at_ts = time.time()", source)
        self.assertIn("int(created_at_ts * 1000)", source)
        self.assertIn('self._stats["last_event_at"] = created_at_ts', source)
        self.assertNotIn('self._stats["last_event_at"] = time.time()', source)

    def test_event_id_timestamp_and_last_event_at_share_snapshot(self) -> None:
        mgr = _make_manager()
        created_at_ts = 1_700_000_000.123

        # ``patch`` 的是全局 ``time`` 模块；并行测试或 DEBUG 日志可能多调几次。
        # 不用 call_count，用递增假时钟：若 event_id 与 stats 各读一次真实时钟，断言会失败。
        call_sequence: list[float] = []

        def _fake_time() -> float:
            value = created_at_ts + len(call_sequence) * 1000.0
            call_sequence.append(value)
            return value

        try:
            with (
                patch(
                    "ai_intervention_agent.notification_manager.time.time",
                    side_effect=_fake_time,
                ),
                patch.object(mgr, "_track_event_inflight") as fake_track,
                patch.object(mgr, "_process_event") as fake_process,
            ):
                event_id = mgr.send_notification(
                    "title",
                    "message",
                    trigger=NotificationTrigger.IMMEDIATE,
                    types=[NotificationType.WEB],
                )

            self.assertGreaterEqual(len(call_sequence), 1)
            self.assertEqual(fake_track.call_count, 1)
            self.assertEqual(fake_process.call_count, 1)
            self.assertEqual(mgr._stats["last_event_at"], created_at_ts)
            self.assertEqual(mgr._stats["last_event_id"], event_id)

            match = re.match(r"notification_(\d+)_", event_id)
            self.assertIsNotNone(match)
            assert match is not None
            self.assertEqual(int(match.group(1)), int(created_at_ts * 1000))
        finally:
            mgr._executor.shutdown(wait=False, cancel_futures=True)


if __name__ == "__main__":
    unittest.main()

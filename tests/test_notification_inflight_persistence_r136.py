"""通知 in-flight 事件持久化到 ``notification_inflight.json``。

入队写入 config 目录；最终化时摘除；启动 load 并经 TTL 过滤后暴露在 ``get_status()``，不自动重发。
覆盖路径常量、load 容错、TTL、atomic 写盘、track/untrack 与 status 字段。
"""

from __future__ import annotations

import inspect
import json
import sys
import time
import unittest
from pathlib import Path
from unittest.mock import patch

REPO_ROOT = Path(__file__).resolve().parent.parent
SRC = REPO_ROOT / "src"
if str(SRC) not in sys.path:
    sys.path.insert(0, str(SRC))

from ai_intervention_agent.notification_manager import (
    _INFLIGHT_FILE_NAME,
    _INFLIGHT_SCHEMA_VERSION,
    _INFLIGHT_TTL_SECONDS,
    NotificationManager,
)
from ai_intervention_agent.notification_models import (
    NotificationEvent,
    NotificationPriority,
    NotificationTrigger,
    NotificationType,
)


def _make_event(event_id: str = "test-evt") -> NotificationEvent:
    """构造测试用 NotificationEvent。"""
    return NotificationEvent(
        id=event_id,
        title="hello",
        message="world",
        trigger=NotificationTrigger.IMMEDIATE,
        types=[NotificationType.WEB],
        max_retries=3,
        priority=NotificationPriority.NORMAL,
    )


# ----------------------------------------------------------------------------
# 1. 常量与文件路径
# ----------------------------------------------------------------------------


class TestConstants(unittest.TestCase):
    def test_filename_constant(self) -> None:
        self.assertEqual(_INFLIGHT_FILE_NAME, "notification_inflight.json")

    def test_schema_version_constant(self) -> None:
        self.assertEqual(_INFLIGHT_SCHEMA_VERSION, 1)

    def test_ttl_constant(self) -> None:
        # 5 分钟 TTL（300 秒），关电脑回家场景的边界
        self.assertEqual(_INFLIGHT_TTL_SECONDS, 300)


class _ManagerWithTmpInflight(unittest.TestCase):
    """给每个用例造一个独立 tmp dir 的 NotificationManager 测试基类。

    - 用 ``patch`` 把 ``_get_inflight_file_dir`` 重定向到 tmp dir，
      保证测试间不互相污染、不影响真实 config dir。
    - NotificationManager 是单例，但 ``_inflight_persisted_ids`` /
      ``_inflight_seen_at_startup`` 字段可以直接 reset。
    """

    def setUp(self) -> None:
        import tempfile

        self._tmp_dir = Path(tempfile.mkdtemp(prefix="r136_"))
        self._patcher = patch(
            "ai_intervention_agent.notification_manager._get_inflight_file_dir",
            return_value=self._tmp_dir,
        )
        self._patcher.start()
        self._manager = NotificationManager()
        # reset state（单例可能携带其他测试副作用）
        self._manager._inflight_persisted_ids = set()
        self._manager._inflight_seen_at_startup = []
        # _event_queue 也清空避免污染
        with self._manager._queue_lock:
            self._manager._event_queue = []

    def tearDown(self) -> None:
        self._patcher.stop()
        # 清理 tmp dir
        import shutil

        shutil.rmtree(self._tmp_dir, ignore_errors=True)

    @property
    def _file_path(self) -> Path:
        return self._tmp_dir / _INFLIGHT_FILE_NAME


# ----------------------------------------------------------------------------
# 2. _load_persisted_inflight_events 容错
# ----------------------------------------------------------------------------


class TestLoadGracefulFailures(_ManagerWithTmpInflight):
    def test_missing_file_returns_empty(self) -> None:
        self.assertFalse(self._file_path.exists())
        result = self._manager._load_persisted_inflight_events()
        self.assertEqual(result, [])

    def test_corrupt_json_returns_empty(self) -> None:
        self._file_path.write_text("{ not valid json")
        result = self._manager._load_persisted_inflight_events()
        self.assertEqual(result, [])

    def test_non_dict_root_returns_empty(self) -> None:
        # 顶层不是 dict（list / str / int）都返回 []
        self._file_path.write_text(json.dumps([]))
        self.assertEqual(self._manager._load_persisted_inflight_events(), [])
        self._file_path.write_text(json.dumps("just a string"))
        self.assertEqual(self._manager._load_persisted_inflight_events(), [])

    def test_schema_version_mismatch_returns_empty(self) -> None:
        self._file_path.write_text(
            json.dumps(
                {
                    "schema_version": 99,
                    "events": [{"id": "x", "saved_at_ts": time.time()}],
                }
            )
        )
        result = self._manager._load_persisted_inflight_events()
        self.assertEqual(result, [])

    def test_events_not_a_list_returns_empty(self) -> None:
        self._file_path.write_text(
            json.dumps(
                {
                    "schema_version": _INFLIGHT_SCHEMA_VERSION,
                    "events": "this should be a list",
                }
            )
        )
        result = self._manager._load_persisted_inflight_events()
        self.assertEqual(result, [])

    def test_non_dict_entry_skipped(self) -> None:
        # 单元素不是 dict 时 skip 该元素，其他 dict 元素保留
        valid_entry = {
            "id": "ok",
            "title": "t",
            "saved_at_ts": time.time(),
        }
        self._file_path.write_text(
            json.dumps(
                {
                    "schema_version": _INFLIGHT_SCHEMA_VERSION,
                    "events": ["string-not-dict", 42, valid_entry],
                }
            )
        )
        result = self._manager._load_persisted_inflight_events()
        self.assertEqual(len(result), 1)
        self.assertEqual(result[0]["id"], "ok")


# ----------------------------------------------------------------------------
# 3. TTL 过滤
# ----------------------------------------------------------------------------


class TestTtlFilter(_ManagerWithTmpInflight):
    def test_fresh_event_kept(self) -> None:
        fresh = {"id": "fresh", "saved_at_ts": time.time() - 10}
        self._file_path.write_text(
            json.dumps(
                {
                    "schema_version": _INFLIGHT_SCHEMA_VERSION,
                    "events": [fresh],
                }
            )
        )
        result = self._manager._load_persisted_inflight_events()
        self.assertEqual(len(result), 1)
        self.assertEqual(result[0]["id"], "fresh")

    def test_expired_event_dropped(self) -> None:
        expired = {
            "id": "expired",
            "saved_at_ts": time.time() - _INFLIGHT_TTL_SECONDS - 60,
        }
        self._file_path.write_text(
            json.dumps(
                {
                    "schema_version": _INFLIGHT_SCHEMA_VERSION,
                    "events": [expired],
                }
            )
        )
        result = self._manager._load_persisted_inflight_events()
        self.assertEqual(result, [])

    def test_invalid_saved_at_ts_dropped(self) -> None:
        # ``saved_at_ts`` 不是 int/float 时被丢弃，不抛异常
        bad = {"id": "bad", "saved_at_ts": "not a number"}
        self._file_path.write_text(
            json.dumps(
                {
                    "schema_version": _INFLIGHT_SCHEMA_VERSION,
                    "events": [bad],
                }
            )
        )
        result = self._manager._load_persisted_inflight_events()
        self.assertEqual(result, [])


# ----------------------------------------------------------------------------
# 4. _persist_inflight_unlocked 写盘
# ----------------------------------------------------------------------------


class TestPersistWritePath(_ManagerWithTmpInflight):
    def test_empty_set_removes_existing_file(self) -> None:
        # 先写一个文件
        self._file_path.write_text("{}")
        self.assertTrue(self._file_path.exists())
        # 集合空时 persist 应当删文件
        with self._manager._queue_lock:
            self._manager._inflight_persisted_ids = set()
            self._manager._persist_inflight_unlocked()
        self.assertFalse(self._file_path.exists())

    def test_empty_set_no_file_no_op(self) -> None:
        # 集合空且文件原本就不存在 → 静默 no-op
        self.assertFalse(self._file_path.exists())
        with self._manager._queue_lock:
            self._manager._inflight_persisted_ids = set()
            self._manager._persist_inflight_unlocked()
        self.assertFalse(self._file_path.exists())

    def test_existing_empty_set_does_not_allocate_getattr_fallback(self) -> None:
        # 已初始化的 manager 已有 ``_inflight_persisted_ids``，persist 勿分配多余默认 set。
        with self._manager._queue_lock:
            self._manager._inflight_persisted_ids = set()
            with patch(
                "ai_intervention_agent.notification_manager.set",
                side_effect=AssertionError("unused getattr fallback allocated"),
                create=True,
            ):
                self._manager._persist_inflight_unlocked()

    def test_missing_ids_attr_still_persists_as_empty(self) -> None:
        # Compatibility for tests/helpers that bypass ``__init__``: missing attr
        # still behaves like an empty set and removes a stale file.
        self._file_path.write_text("{}")
        del self._manager._inflight_persisted_ids
        with self._manager._queue_lock:
            self._manager._persist_inflight_unlocked()
        self.assertFalse(self._file_path.exists())

    def test_non_empty_writes_envelope_with_schema(self) -> None:
        evt = _make_event("evt-write")
        with self._manager._queue_lock:
            self._manager._event_queue.append(evt)
            self._manager._inflight_persisted_ids = {evt.id}
            self._manager._persist_inflight_unlocked()
        self.assertTrue(self._file_path.exists())
        data = json.loads(self._file_path.read_text(encoding="utf-8"))
        self.assertEqual(data["schema_version"], _INFLIGHT_SCHEMA_VERSION)
        self.assertIn("saved_at", data)
        self.assertEqual(len(data["events"]), 1)
        self.assertEqual(data["events"][0]["id"], "evt-write")
        self.assertIn("saved_at_ts", data["events"][0])

    def test_atomic_write_no_tmp_left(self) -> None:
        # atomic 写后 .tmp 必须被 os.replace 消化掉，不留尾巴
        evt = _make_event("evt-atomic")
        with self._manager._queue_lock:
            self._manager._event_queue.append(evt)
            self._manager._inflight_persisted_ids = {evt.id}
            self._manager._persist_inflight_unlocked()
        leftover = list(self._tmp_dir.glob("*.tmp"))
        self.assertEqual(leftover, [], "atomic write 后不应残留 .tmp 文件")


# ----------------------------------------------------------------------------
# 5. _track / _untrack 行为
# ----------------------------------------------------------------------------


class TestTrackUntrackBehavior(_ManagerWithTmpInflight):
    def test_track_writes_event_to_disk(self) -> None:
        evt = _make_event("evt-track-1")
        with self._manager._queue_lock:
            self._manager._event_queue.append(evt)
        self._manager._track_event_inflight(evt)
        self.assertIn(evt.id, self._manager._inflight_persisted_ids)
        self.assertTrue(self._file_path.exists())
        data = json.loads(self._file_path.read_text(encoding="utf-8"))
        ids = [e["id"] for e in data["events"]]
        self.assertIn(evt.id, ids)

    def test_untrack_removes_event_from_disk(self) -> None:
        evt_a = _make_event("evt-a")
        evt_b = _make_event("evt-b")
        with self._manager._queue_lock:
            self._manager._event_queue.extend([evt_a, evt_b])
        self._manager._track_event_inflight(evt_a)
        self._manager._track_event_inflight(evt_b)
        self.assertEqual(len(self._manager._inflight_persisted_ids), 2)

        self._manager._untrack_event_inflight(evt_a.id)
        self.assertNotIn(evt_a.id, self._manager._inflight_persisted_ids)
        self.assertIn(evt_b.id, self._manager._inflight_persisted_ids)
        # 文件仍存在（还有 evt_b）
        self.assertTrue(self._file_path.exists())
        data = json.loads(self._file_path.read_text(encoding="utf-8"))
        ids = [e["id"] for e in data["events"]]
        self.assertEqual(ids, ["evt-b"])

    def test_last_untrack_removes_file(self) -> None:
        evt = _make_event("evt-only")
        with self._manager._queue_lock:
            self._manager._event_queue.append(evt)
        self._manager._track_event_inflight(evt)
        self.assertTrue(self._file_path.exists())

        self._manager._untrack_event_inflight(evt.id)
        self.assertEqual(self._manager._inflight_persisted_ids, set())
        self.assertFalse(
            self._file_path.exists(),
            "最后一个 in-flight 事件 untrack 后磁盘文件应当被删除",
        )

    def test_untrack_unknown_id_is_safe(self) -> None:
        # 未知 id 不在集合内 → 静默 no-op，不抛错
        self._manager._untrack_event_inflight("never-tracked")
        self.assertEqual(self._manager._inflight_persisted_ids, set())


# 6. get_status() inflight 字段


class TestGetStatusFields(_ManagerWithTmpInflight):
    def test_status_contains_inflight_persisted_count(self) -> None:
        status = self._manager.get_status()
        self.assertIn("inflight_persisted_count", status)
        self.assertEqual(status["inflight_persisted_count"], 0)

    def test_inflight_persisted_count_reflects_current_set(self) -> None:
        evt = _make_event("evt-status-count")
        with self._manager._queue_lock:
            self._manager._event_queue.append(evt)
        self._manager._track_event_inflight(evt)
        status = self._manager.get_status()
        self.assertEqual(status["inflight_persisted_count"], 1)

    def test_status_existing_ids_does_not_allocate_getattr_fallback(self) -> None:
        # get_status 为轮询路径：已有属性时勿分配空 set 默认值。
        self._manager._inflight_persisted_ids = set()
        with patch(
            "ai_intervention_agent.notification_manager.set",
            side_effect=AssertionError("unused getattr fallback allocated"),
            create=True,
        ):
            status = self._manager.get_status()
        self.assertEqual(status["inflight_persisted_count"], 0)

    def test_status_missing_ids_attr_still_reports_zero(self) -> None:
        del self._manager._inflight_persisted_ids
        status = self._manager.get_status()
        self.assertEqual(status["inflight_persisted_count"], 0)

    def test_status_contains_inflight_seen_at_startup_list(self) -> None:
        status = self._manager.get_status()
        self.assertIn("inflight_seen_at_startup", status)
        self.assertIsInstance(status["inflight_seen_at_startup"], list)

    def test_status_seen_at_startup_does_not_use_eager_getattr_list_fallback(
        self,
    ) -> None:
        # 轮询路径：勿在 getattr 前 eager 分配 ``[]`` 默认值。
        src = inspect.getsource(NotificationManager.get_status)
        self.assertNotIn(
            'getattr(self, "_inflight_seen_at_startup", [])',
            src,
        )
        self.assertIn(
            'getattr(self, "_inflight_seen_at_startup", None)',
            src,
        )

    def test_status_missing_seen_at_startup_attr_still_returns_empty_list(self) -> None:
        del self._manager._inflight_seen_at_startup
        status = self._manager.get_status()
        self.assertEqual(status["inflight_seen_at_startup"], [])

    def test_inflight_seen_at_startup_is_copy_not_internal_ref(self) -> None:
        # 内部状态被外部修改不应影响 manager 内部
        self._manager._inflight_seen_at_startup = [{"id": "boot-1"}]
        status = self._manager.get_status()
        seen = status["inflight_seen_at_startup"]
        seen.append({"id": "external-mutation"})
        # 内部仍是 1 条
        self.assertEqual(len(self._manager._inflight_seen_at_startup), 1)

    def test_status_provider_stats_does_not_use_eager_dict_fallback(self) -> None:
        # health/metrics 轮询：勿在 dict.get 前 eager 分配空 dict 默认值。
        src = inspect.getsource(NotificationManager.get_status)
        self.assertNotIn('self._stats.get("providers", {})', src)
        self.assertIn("stats_snapshot = self._stats.copy()", src)
        self.assertIn(
            'providers_stats_raw = stats_snapshot.pop("providers", None)', src
        )

    def test_status_missing_providers_stats_still_returns_empty_snapshot(self) -> None:
        with self._manager._stats_lock:
            self._manager._stats.pop("providers", None)

        status = self._manager.get_status()

        self.assertEqual(status["stats"]["providers"], {})


if __name__ == "__main__":
    unittest.main()

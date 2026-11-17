"""``NotificationManager.reset_for_testing()`` 与 conftest 自动隔离 singleton。

``_create_test_instance()`` 建新实例且不碰 singleton；``reset_for_testing()`` 清空
singleton 状态供依赖它的路由与旧测试使用。四层：callable 实例方法；清空队列与计数；
不替换 lock/config/executor；``_isolate_config_and_notification_singletons`` 须调用它。
"""

from __future__ import annotations

import inspect
import re
import sys
import threading
from pathlib import Path

REPO_ROOT = Path(__file__).resolve().parent.parent
SRC = REPO_ROOT / "src"
if str(SRC) not in sys.path:
    sys.path.insert(0, str(SRC))

from ai_intervention_agent.notification_manager import (
    NotificationManager,
    notification_manager,
)

_CONFTEST_PY = REPO_ROOT / "tests" / "conftest.py"
_NOTIFICATION_PY = SRC / "ai_intervention_agent" / "notification_manager.py"


class TestLayer1MethodAnchor:
    """Layer 1: ``reset_for_testing`` 必须是 ``NotificationManager`` 的
    callable instance method（不是 classmethod / staticmethod）。"""

    def test_method_exists(self):
        assert hasattr(NotificationManager, "reset_for_testing"), (
            "NotificationManager.reset_for_testing() not found. "
            "Test isolation requires this method on the singleton."
        )

    def test_method_is_callable(self):
        method = NotificationManager.reset_for_testing
        assert callable(method)

    def test_method_is_instance_method_not_classmethod(self):
        """须为 instance method（与 ``_create_test_instance`` classmethod 区分）。"""
        attr = inspect.getattr_static(NotificationManager, "reset_for_testing")
        assert not isinstance(attr, classmethod), (
            "reset_for_testing() must be instance method, not classmethod. "
            "(_create_test_instance is classmethod; reset_for_testing is "
            "instance method — they're complementary by design.)"
        )
        assert not isinstance(attr, staticmethod), (
            "reset_for_testing() must be instance method, not staticmethod."
        )

    def test_method_signature_takes_self_only(self):
        sig = inspect.signature(NotificationManager.reset_for_testing)
        params = list(sig.parameters.values())
        assert len(params) == 1, (
            f"reset_for_testing(self) should take only self, "
            f"got {len(params)} params: {[p.name for p in params]}"
        )
        assert params[0].name == "self"

    def test_method_returns_none(self):
        sig = inspect.signature(NotificationManager.reset_for_testing)
        annotation = sig.return_annotation
        assert annotation is None or annotation is type(None) or annotation == "None", (
            f"reset_for_testing() should return None, got annotation: {annotation!r}"
        )


class TestLayer2ResetBehavior:
    """Layer 2: 调用 ``reset_for_testing()`` 后，统计与队列 state 被清空。"""

    def test_stats_counters_reset_to_zero(self):
        notification_manager._stats["events_total"] = 42
        notification_manager._stats["events_succeeded"] = 30
        notification_manager._stats["events_failed"] = 12

        notification_manager.reset_for_testing()

        assert notification_manager._stats["events_total"] == 0
        assert notification_manager._stats["events_succeeded"] == 0
        assert notification_manager._stats["events_failed"] == 0

    def test_stats_schema_complete_after_reset(self):
        """reset 后 _stats 必须保留完整 schema（不能只清部分 key）。"""
        notification_manager._stats.clear()
        notification_manager._stats["random_key"] = "random_value"

        notification_manager.reset_for_testing()

        required = (
            "events_total",
            "events_succeeded",
            "events_failed",
            "attempts_total",
            "retries_scheduled",
            "last_event_id",
            "last_event_at",
            "providers",
        )
        for k in required:
            assert k in notification_manager._stats, (
                f"reset_for_testing() must restore _stats key {k!r} "
                f"(complete schema). Got keys: {list(notification_manager._stats)}"
            )

    def test_histograms_reset_to_empty(self):
        notification_manager._provider_latency_histograms["dummy"] = {
            "count": 99,
            "sum_seconds": 0.5,
        }
        notification_manager.reset_for_testing()
        assert notification_manager._provider_latency_histograms == {}

    def test_finalized_event_ids_reset_to_empty(self):
        notification_manager._finalized_event_ids["dummy-id"] = None
        notification_manager.reset_for_testing()
        assert notification_manager._finalized_event_ids == {}

    def test_event_queue_reset_to_empty(self):
        from typing import cast

        from ai_intervention_agent.notification_manager import NotificationEvent

        notification_manager._event_queue.append(cast(NotificationEvent, object()))
        notification_manager.reset_for_testing()
        assert notification_manager._event_queue == []

    def test_callbacks_reset_to_empty(self):
        notification_manager._callbacks["dummy_event"] = [lambda *a, **k: None]
        notification_manager.reset_for_testing()
        assert notification_manager._callbacks == {}

    def test_delayed_timers_reset_and_cancelled(self):
        timer = threading.Timer(60.0, lambda: None)
        timer.start()
        notification_manager._delayed_timers["dummy-id"] = timer

        notification_manager.reset_for_testing()

        assert notification_manager._delayed_timers == {}
        # Timer.cancel 后 callback 不再执行；检查 finished 比 thread alive 更可靠。
        assert timer.finished.is_set(), (
            "reset_for_testing() must cancel pending timers, otherwise "
            "they'd fire during later tests."
        )

    def test_inflight_sets_reset_to_empty(self):
        notification_manager._inflight_persisted_ids.add("dummy-id")
        notification_manager._inflight_seen_at_startup.append({"id": "dummy"})

        notification_manager.reset_for_testing()

        assert notification_manager._inflight_persisted_ids == set()
        assert notification_manager._inflight_seen_at_startup == []


class TestLayer3PreservesLifecycle:
    """Layer 3: ``reset_for_testing()`` 不替换 lock、config、
    _initialized 与 lifecycle 资源，避免破坏 singleton。"""

    def test_lock_instances_not_replaced(self):
        """同一个 lock 对象在 reset 前后必须是同一个（id 一致）。
        否则正在持锁的并发代码会跟新 lock 失同步。"""
        lock_ids_before = {
            "_stats_lock": id(notification_manager._stats_lock),
            "_providers_lock": id(notification_manager._providers_lock),
            "_queue_lock": id(notification_manager._queue_lock),
            "_callbacks_lock": id(notification_manager._callbacks_lock),
            "_delayed_timers_lock": id(notification_manager._delayed_timers_lock),
            "_config_lock": id(notification_manager._config_lock),
        }

        notification_manager.reset_for_testing()

        lock_ids_after = {
            "_stats_lock": id(notification_manager._stats_lock),
            "_providers_lock": id(notification_manager._providers_lock),
            "_queue_lock": id(notification_manager._queue_lock),
            "_callbacks_lock": id(notification_manager._callbacks_lock),
            "_delayed_timers_lock": id(notification_manager._delayed_timers_lock),
            "_config_lock": id(notification_manager._config_lock),
        }
        assert lock_ids_before == lock_ids_after, (
            "reset_for_testing() must NOT replace lock instances. "
            "Locks held by concurrent code would lose sync."
        )

    def test_initialized_flag_preserved(self):
        assert notification_manager._initialized is True
        notification_manager.reset_for_testing()
        assert notification_manager._initialized is True, (
            "reset_for_testing() must NOT touch _initialized "
            "(would cause __init__ to re-run config load)."
        )

    def test_config_object_preserved(self):
        """reset 不应替换 config 对象本身。"""
        cfg_id_before = id(notification_manager.config)
        notification_manager.reset_for_testing()
        cfg_id_after = id(notification_manager.config)
        assert cfg_id_before == cfg_id_after, (
            "reset_for_testing() must NOT replace config object "
            "(ConfigManager is the source of truth for config; conftest "
            "fixture handles config reload separately)."
        )

    def test_executor_preserved(self):
        """reset 不应替换 ThreadPoolExecutor。"""
        exec_id_before = id(notification_manager._executor)
        notification_manager.reset_for_testing()
        exec_id_after = id(notification_manager._executor)
        assert exec_id_before == exec_id_after, (
            "reset_for_testing() must NOT replace _executor "
            "(lifecycle is owned by __init__ / shutdown / restart)."
        )


class TestLayer4ConftestIntegration:
    """Layer 4: ``tests/conftest.py`` 必须调用 ``reset_for_testing()`` 在
    isolate fixture 里，让 singleton 跨测试隔离全自动化。"""

    def test_conftest_imports_notification_manager_singleton(self):
        text = _CONFTEST_PY.read_text(encoding="utf-8")
        assert "notification_manager" in text, (
            "conftest.py must import notification_manager singleton."
        )

    def test_conftest_calls_reset_for_testing(self):
        text = _CONFTEST_PY.read_text(encoding="utf-8")
        assert "notification_manager.reset_for_testing()" in text, (
            "conftest.py must call notification_manager.reset_for_testing() "
            "in _isolate_config_and_notification_singletons fixture. Without "
            "this, test isolation for NotificationManager is incomplete."
        )

    def test_conftest_reset_call_is_inside_isolate_fixture(self):
        """``reset_for_testing()`` 必须出现在
        ``_isolate_config_and_notification_singletons`` fixture 范围内。"""
        text = _CONFTEST_PY.read_text(encoding="utf-8")
        match = re.search(
            r"def\s+_isolate_config_and_notification_singletons\s*\(\s*\)"
            r"\s*:\s*\n.*?(?=\n@pytest\.fixture|\Z)",
            text,
            re.DOTALL,
        )
        assert match, (
            "cannot locate _isolate_config_and_notification_singletons "
            "fixture in conftest.py"
        )
        fixture_body = match.group(0)
        assert "reset_for_testing()" in fixture_body, (
            "reset_for_testing() call must be inside "
            "_isolate_config_and_notification_singletons fixture body, "
            "not in some other fixture."
        )


class TestR323MethodDocstring:
    """``reset_for_testing()`` docstring 须说明与 ``_create_test_instance`` 的区分及保留项。"""

    def test_method_has_docstring(self):
        doc = inspect.getdoc(NotificationManager.reset_for_testing)
        assert doc, "reset_for_testing() must have docstring"
        assert len(doc) >= 200, (
            f"reset_for_testing() docstring too short ({len(doc)} chars)."
        )

    def test_docstring_marks_test_only(self):
        doc = inspect.getdoc(NotificationManager.reset_for_testing)
        assert doc
        doc_lower = doc.lower()
        assert "test-only" in doc_lower or "test only" in doc_lower or "测试" in doc, (
            "docstring must mark method as Test-only to prevent production misuse."
        )

    def test_docstring_references_create_test_instance_complement(self):
        doc = inspect.getdoc(NotificationManager.reset_for_testing)
        assert doc
        assert "_create_test_instance" in doc

    def test_docstring_explains_preservation(self):
        """docstring 必须解释哪些东西不被 reset (lock / config /
        executor)，防止后续维护者误改成 'reset all'。"""
        doc = inspect.getdoc(NotificationManager.reset_for_testing)
        assert doc
        doc_lower = doc.lower()
        preservation_hints = (
            "不重置",
            "保留",
            "preserve",
            "lifecycle",
            "lock",
        )
        hits = sum(1 for kw in preservation_hints if kw.lower() in doc_lower)
        assert hits >= 2, (
            f"docstring must explain what's preserved (not reset), "
            f"hits {hits}/{len(preservation_hints)} for {preservation_hints}"
        )


class TestR323NotificationPyHasMethod:
    """Source-level grep: notification_manager.py 必须定义
    ``reset_for_testing`` 方法（anchor 测试）。"""

    def test_source_file_has_method_definition(self):
        text = _NOTIFICATION_PY.read_text(encoding="utf-8")
        assert "def reset_for_testing(self)" in text, (
            "notification_manager.py must define `def reset_for_testing(self)`"
        )

    def test_source_file_docstring_mentions_test_only(self):
        text = _NOTIFICATION_PY.read_text(encoding="utf-8")
        assert "def reset_for_testing(self)" in text
        assert "Test-only" in text or "test-only" in text.lower()

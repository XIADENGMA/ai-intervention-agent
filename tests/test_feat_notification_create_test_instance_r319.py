"""``NotificationManager._create_test_instance()`` 为测试提供隔离实例。

契约：classmethod 可调用；每次返回新实例（不是 singleton）；初始化与 ``__init__``
对齐的 lock、state 与 lifecycle 字段；``config`` 为默认 ``NotificationConfig()``；
``_executor`` 为 ``None``；``_send_single_notification`` 不抛 ``AttributeError``。
"""

from __future__ import annotations

import sys
from pathlib import Path

REPO_ROOT = Path(__file__).resolve().parent.parent
SRC = REPO_ROOT / "src"
if str(SRC) not in sys.path:
    sys.path.insert(0, str(SRC))


REQUIRED_R319_LOCKS = (
    "_stats_lock",
    "_providers_lock",
    "_callbacks_lock",
    "_delayed_timers_lock",
    "_queue_lock",
    "_config_lock",
)
"""``_create_test_instance()`` 必须初始化的 6 个 lock 字段。"""

REQUIRED_R319_STATE_DICTS = (
    "_providers",
    "_stats",
    "_callbacks",
    "_delayed_timers",
    "_provider_latency_histograms",
    "_finalized_event_ids",
    "_event_queue",
)
"""``_create_test_instance()`` 必须初始化的 7 个 state dict/list 字段。"""

REQUIRED_R319_LIFECYCLE_ATTRS = (
    "_executor",
    "_worker_thread",
    "_stop_event",
    "_shutdown_called",
    "_inflight_persisted_ids",
    "_inflight_seen_at_startup",
    "_finalized_max_size",
    "_config_file_mtime",
    "_initialized",
    "config",
)
"""``_create_test_instance()`` 必须初始化的 lifecycle / scalar attrs。"""

R316_ATTRS_SUBSET = (
    "_provider_latency_histograms",
    "_finalized_event_ids",
    "_finalized_max_size",
)
"""``_create_test_instance()`` 必须初始化这三个与 streak 路径相关的 attr。"""


class TestR319HelperExists:
    """Layer 1: ``_create_test_instance`` classmethod 必须存在且签名正确。"""

    def test_method_exists(self):
        from ai_intervention_agent.notification_manager import NotificationManager

        assert hasattr(NotificationManager, "_create_test_instance"), (
            "NotificationManager._create_test_instance() must exist "
            "(test-isolation pattern 2nd app)"
        )
        assert callable(NotificationManager._create_test_instance)

    def test_method_is_classmethod(self):
        from ai_intervention_agent.notification_manager import NotificationManager

        # classmethod 的 __self__ 是 class 本身
        bound = NotificationManager._create_test_instance
        # classmethod 在 class 上访问时是 bound method, __self__ 应该是 cls
        assert getattr(bound, "__self__", None) is NotificationManager, (
            "_create_test_instance must be a @classmethod"
        )


class TestR319InstanceIsNotSingleton:
    """Layer 2: 返回值必须是 fresh instance，不是 singleton ``_instance``。
    多次调用应返回不同 instance。"""

    def test_returns_instance_of_notification_manager(self):
        from ai_intervention_agent.notification_manager import NotificationManager

        inst = NotificationManager._create_test_instance()
        assert isinstance(inst, NotificationManager), (
            f"must return NotificationManager instance, got {type(inst).__name__}"
        )

    def test_multiple_calls_return_different_instances(self):
        from ai_intervention_agent.notification_manager import NotificationManager

        inst_a = NotificationManager._create_test_instance()
        inst_b = NotificationManager._create_test_instance()
        assert inst_a is not inst_b, (
            "_create_test_instance() must return DIFFERENT instances "
            "on each call (each test gets its own fresh isolated instance). "
            "Otherwise it would just be the singleton, defeating the purpose."
        )


class TestR319InstanceHasAllRequiredAttrs:
    """Layer 3: helper 返回的 instance 必须初始化全部 attr (locks / dicts /
    lifecycle)。"""

    def _fresh(self):
        from ai_intervention_agent.notification_manager import NotificationManager

        return NotificationManager._create_test_instance()

    def test_all_locks_present(self, subtests):
        inst = self._fresh()
        for attr in REQUIRED_R319_LOCKS:
            with subtests.test(attr=attr):
                assert hasattr(inst, attr), (
                    f"_create_test_instance must init lock `{attr}`"
                )
                # 验证是真的 lock（有 acquire / release method）
                obj = getattr(inst, attr)
                assert hasattr(obj, "acquire") and hasattr(obj, "release"), (
                    f"`{attr}` is not a Lock-like object: {type(obj).__name__}"
                )

    def test_all_state_dicts_present(self, subtests):
        inst = self._fresh()
        for attr in REQUIRED_R319_STATE_DICTS:
            with subtests.test(attr=attr):
                assert hasattr(inst, attr), (
                    f"_create_test_instance must init state attr `{attr}`"
                )

    def test_all_lifecycle_attrs_present(self, subtests):
        inst = self._fresh()
        for attr in REQUIRED_R319_LIFECYCLE_ATTRS:
            with subtests.test(attr=attr):
                assert hasattr(inst, attr), (
                    f"_create_test_instance must init lifecycle attr `{attr}`"
                )

    def test_r316_attrs_subset_covered(self, subtests):
        """helper 必须初始化 R316_ATTRS_SUBSET 中的三个字段。"""
        inst = self._fresh()
        for attr in R316_ATTRS_SUBSET:
            with subtests.test(attr=attr):
                assert hasattr(inst, attr), (
                    f"helper 必须初始化 `{attr}`（与 setUp 里手动初始化的字段相同）。"
                )


class TestR319InstanceDefaultsAreSafe:
    """Layer 4: helper 返回的 instance 默认值是安全的 (test-friendly)。
    - executor is None（不启 worker）
    - config 是 fresh NotificationConfig（不读文件）
    - _initialized is True（避免触发 __init__）
    - state dicts/sets 都是空的 / empty"""

    def test_executor_is_none(self):
        from ai_intervention_agent.notification_manager import NotificationManager

        inst = NotificationManager._create_test_instance()
        assert inst._executor is None, (
            "_executor must be None to skip background worker startup"
        )

    def test_config_is_fresh_notification_config(self):
        from ai_intervention_agent.notification_manager import (
            NotificationConfig,
            NotificationManager,
        )

        inst = NotificationManager._create_test_instance()
        assert isinstance(inst.config, NotificationConfig), (
            f"inst.config must be NotificationConfig, got {type(inst.config).__name__}"
        )

    def test_initialized_is_true(self):
        from ai_intervention_agent.notification_manager import NotificationManager

        inst = NotificationManager._create_test_instance()
        assert inst._initialized is True, (
            "_initialized must be True to prevent __init__() from "
            "re-running and re-reading config"
        )

    def test_state_dicts_are_empty(self):
        from ai_intervention_agent.notification_manager import NotificationManager

        inst = NotificationManager._create_test_instance()
        assert inst._providers == {}
        assert inst._callbacks == {}
        assert inst._delayed_timers == {}
        assert inst._provider_latency_histograms == {}
        assert inst._finalized_event_ids == {}
        assert inst._inflight_persisted_ids == set()
        assert inst._inflight_seen_at_startup == []
        assert inst._event_queue == []


class TestR319EndToEndRuntimeContract:
    """调用 helper 后 ``_send_single_notification`` 不抛 ``AttributeError``，
    ``success_streak`` 正确累加。"""

    def test_send_path_does_not_raise_after_helper(self):
        from unittest.mock import MagicMock

        from ai_intervention_agent.notification_manager import (
            NotificationEvent,
            NotificationManager,
            NotificationType,
        )
        from ai_intervention_agent.notification_models import NotificationTrigger

        inst = NotificationManager._create_test_instance()

        prov = MagicMock()
        prov.send.return_value = True
        inst._providers[NotificationType.BARK] = prov

        event = NotificationEvent(
            id="r319-t1",
            title="t",
            message="m",
            trigger=NotificationTrigger.IMMEDIATE,
            types=[NotificationType.BARK],
        )
        ok = inst._send_single_notification(NotificationType.BARK, event)

        assert ok is True
        bark = inst._stats["providers"]["bark"]
        assert bark["success_streak"] == 1, (
            f"runtime contract: success_streak should be 1 after 1 "
            f"successful send, got {bark['success_streak']} — helper "
            f"missing an attr probably."
        )
        assert bark["failure_streak"] == 0

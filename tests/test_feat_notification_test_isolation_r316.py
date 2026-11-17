"""Streak send-path tests must initialize every attr used on ``_send_single_notification``.

Singleton ``NotificationManager`` plus partial setUp left ``_provider_latency_histograms``
and related fields unset. ``AttributeError`` in the send path was swallowed, so streak stayed 0
and tests flaked under parallel runs.

Locks ``test_notification_health_streak_r145.py`` setUp (or ``_create_test_instance()``)
against ``REQUIRED_R145_SETUP_ATTRS``.
"""

from __future__ import annotations

import inspect
import re
import sys
from pathlib import Path

REPO_ROOT = Path(__file__).resolve().parent.parent
SRC = REPO_ROOT / "src"
if str(SRC) not in sys.path:
    sys.path.insert(0, str(SRC))


_R145_TEST_PATH = REPO_ROOT / "tests" / "test_notification_health_streak_r145.py"
_NOTIFICATION_MANAGER_PATH = (
    REPO_ROOT / "src" / "ai_intervention_agent" / "notification_manager.py"
)

REQUIRED_R145_SETUP_ATTRS = (
    "_provider_latency_histograms",
    "_finalized_event_ids",
    "_finalized_max_size",
)
"""Attrs on the send path that the streak test setUp must initialize."""


class TestR145SetupCoversAllSendPathAttrs:
    """Streak test setUp must cover send-path attrs: per-attr assignment or ``_create_test_instance()``."""

    def test_r145_test_file_exists(self):
        assert _R145_TEST_PATH.is_file(), f"test file missing: {_R145_TEST_PATH}"

    def test_r145_setup_covers_required_attrs_via_one_of_two_modes(self, subtests):
        text = _R145_TEST_PATH.read_text(encoding="utf-8")
        # Helper mode: file calls ``_create_test_instance()``.
        uses_r319_helper = bool(re.search(r"_create_test_instance\s*\(\s*\)", text))
        for attr in REQUIRED_R145_SETUP_ATTRS:
            with subtests.test(attr=attr):
                # 旧模式：直接 self.mgr.<attr> = ...
                old_pattern = rf"self\.mgr\.{re.escape(attr)}\s*="
                old_mode_ok = bool(re.search(old_pattern, text))
                if uses_r319_helper or old_mode_ok:
                    # 至少一种模式覆盖 → 通过
                    continue
                raise AssertionError(
                    f"setUp missing coverage for `self.mgr.{attr}`. "
                    f"`_send_single_notification` needs it. Options:\n"
                    f"  - add `self.mgr.{attr} = ...` in setUp\n"
                    f"  - preferred: use "
                    f"`NotificationManager._create_test_instance()` in setUp "
                    f"(the helper initializes all attributes in one place)\n"
                    f"See test_feat_notification_test_isolation_r316.py and "
                    f"the NotificationManager._create_test_instance() docstring."
                )


class TestR319HelperInitializesRequiredAttrs:
    """``_create_test_instance()`` must initialize every ``REQUIRED_R145_SETUP_ATTRS`` entry."""

    def test_r319_helper_exists_in_notification_manager(self):
        from ai_intervention_agent.notification_manager import NotificationManager

        assert hasattr(NotificationManager, "_create_test_instance"), (
            "NotificationManager must expose "
            "`_create_test_instance()` classmethod for test isolation"
        )
        assert callable(NotificationManager._create_test_instance)

    def test_r319_helper_initializes_required_attrs(self, subtests):
        """端到端：调 helper 后，全 REQUIRED_R145_SETUP_ATTRS 都存在。"""
        from ai_intervention_agent.notification_manager import NotificationManager

        inst = NotificationManager._create_test_instance()
        for attr in REQUIRED_R145_SETUP_ATTRS:
            with subtests.test(attr=attr):
                assert hasattr(inst, attr), (
                    f"NotificationManager._create_test_instance() "
                    f"must initialize `{attr}`. Current helper missing "
                    f"this attr: update _create_test_instance() body."
                )


class TestSendSinglePathReferencesRequiredAttrs:
    """Send-path source must still reference the attrs in ``REQUIRED_R145_SETUP_ATTRS``."""

    def test_source_file_exists(self):
        assert _NOTIFICATION_MANAGER_PATH.is_file()

    def test_send_single_notification_method_exists(self):
        from ai_intervention_agent.notification_manager import NotificationManager

        assert hasattr(NotificationManager, "_send_single_notification"), (
            "anchor missing: NotificationManager._send_single_notification"
        )

    def test_record_provider_latency_bucket_method_exists(self):
        from ai_intervention_agent.notification_manager import NotificationManager

        assert hasattr(NotificationManager, "_record_provider_latency_bucket"), (
            "anchor missing: NotificationManager._record_provider_latency_bucket"
        )

    def test_record_provider_latency_bucket_reads_histograms_attr(self):
        from ai_intervention_agent.notification_manager import NotificationManager

        source = inspect.getsource(NotificationManager._record_provider_latency_bucket)
        assert "self._provider_latency_histograms" in source, (
            "`_record_provider_latency_bucket` must read "
            "`self._provider_latency_histograms` so missing-attr → "
            "AttributeError → silent test fail loop is reproducible. "
            "If you renamed the attr, update REQUIRED_R145_SETUP_ATTRS too."
        )


class TestR316InitInitializesRequiredAttrs:
    """``NotificationManager.__init__`` must set every ``REQUIRED_R145_SETUP_ATTRS`` attr."""

    def test_init_source_initializes_all_required_attrs(self, subtests):
        from ai_intervention_agent.notification_manager import NotificationManager

        source = inspect.getsource(NotificationManager.__init__)
        for attr in REQUIRED_R145_SETUP_ATTRS:
            with subtests.test(attr=attr):
                pattern = rf"self\.{re.escape(attr)}\s*[:=]"
                assert re.search(pattern, source), (
                    f"NotificationManager.__init__ must "
                    f"initialize `self.{attr}` (referenced on "
                    f"`_send_single_notification` path). If you moved it "
                    f"elsewhere, update REQUIRED_R145_SETUP_ATTRS."
                )


class TestR316SetupActuallyExercisesSendPath:
    """After streak test setUp, the send path must not raise ``AttributeError``."""

    def test_r145_setup_followed_by_send_does_not_raise_attribute_error(self):
        import importlib.machinery
        import importlib.util

        spec_loader = importlib.machinery.SourceFileLoader(
            "_r316_load_r145_module", str(_R145_TEST_PATH)
        )
        spec = importlib.util.spec_from_loader("_r316_load_r145_module", spec_loader)
        assert spec is not None
        mod = importlib.util.module_from_spec(spec)
        spec_loader.exec_module(mod)

        TestClass = mod.TestStreakInRealNotificationManagerSendPath
        case = TestClass()
        case.setUp()

        from unittest.mock import MagicMock

        from ai_intervention_agent.notification_manager import NotificationType

        prov = MagicMock()
        prov.send.return_value = True
        case.mgr._providers[NotificationType.BARK] = prov

        event = case._make_event()
        ok = case.mgr._send_single_notification(NotificationType.BARK, event)

        assert ok is True, (
            "_send_single_notification should return True for "
            "a successful provider after setUp"
        )
        bark = case.mgr._stats["providers"]["bark"]
        assert bark["success_streak"] == 1, (
            f"success_streak must be 1 after 1 successful send, "
            f"but got {bark['success_streak']}. setUp may be missing an attr "
            f"in REQUIRED_R145_SETUP_ATTRS. Check `_send_single_notification` "
            f"source for new attribute references."
        )

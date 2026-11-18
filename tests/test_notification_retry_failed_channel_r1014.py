"""A failed push channel is retried on its own; web and sound do not count as delivery.

Previously one successful web or sound channel blocked retry even when Bark failed. Web and sound
only stash metadata nothing reads. Bark and system notification channels drive retry; web and sound
apply only when no sending channel was requested.

Covers: per-channel retry, web/sound not masking push failure, legacy paths, timeouts, and logging.
"""

from __future__ import annotations

import threading
import time
from collections.abc import Iterator
from concurrent.futures import ThreadPoolExecutor
from typing import Any
from unittest.mock import patch

import pytest

from ai_intervention_agent import notification_manager as manager_module
from ai_intervention_agent.notification_manager import NotificationManager
from ai_intervention_agent.notification_models import NotificationType

WEB = NotificationType.WEB
SOUND = NotificationType.SOUND
BARK = NotificationType.BARK
SYSTEM = NotificationType.SYSTEM


class _Channel:
    """A provider that answers from a script; the last answer repeats."""

    def __init__(self, *answers: bool | BaseException) -> None:
        self._answers = answers
        self.calls = 0

    def send(self, event: Any) -> bool:
        self.calls += 1
        answer = self._answers[min(self.calls, len(self._answers)) - 1]
        if isinstance(answer, BaseException):
            raise answer
        return answer


@pytest.fixture
def mgr() -> Iterator[NotificationManager]:
    manager = NotificationManager._create_test_instance()
    manager._executor = ThreadPoolExecutor(max_workers=4, thread_name_prefix="R1014")
    manager.config.retry_delay = 0
    manager.config.bark_timeout = 1
    yield manager
    manager._executor.shutdown(wait=True)


def _deliver(
    manager: NotificationManager,
    channels: dict[NotificationType, Any],
    *,
    retry_count: int = 3,
) -> tuple[dict[str, Any], list[str]]:
    """Send one event to ``channels`` and wait until it is settled; return the stats and the
    ids of the events that went to the fallback."""
    manager.config.retry_count = retry_count
    fallbacks: list[str] = []
    manager.add_callback(
        "notification_fallback", lambda event: fallbacks.append(event.id)
    )
    for kind, channel in channels.items():
        manager.register_provider(kind, channel)
    manager.send_notification("t", "m", types=list(channels))
    deadline = time.monotonic() + 5
    while (
        manager.get_status()["stats"]["events_in_flight"]
        and time.monotonic() < deadline
    ):
        time.sleep(0.01)
    return manager.get_status()["stats"], fallbacks


def _outcome(stats: dict[str, Any]) -> tuple[int, int]:
    return stats["events_succeeded"], stats["events_failed"]


def test_a_failed_push_is_retried_beside_web_and_sound(
    mgr: NotificationManager,
) -> None:
    web, sound, bark = _Channel(True), _Channel(True), _Channel(False, False, True)

    stats, fallbacks = _deliver(mgr, {WEB: web, SOUND: sound, BARK: bark})

    assert (web.calls, sound.calls, bark.calls) == (1, 1, 3)
    assert stats["retries_scheduled"] == 2
    assert _outcome(stats) == (1, 0)
    assert fallbacks == []


def test_a_channel_that_got_through_is_not_sent_again(mgr: NotificationManager) -> None:
    system, bark = _Channel(True), _Channel(False)

    stats, fallbacks = _deliver(mgr, {SYSTEM: system, BARK: bark}, retry_count=2)

    assert (system.calls, bark.calls) == (1, 3)
    assert _outcome(stats) == (1, 0)
    assert fallbacks == []


def test_web_and_sound_do_not_make_a_failed_push_a_delivery(
    mgr: NotificationManager,
) -> None:
    web, sound, bark = _Channel(True), _Channel(True), _Channel(False)

    stats, fallbacks = _deliver(
        mgr, {WEB: web, SOUND: sound, BARK: bark}, retry_count=2
    )

    assert bark.calls == 3
    assert stats["providers"]["bark"]["failure"] == 3
    assert _outcome(stats) == (0, 1)
    assert len(fallbacks) == 1


def test_a_failing_web_channel_is_not_retried_beside_a_channel_that_sends(
    mgr: NotificationManager,
) -> None:
    web, bark = _Channel(False), _Channel(True)

    stats, fallbacks = _deliver(mgr, {WEB: web, BARK: bark})

    assert (web.calls, bark.calls) == (1, 1)
    assert stats["retries_scheduled"] == 0
    assert _outcome(stats) == (1, 0)
    assert fallbacks == []


def test_without_a_channel_that_sends_web_and_sound_decide(
    mgr: NotificationManager,
) -> None:
    web, sound = _Channel(True), _Channel(False, False, True)

    stats, fallbacks = _deliver(mgr, {WEB: web, SOUND: sound})

    assert (web.calls, sound.calls) == (1, 3)
    assert _outcome(stats) == (1, 0)
    assert fallbacks == []


def test_every_channel_failing_fails_the_event_and_falls_back(
    mgr: NotificationManager,
) -> None:
    system, bark = _Channel(False), _Channel(False)

    stats, fallbacks = _deliver(mgr, {SYSTEM: system, BARK: bark}, retry_count=2)

    assert (system.calls, bark.calls) == (3, 3)
    assert _outcome(stats) == (0, 1)
    assert len(fallbacks) == 1


def test_a_push_delivered_on_a_retry_is_a_delivery(mgr: NotificationManager) -> None:
    bark = _Channel(False, True)

    stats, fallbacks = _deliver(mgr, {BARK: bark})

    assert bark.calls == 2
    assert _outcome(stats) == (1, 0)
    assert fallbacks == []


def test_no_retries_means_one_attempt_and_a_failed_event(
    mgr: NotificationManager,
) -> None:
    sound, bark = _Channel(True), _Channel(False)

    stats, fallbacks = _deliver(mgr, {SOUND: sound, BARK: bark}, retry_count=0)

    assert (sound.calls, bark.calls) == (1, 1)
    assert _outcome(stats) == (0, 1)
    assert len(fallbacks) == 1


def test_a_channel_that_raises_is_retried(mgr: NotificationManager) -> None:
    sound, bark = _Channel(True), _Channel(RuntimeError("boom"), True)

    stats, _ = _deliver(mgr, {SOUND: sound, BARK: bark})

    assert (sound.calls, bark.calls) == (1, 2)
    assert _outcome(stats) == (1, 0)


def test_a_push_that_has_not_answered_when_the_wait_ends_is_retried(
    mgr: NotificationManager,
) -> None:
    release = threading.Event()

    class _Slow(_Channel):
        def send(self, event: Any) -> bool:
            self.calls += 1
            if self.calls == 1:
                release.wait(5)
            return True

    sound, bark = _Channel(True), _Slow()

    with patch.object(manager_module, "_AS_COMPLETED_TIMEOUT_BUFFER_SECONDS", -0.5):
        try:
            stats, _ = _deliver(mgr, {SOUND: sound, BARK: bark})
        finally:
            release.set()

    assert (sound.calls, bark.calls) == (1, 2)
    assert _outcome(stats) == (1, 0)


def test_an_error_in_a_retry_does_not_undo_an_earlier_delivery(
    mgr: NotificationManager,
) -> None:
    system, bark = _Channel(True), _Channel(False)
    real_submit = mgr._executor.submit
    submitted: list[None] = []

    def submit(fn: Any, *args: Any, **kwargs: Any) -> Any:
        submitted.append(None)
        if len(submitted) > 2:
            raise ValueError("the retry could not be queued")
        return real_submit(fn, *args, **kwargs)

    with patch.object(mgr._executor, "submit", side_effect=submit):
        stats, fallbacks = _deliver(mgr, {SYSTEM: system, BARK: bark}, retry_count=1)

    assert len(submitted) == 3
    assert _outcome(stats) == (1, 0)
    assert fallbacks == []


def test_an_error_in_a_retry_retries_only_what_that_retry_was_to_send(
    mgr: NotificationManager,
) -> None:
    system, bark = _Channel(True), _Channel(False, True)
    real_submit = mgr._executor.submit
    submitted: list[None] = []

    def submit(fn: Any, *args: Any, **kwargs: Any) -> Any:
        submitted.append(None)
        if len(submitted) == 3:
            raise ValueError("the retry could not be queued")
        return real_submit(fn, *args, **kwargs)

    with patch.object(mgr._executor, "submit", side_effect=submit):
        stats, fallbacks = _deliver(mgr, {SYSTEM: system, BARK: bark}, retry_count=2)

    assert (system.calls, bark.calls) == (1, 2)
    assert _outcome(stats) == (1, 0)
    assert fallbacks == []


def test_the_retry_warning_names_the_channels_it_retries(
    mgr: NotificationManager,
) -> None:
    system, bark = _Channel(True), _Channel(False)

    with patch.object(manager_module.logger, "warning") as warning:
        _deliver(mgr, {SYSTEM: system, BARK: bark}, retry_count=1)

    messages = [str(call.args[0]) for call in warning.call_args_list]
    retries = [message for message in messages if "将在约" in message]
    assert len(retries) == 1, messages
    assert "未送达：bark，" in retries[0]
    assert "system" not in retries[0]


def test_a_channel_that_never_got_through_is_named_in_the_log(
    mgr: NotificationManager,
) -> None:
    system, bark = _Channel(True), _Channel(False)

    with patch.object(manager_module.logger, "warning") as warning:
        _deliver(mgr, {SYSTEM: system, BARK: bark}, retry_count=1)

    messages = [str(call.args[0]) for call in warning.call_args_list]
    assert any("bark" in message and "仍未送达" in message for message in messages)
    assert not any(
        "system" in message and "仍未送达" in message for message in messages
    )

"""R1014: a push that failed is retried, and web and sound do not make it a delivery.

``NotificationManager._process_event`` retried an event only when every channel had failed, and
counted it as delivered as soon as one channel had succeeded. The web and sound providers cannot fail:
all they do is write the data a page would show or play into ``event.metadata``, and nothing in
the project reads it. So with the defaults, where both are on, one failed Bark push was tried once,
counted as a delivery and never retried; ``retry_count`` and ``retry_delay`` did nothing for it,
and ``events_failed`` / ``delivery_success_rate`` could not show it.

The channels that really send something (Bark and the system notification) now decide, and a
channel that failed is retried on its own. Web and sound decide only when neither of those two was
asked for.

A. a failed push is retried although the other channels succeeded, and only it is sent again;
B. web and sound do not turn a failed push into a delivery, and a failing one of them is not
   retried beside a channel that sends;
C. without a sending channel web and sound decide, as before;
D. what stays as it was: all channels failing, a delivery on a retry, no retries, a channel that
   raises;
E. a channel that has not answered when the wait ends is retried; an error in a retry does not
   undo an earlier delivery; a channel that never got through is named in the log.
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

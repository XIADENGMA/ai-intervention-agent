"""R1096: a Bark push is taken off the phone when its task is over.

The push for a task says "please answer". Once the question has an answer (or the call timed out,
or the agent cancelled it) the push is stale: it stays on the lock screen and the history of the Bark
app, and tapping it opens a page with nothing to answer. Bark can delete a notification it has
already delivered: a second push to the same server with the same ``id`` and ``delete = "1"`` is a
silent background push that removes the notification and its entry in the history (read in
``route_push.go`` and ``apns/apns.go`` of bark-server: ``id`` is the collapse id *and* an extra field,
``IsDelete()`` turns the push into a background push).

``bark_retract`` (off by default) makes the Bark channel do that:

* a push that belongs to a task (the event has a ``task_id``; the test button's event does not count)
  carries ``id = "aiia-" + 32 hex digits of sha256(task_id)``; the two sides (the pusher and the one who
  retracts) compute the same id and no state has to travel between them;
* ``bark_retract.RetractionLedger`` remembers, per task, which servers may have received the push.
  It is pure state with the four orderings that must not go wrong (see the module);
* ``BarkNotificationProvider.retract`` sends the delete: exactly ``device_key``, ``id`` and
  ``delete = "1"``, to every server that may have the push, never raising;
* ``BarkNotificationProvider.retract_in_background`` does it on a daemon thread of its own: the event
  loop never waits for Bark and neither does the exit of the process (the workers of the notification
  pool are not daemon threads, and the interpreter waits for them); ``wait_for_retractions`` is the
  limited wait of the exit path; ``NotificationManager.retract_task`` asks the channel for the one or,
  with a timeout, does it in the calling thread (process exit);
* the MCP server calls it where a task ends: first statement of the ``finally`` of
  ``wait_for_task_completion`` (answered, timed out, cancelled, failed), the cancel branch of
  ``interactive_feedback`` (cancelled before the wait began), and ``_close_inflight_tasks_sync`` (the
  process exits while a task is waiting; bounded by ``_SHUTDOWN_RETRACT_BUDGET_S``, which also covers
  the wait for the retractions that are already running).

What this file pins:

* A. the push id: the same for the same task everywhere, valid for any text, small enough for a
  collapse id;
* B. the ledger: normal order, a task that ends before its push, during its push, with overlapping
  pushes, with two servers, with a failed push; the bounds of its memory;
* C. the provider with a recording session: no ``id`` and no ledger entry unless the setting is on, the
  event has a string task id and is not a test; the delete is exact and goes once to every server that
  may have the push (also when the configuration changed in between); which answers and errors count as
  "may have reached"; a retraction during the push waits for it; the delete never raises; its timeout;
  the ``id`` counts in the byte budget of the push; the retraction on a thread of its own (daemon,
  registered before it can end, the limited wait that gives up on a thread once and does not wait for
  it again);
* D. the manager: background or inline, nothing to do (and nothing said) without a Bark channel, safe
  after shutdown, never raising whatever the channel does, the wait handed to the channel;
* E. the MCP server: each way the wait can end retracts exactly once and first, the retraction does not
  make the event loop wait for Bark, the cancel window before the wait, the exit path and its budget
  (one budget for every run of the exit path, retractions already running included);
* F. a real loopback Bark server: the bytes on the wire, the order push then delete when the task ends
  during the push, a delete that fails or hangs, a server that is gone, and the whole path from
  ``_dispatch_new_task_notification`` to the delete;
* G. the setting in the template and the documentation, and ``bark_retract`` stays free of I/O.

Pattern: B (the other side reads the request as Bark reads it) and C (state shared by threads).
"""

from __future__ import annotations

import ast
import asyncio
import json
import threading
import time
import tomllib
from collections.abc import Iterator
from concurrent.futures import ThreadPoolExecutor
from http.server import BaseHTTPRequestHandler, ThreadingHTTPServer
from pathlib import Path
from types import SimpleNamespace
from typing import Any
from unittest.mock import AsyncMock, MagicMock

import anyio
import httpx
import pytest

import ai_intervention_agent.server_feedback as server
from ai_intervention_agent import bark_options, bark_retract
from ai_intervention_agent import notification_manager as notification_manager_module
from ai_intervention_agent import (
    notification_providers as notification_providers_module,
)
from ai_intervention_agent.bark_options import (
    BARK_FULL_MESSAGE_KEY,
    BARK_PAYLOAD_BUDGET,
)
from ai_intervention_agent.bark_retract import (
    ENDED_MAX,
    ENDED_TTL_S,
    SENT_MAX,
    RetractionLedger,
    Target,
    push_id,
)
from ai_intervention_agent.notification_manager import NotificationManager
from ai_intervention_agent.notification_models import (
    NotificationEvent,
    NotificationTrigger,
    NotificationType,
)
from ai_intervention_agent.notification_providers import BarkNotificationProvider
from ai_intervention_agent.server_config import WebUIConfig
from ai_intervention_agent.shared_types import SECTION_MODELS
from tests.test_bark_options_r1095 import apns_payload_size, budget_size
from tests.test_notification_off_event_loop_r776 import (
    CLOSE_URL,
    TASK_ID,
    TASKS_URL,
    _cancel_like_the_mcp_runner,
    _Client,
    _Harness,
)
from tests.test_shutdown_closes_waiting_tasks_r905 import FakeWebUI

REPO = Path(__file__).resolve().parent.parent

# tests/conftest.py makes every ``httpx.Client.send`` raise, so that no test reaches a network.
# Section F talks to a loopback server of its own, so it keeps the real method from import time.
_REAL_CLIENT_SEND = httpx.Client.send


# --------------------------------------------------------------------------------------------------
# Fakes
# --------------------------------------------------------------------------------------------------
class Answer:
    def __init__(self, status_code: int = 200) -> None:
        self.status_code = status_code
        self.text = ""

    def json(self) -> dict[str, int]:
        return {"code": self.status_code}


class Call:
    def __init__(
        self, url: str, body: dict[str, Any], timeout: Any, thread: str
    ) -> None:
        self.url = url
        self.body = body
        self.timeout = timeout
        self.thread = thread

    @property
    def is_delete(self) -> bool:
        return self.body.get("delete") == "1"


class Session:
    """Records every POST; ``script`` is what the next POSTs do: an ``Answer``, an exception to raise,
    or a function to call (it can block, the thread is the sender's own)."""

    def __init__(self, *script: Any) -> None:
        self.calls: list[Call] = []
        self._script = list(script)
        self._lock = threading.Lock()

    def post(self, url: str, **kwargs: Any) -> Answer:
        with self._lock:
            self.calls.append(
                Call(
                    url,
                    kwargs["json"],
                    kwargs["timeout"],
                    threading.current_thread().name,
                )
            )
            step = self._script.pop(0) if self._script else None
        if callable(step):
            step = step()
        if isinstance(step, BaseException):
            raise step
        return step if step is not None else Answer()

    def close(self) -> None:
        return None

    @property
    def deletes(self) -> list[Call]:
        return [call for call in self.calls if call.is_delete]

    @property
    def pushes(self) -> list[Call]:
        return [call for call in self.calls if not call.is_delete]


class Config:
    def __init__(self, **settings: Any) -> None:
        self.bark_enabled = True
        self.bark_url = "http://h.test/push"
        self.bark_device_key = "DEVICEKEY123"
        self.bark_icon = ""
        self.bark_action = "none"
        self.bark_url_template = ""
        self.bark_timeout = 10
        self.bark_retract = True
        for name, value in settings.items():
            setattr(self, name, value)


@pytest.fixture
def logged(monkeypatch: pytest.MonkeyPatch) -> list[str]:
    """Every message the provider and the manager log (their logger does not reach pytest's capture)."""
    messages: list[str] = []

    def collect(message: Any, *_args: Any, **_kwargs: Any) -> None:
        messages.append(str(message))

    for module in (notification_providers_module, notification_manager_module):
        for level in ("debug", "info", "warning", "error"):
            monkeypatch.setattr(module.logger, level, collect)
    return messages


def make_provider(session: Any, **settings: Any) -> BarkNotificationProvider:
    provider = BarkNotificationProvider(Config(**settings))
    provider.session.close()  # the real client is never used
    provider.session = session
    return provider


def event(task_id: Any = "t1", **metadata: Any) -> NotificationEvent:
    meta: dict[str, Any] = dict(metadata)
    if task_id is not None:
        meta["task_id"] = task_id
    return NotificationEvent.model_construct(
        id=f"ev-{task_id}",
        title="Title",
        message="Message",
        trigger=NotificationTrigger.IMMEDIATE,
        types=[NotificationType.BARK],
        metadata=meta,
    )


A = Target("http://a.test/push", "KEY-A")
B = Target("http://b.test/push", "KEY-B")


# --------------------------------------------------------------------------------------------------
# A. The push id
# --------------------------------------------------------------------------------------------------
class TestThePushId:
    @pytest.mark.parametrize(
        ("task_id", "expected"),
        [
            ("t1", "aiia-628b49d96dcde97a430dd4f597705899"),
            ("task-1", "aiia-7afaa346b4bf92bf9dc21e9ae8098874"),
            ("", "aiia-e3b0c44298fc1c149afbf4c8996fb924"),
            ("任务-1", "aiia-69ba32ab1422303e68786b2bab7ce5cd"),
            ("\ud800", "aiia-8a8de823d5ed3e12746a62ef169bcf37"),
        ],
    )
    def test_it_is_the_prefix_and_32_digits_of_the_sha256(
        self, task_id: str, expected: str
    ) -> None:
        """Written as literals: the pusher and the one who retracts must always agree, in every release."""
        assert push_id(task_id) == expected

    def test_the_parts_are_what_the_documents_say(self) -> None:
        assert bark_retract.PUSH_ID_PREFIX == "aiia-"
        assert bark_retract.PUSH_ID_DIGITS == 32

    @pytest.mark.parametrize(
        "task_id", ["x" * 100_000, "\u2028<>&" * 50, "a\x00b", "😀" * 1000, "\udfff"]
    )
    def test_any_text_gives_an_id_a_collapse_id_can_hold(self, task_id: str) -> None:
        """The collapse id of APNs is at most 64 bytes; a task id is not under our control."""
        result = push_id(task_id)
        assert len(result.encode("utf-8")) == 37 <= 64
        assert result.startswith("aiia-")
        assert set(result[len("aiia-") :]) <= set("0123456789abcdef")

    def test_tasks_do_not_share_an_id(self) -> None:
        assert len({push_id(f"task-{n}") for n in range(2000)}) == 2000

    def test_it_is_the_same_every_time(self) -> None:
        assert push_id("same") == push_id("same")


# --------------------------------------------------------------------------------------------------
# B. The ledger
# --------------------------------------------------------------------------------------------------
class Clock:
    def __init__(self) -> None:
        self.now = 1000.0

    def __call__(self) -> float:
        return self.now


class TestTheLedger:
    def test_a_push_that_arrived_is_deleted_once_when_the_task_ends(self) -> None:
        ledger = RetractionLedger()
        assert ledger.begin("t", A) is True
        assert ledger.finish("t", A, reached=True) == ()
        assert ledger.retract("t") == (A,)
        assert ledger.retract("t") == ()

    def test_a_task_that_never_pushed_has_nothing_to_delete(self) -> None:
        assert RetractionLedger().retract("never") == ()

    def test_a_push_that_did_not_arrive_has_nothing_to_delete(self) -> None:
        ledger = RetractionLedger()
        ledger.begin("t", A)
        assert ledger.finish("t", A, reached=False) == ()
        assert ledger.retract("t") == ()

    def test_a_push_after_the_end_is_not_sent(self) -> None:
        """A retry timer or a queued event that comes after the answer: the push would be stale at once."""
        ledger = RetractionLedger()
        assert ledger.retract("t") == ()
        assert ledger.begin("t", A) is False

    def test_a_push_after_the_end_of_a_pushed_task_is_not_sent_either(self) -> None:
        ledger = RetractionLedger()
        ledger.begin("t", A)
        ledger.finish("t", A, reached=True)
        assert ledger.retract("t") == (A,)
        assert ledger.begin("t", A) is False

    def test_an_end_during_the_push_hands_the_delete_to_the_push(self) -> None:
        """Deleting first would reach the server before the push, which would then stay for good."""
        ledger = RetractionLedger()
        ledger.begin("t", A)
        assert ledger.retract("t") == ()
        assert ledger.finish("t", A, reached=True) == (A,)
        assert ledger.retract("t") == ()

    def test_an_end_during_a_push_that_fails_deletes_nothing(self) -> None:
        ledger = RetractionLedger()
        ledger.begin("t", A)
        ledger.retract("t")
        assert ledger.finish("t", A, reached=False) == ()

    def test_with_two_pushes_in_flight_the_last_one_to_return_deletes(self) -> None:
        ledger = RetractionLedger()
        ledger.begin("t", A)
        ledger.begin("t", A)
        assert ledger.retract("t") == ()
        assert ledger.finish("t", A, reached=True) == ()
        assert ledger.finish("t", A, reached=True) == (A,)
        assert ledger.retract("t") == ()

    def test_the_first_push_failing_and_the_second_arriving_still_deletes(self) -> None:
        ledger = RetractionLedger()
        ledger.begin("t", A)
        ledger.begin("t", A)
        ledger.retract("t")
        assert ledger.finish("t", A, reached=False) == ()
        assert ledger.finish("t", A, reached=True) == (A,)

    def test_every_server_that_may_have_the_push_is_deleted_from_in_order(self) -> None:
        ledger = RetractionLedger()
        for target in (A, B):
            ledger.begin("t", target)
            ledger.finish("t", target, reached=True)
        assert ledger.retract("t") == (A, B)

    def test_a_server_the_push_did_not_reach_is_left_alone(self) -> None:
        ledger = RetractionLedger()
        ledger.begin("t", A)
        ledger.finish("t", A, reached=False)
        ledger.begin("t", B)
        ledger.finish("t", B, reached=True)
        assert ledger.retract("t") == (B,)

    def test_a_server_that_has_the_push_stays_in_the_list_after_a_failed_retry(
        self,
    ) -> None:
        ledger = RetractionLedger()
        ledger.begin("t", A)
        ledger.finish("t", A, reached=True)
        ledger.begin("t", A)
        ledger.finish("t", A, reached=False)
        assert ledger.retract("t") == (A,)

    def test_the_same_server_twice_is_one_delete(self) -> None:
        ledger = RetractionLedger()
        for _ in range(3):
            ledger.begin("t", A)
            ledger.finish("t", A, reached=True)
        assert ledger.retract("t") == (A,)

    def test_the_same_url_with_another_key_is_another_server(self) -> None:
        other = Target(A.url, "OTHER-KEY")
        ledger = RetractionLedger()
        for target in (A, other):
            ledger.begin("t", target)
            ledger.finish("t", target, reached=True)
        assert ledger.retract("t") == (A, other)

    def test_a_return_without_a_start_changes_nothing(self) -> None:
        ledger = RetractionLedger()
        assert ledger.finish("unknown", A, reached=True) == ()
        assert ledger.retract("unknown") == ()

    def test_too_many_returns_do_not_leave_a_task_in_flight_for_good(self) -> None:
        """The count of pushes in flight never goes below zero (below zero it would count as busy)."""
        ledger = RetractionLedger()
        ledger.begin("t", A)
        ledger.finish("t", A, reached=True)
        ledger.finish("t", A, reached=True)
        assert ledger.retract("t") == (A,)

    def test_tasks_are_independent(self) -> None:
        ledger = RetractionLedger()
        ledger.begin("one", A)
        ledger.finish("one", A, reached=True)
        ledger.begin("two", B)
        ledger.finish("two", B, reached=True)
        assert ledger.retract("one") == (A,)
        assert ledger.begin("two", B) is True
        assert ledger.finish("two", B, reached=True) == ()
        assert ledger.retract("two") == (B,)

    def test_a_target_has_no_key_in_its_repr(self) -> None:
        """A target is logged by accident sooner or later; the device key is a credential."""
        assert "KEY-A" not in repr(A)
        assert "a.test" in repr(A)

    # ------------------------------------------------------------------ bounds
    def test_the_ledger_keeps_the_newest_tasks_only(self) -> None:
        ledger = RetractionLedger()
        for n in range(SENT_MAX + 5):
            ledger.begin(f"t{n}", A)
            ledger.finish(f"t{n}", A, reached=True)
        assert [ledger.retract(f"t{n}") for n in range(5)] == [()] * 5
        assert ledger.retract("t5") == (A,)
        assert ledger.retract(f"t{SENT_MAX + 4}") == (A,)

    def test_a_task_that_is_used_again_is_kept_over_older_ones(self) -> None:
        ledger = RetractionLedger()
        for n in range(SENT_MAX):
            ledger.begin(f"t{n}", A)
            ledger.finish(f"t{n}", A, reached=True)
        ledger.begin("t0", A)  # t0 is the oldest, and now the newest
        ledger.finish("t0", A, reached=True)
        ledger.begin("new", A)
        ledger.finish("new", A, reached=True)
        assert ledger.retract("t0") == (A,)
        assert ledger.retract("t1") == ()
        assert ledger.retract("t2") == (A,)

    def test_the_memory_of_ended_tasks_has_a_size(self) -> None:
        ledger = RetractionLedger()
        for n in range(ENDED_MAX + 5):
            ledger.retract(f"e{n}")
        assert [ledger.begin(f"e{n}", A) for n in range(5)] == [True] * 5
        assert ledger.begin(f"e{ENDED_MAX + 4}", A) is False
        assert ledger.begin("e5", A) is False

    def test_the_memory_of_ended_tasks_has_a_time(self) -> None:
        clock = Clock()
        ledger = RetractionLedger(clock)
        ledger.retract("t")
        clock.now += ENDED_TTL_S - 0.001
        assert ledger.begin("t", A) is False
        clock.now += 0.001  # the memory is ENDED_TTL_S old now
        assert ledger.begin("t", A) is True

    def test_a_second_end_makes_the_memory_new_again(self) -> None:
        clock = Clock()
        ledger = RetractionLedger(clock)
        ledger.retract("t")
        clock.now += ENDED_TTL_S - 100
        ledger.retract("t")
        clock.now += (
            200  # 200 s after the last end, more than ENDED_TTL_S after the first
        )
        assert ledger.begin("t", A) is False

    def test_the_old_memory_goes_even_when_nothing_ends(self) -> None:
        clock = Clock()
        ledger = RetractionLedger(clock)
        ledger.retract("old")
        clock.now += ENDED_TTL_S + 1
        assert ledger.begin("another", A) is True
        assert ledger.begin("old", A) is True

    def test_the_limits_are_what_the_module_says(self) -> None:
        assert (SENT_MAX, ENDED_MAX, ENDED_TTL_S) == (256, 512, 600.0)

    def test_the_memory_of_ended_tasks_is_dropped_in_the_order_of_the_ends(
        self,
    ) -> None:
        """Old memories go from the front, so an end that is repeated has to move to the back."""
        clock = Clock()
        ledger = RetractionLedger(clock)
        ledger.retract("a")
        clock.now += 10
        ledger.retract("b")
        clock.now += 10
        ledger.retract("a")  # the newest end now
        clock.now += ENDED_TTL_S - 5  # b is 5 s past the memory, a is 5 s inside it
        assert ledger.begin("b", A) is True
        assert ledger.begin("a", A) is False

    def test_the_ledger_never_holds_more_than_its_bounds(self) -> None:
        ledger = RetractionLedger()
        for n in range(ENDED_MAX + 50):
            ledger.retract(f"e{n}")
        assert len(ledger._ended) == ENDED_MAX
        for n in range(SENT_MAX + 50):
            ledger.begin(f"s{n}", A)
        assert len(ledger._sent) == SENT_MAX

    def test_the_memory_outlasts_the_longest_retry_schedule(self) -> None:
        """After the end, a push still in flight can fail and be tried again: that attempt begins at most
        one attempt (``bark_timeout`` + 5 s, the wait of the manager) plus one retry delay (and its
        jitter) later, and the memory has to still be there."""
        notification: Any = SECTION_MODELS["notification"]
        longest_attempt = notification(bark_timeout=10**9).bark_timeout + 5
        longest_delay = notification(retry_delay=10**9).retry_delay * (
            1 + notification_manager_module._RETRY_DELAY_JITTER_RATIO
        )
        assert longest_attempt + longest_delay == 305 + 90
        assert longest_attempt + longest_delay < ENDED_TTL_S

    def test_threads_cannot_make_it_delete_twice_or_lose_the_delete(self) -> None:
        """Many pushes (a retry overlapping a push) on many tasks, and the end at any moment."""
        ledger = RetractionLedger()
        tasks = [f"stress-{n}" for n in range(60)]
        handed: dict[str, int] = dict.fromkeys(tasks, 0)
        started: dict[str, int] = dict.fromkeys(tasks, 0)
        guard = threading.Lock()
        start = threading.Barrier(len(tasks) * 3 + 1)

        def push(task: str) -> None:
            start.wait()
            if ledger.begin(task, A):
                with guard:
                    started[task] += 1
                time.sleep(0)
                owed = ledger.finish(task, A, reached=True)
                with guard:
                    handed[task] += len(owed)

        def end(task: str) -> None:
            start.wait()
            time.sleep(0)
            owed = ledger.retract(task)
            with guard:
                handed[task] += len(owed)

        threads = [
            threading.Thread(target=push, args=(task,))
            for task in tasks
            for _ in (0, 1)
        ] + [threading.Thread(target=end, args=(task,)) for task in tasks]
        for thread in threads:
            thread.start()
        start.wait()
        for thread in threads:
            thread.join(30)
        assert not any(thread.is_alive() for thread in threads)
        for task in tasks:
            assert handed[task] == (1 if started[task] else 0), task


# --------------------------------------------------------------------------------------------------
# C. The provider
# --------------------------------------------------------------------------------------------------
class TestWhenAPushCarriesAnId:
    def test_with_the_setting_off_nothing_changes_and_nothing_is_kept(self) -> None:
        session = Session()
        provider = make_provider(session, bark_retract=False)
        assert provider.send(event("t1")) is True
        assert "id" not in session.calls[0].body
        assert provider.retract("t1") is False
        assert len(session.calls) == 1

    def test_a_config_without_the_setting_is_the_same_as_off(self) -> None:
        config = Config()
        del config.bark_retract
        provider = BarkNotificationProvider(config)
        provider.session.close()
        session = Session()
        provider.session = session
        assert provider.send(event("t1")) is True
        assert "id" not in session.calls[0].body

    def test_with_the_setting_on_the_push_has_the_id_and_nothing_else_changes(
        self,
    ) -> None:
        on, off = Session(), Session()
        assert make_provider(on, bark_retract=True).send(event("t1")) is True
        assert make_provider(off, bark_retract=False).send(event("t1")) is True
        body = dict(on.calls[0].body)
        assert body.pop("id") == "aiia-628b49d96dcde97a430dd4f597705899"
        assert body == off.calls[0].body

    @pytest.mark.parametrize(
        "task_id", [None, "", 5, 1.5, ["t1"], {"id": "t1"}, True], ids=repr
    )
    def test_an_event_without_a_string_task_id_has_no_id(self, task_id: Any) -> None:
        session = Session()
        provider = make_provider(session)
        assert provider.send(event(task_id)) is True
        assert "id" not in session.calls[0].body
        assert provider.retract(task_id if isinstance(task_id, str) else "x") is False

    @pytest.mark.parametrize("metadata", [None, [], {}], ids=repr)
    def test_an_event_without_usable_metadata_has_no_id(self, metadata: Any) -> None:
        session = Session()
        provider = make_provider(session)
        bad = NotificationEvent.model_construct(
            id="ev",
            title="T",
            message="M",
            trigger=NotificationTrigger.IMMEDIATE,
            types=[NotificationType.BARK],
            metadata=metadata,
        )
        assert provider.send(bad) is True
        assert "id" not in session.calls[0].body

    def test_the_test_button_never_gets_an_id_and_is_never_taken_back(self) -> None:
        """Its event has a ``task_id`` (the page invents one) and ``test = True``."""
        session = Session()
        provider = make_provider(session)
        assert provider.send(event("test-task-id", test=True)) is True
        assert "id" not in session.calls[0].body
        assert provider.retract("test-task-id") is False
        assert len(session.calls) == 1

    @pytest.mark.parametrize("flag", [1, "yes", "on", "true", 2.5])
    def test_the_flag_is_read_the_way_the_page_and_the_file_write_it(
        self, flag: Any
    ) -> None:
        session = Session()
        provider = make_provider(session, bark_retract=flag)
        provider.send(event("t1"))
        assert session.calls[0].body["id"] == push_id("t1")

    @pytest.mark.parametrize("flag", [0, "no", "off", "false", "", None, "maybe", []])
    def test_anything_that_is_not_on_is_off(self, flag: Any) -> None:
        session = Session()
        provider = make_provider(session, bark_retract=flag)
        provider.send(event("t1"))
        assert "id" not in session.calls[0].body

    def test_the_id_is_a_string_as_bark_requires(self) -> None:
        session = Session()
        make_provider(session).send(event("t1"))
        assert type(session.calls[0].body["id"]) is str

    def test_a_push_that_is_not_sent_is_not_recorded(self) -> None:
        """Bark disabled, no key, empty title: nothing left the machine, so there is nothing to delete."""
        session = Session()
        provider = make_provider(session, bark_device_key="")
        assert provider.send(event("t1")) is False
        assert session.calls == []
        provider.config.bark_device_key = "KEY"
        assert provider.retract("t1") is False
        assert session.calls == []


class TestTheDelete:
    def test_it_is_exact_and_goes_to_the_server_that_got_the_push(self) -> None:
        session = Session()
        provider = make_provider(session, bark_url="http://a.test/push")
        provider.send(event("t1"))
        assert provider.retract("t1") is True
        push, delete = session.calls
        assert delete.url == push.url == "http://a.test/push"
        assert delete.body == {
            "device_key": "DEVICEKEY123",
            "id": push.body["id"],
            "delete": "1",
        }
        assert type(delete.body["delete"]) is str
        assert delete.body["id"] == push_id("t1")

    def test_it_is_sent_once_however_often_the_task_ends(self) -> None:
        session = Session()
        provider = make_provider(session)
        provider.send(event("t1"))
        assert provider.retract("t1") is True
        assert provider.retract("t1") is False
        assert provider.retract("t1") is False
        assert len(session.deletes) == 1

    def test_it_is_never_sent_before_the_push(self) -> None:
        session = Session()
        provider = make_provider(session)
        provider.send(event("t1"))
        provider.retract("t1")
        assert [call.is_delete for call in session.calls] == [False, True]

    def test_a_task_that_ended_before_its_push_gets_no_push_at_all(self) -> None:
        """The push waits in the pool or in a retry timer; by then the question has an answer."""
        session = Session()
        provider = make_provider(session)
        assert provider.retract("t1") is False
        assert (
            provider.send(event("t1")) is True
        )  # handled, so the manager does not retry
        assert session.calls == []

    def test_a_task_that_ended_does_not_stop_the_pushes_of_other_tasks(self) -> None:
        session = Session()
        provider = make_provider(session)
        provider.retract("old")
        assert provider.send(event("new")) is True
        assert len(session.pushes) == 1

    def test_a_push_with_no_task_is_not_stopped_by_an_end(self) -> None:
        session = Session()
        provider = make_provider(session)
        provider.retract("t1")
        assert provider.send(event(None)) is True
        assert len(session.pushes) == 1

    def test_each_task_deletes_its_own_push(self) -> None:
        session = Session()
        provider = make_provider(session)
        provider.send(event("one"))
        provider.send(event("two"))
        provider.retract("two")
        provider.retract("one")
        assert [call.body["id"] for call in session.deletes] == [
            push_id("two"),
            push_id("one"),
        ]

    # ------------------------------------------------------------------ which results count as "may be there"
    @pytest.mark.parametrize(
        ("status", "deleted"),
        [
            (200, True),
            (201, True),
            (204, True),
            (299, True),
            (100, False),
            (301, False),
            (302, False),
            (399, False),
            (400, False),
            (401, False),
            (404, False),
            (413, False),
            (429, False),
            (499, False),
            (500, True),
            (502, True),
            (503, True),
            (504, True),
            (524, True),
        ],
    )
    def test_the_answer_decides_whether_a_delete_is_owed(
        self, status: int, deleted: bool
    ) -> None:
        """2xx arrived. 4xx / 3xx: the server (or the proxy) did not act on it. 5xx: a gateway timeout in
        front of bark-server may well have pushed, and a useless delete is cheaper than a stale push."""
        session = Session(Answer(status))
        provider = make_provider(session)
        provider.send(event("t1"))
        assert (provider.retract("t1") is True) == deleted
        assert len(session.deletes) == int(deleted)

    @pytest.mark.parametrize(
        "error",
        [
            httpx.ConnectError("refused"),
            httpx.ConnectTimeout("slow"),
            httpx.PoolTimeout("busy"),
            httpx.UnsupportedProtocol("ftp"),
            httpx.InvalidURL("bad"),
        ],
        ids=lambda error: type(error).__name__,
    )
    def test_a_push_that_never_left_is_not_deleted(self, error: Exception) -> None:
        session = Session(error)
        provider = make_provider(session)
        assert provider.send(event("t1")) is False
        assert provider.retract("t1") is False
        assert len(session.calls) == 1

    @pytest.mark.parametrize(
        "error",
        [
            httpx.ReadTimeout("no answer"),
            httpx.WriteTimeout("stuck"),
            httpx.ReadError("cut"),
            httpx.WriteError("cut"),
            httpx.RemoteProtocolError("closed in the middle"),
            httpx.TimeoutException("some timeout"),
            httpx.NetworkError("some network error"),
            RuntimeError("anything else"),
            OSError("socket"),
        ],
        ids=lambda error: type(error).__name__,
    )
    def test_a_push_whose_outcome_is_unknown_is_deleted(self, error: Exception) -> None:
        """The server may have taken it before the connection broke: delete, in case."""
        session = Session(error, Answer())
        provider = make_provider(session)
        assert provider.send(event("t1")) is False
        assert provider.retract("t1") is True
        assert len(session.deletes) == 1

    def test_a_push_that_failed_and_was_sent_again_is_deleted_once(self) -> None:
        """The manager retries a failed push; the retry (same id) replaces the first one on the phone."""
        session = Session(httpx.ReadTimeout("no answer"), Answer())
        provider = make_provider(session)
        assert provider.send(event("t1")) is False
        assert provider.send(event("t1")) is True
        assert [call.body.get("id") for call in session.pushes] == [push_id("t1")] * 2
        assert provider.retract("t1") is True
        assert len(session.deletes) == 1

    @pytest.mark.parametrize(
        ("status", "accepted"),
        [
            (200, True),
            (204, True),
            (299, True),
            (300, False),
            (404, False),
            (429, False),
            (500, False),
            (503, False),
        ],
    )
    def test_the_answer_to_the_delete_decides_its_result(
        self, status: int, accepted: bool
    ) -> None:
        session = Session(Answer(), Answer(status))
        provider = make_provider(session)
        provider.send(event("t1"))
        assert provider.retract("t1") is accepted

    def test_an_error_after_the_answer_does_not_hide_that_the_push_arrived(
        self, monkeypatch: pytest.MonkeyPatch
    ) -> None:
        session = Session()
        provider = make_provider(session)

        def broken(_event: Any, _response: Any) -> bool:
            raise httpx.ConnectError("odd")

        monkeypatch.setattr(provider, "_handle_response", broken)
        assert provider.send(event("t1")) is False
        assert provider.retract("t1") is True

    # ------------------------------------------------------------------ where it goes
    def test_a_server_changed_in_the_meantime_is_still_the_one_that_gets_the_delete(
        self,
    ) -> None:
        session = Session()
        provider = make_provider(
            session, bark_url="http://old.test/push", bark_device_key="OLD-KEY"
        )
        provider.send(event("t1"))
        provider.config.bark_url = "http://new.test/push"
        provider.config.bark_device_key = "NEW-KEY"
        assert provider.retract("t1") is True
        delete = session.deletes[0]
        assert delete.url == "http://old.test/push"
        assert delete.body["device_key"] == "OLD-KEY"

    def test_an_address_and_a_key_with_stray_whitespace_go_to_the_delete_the_way_they_went_with_the_push(
        self,
    ) -> None:
        """The push strips both (R823: an address copied from a chat ends with a space or a newline; a
        space makes ``POST /push%20`` and a newline makes httpx raise ``InvalidURL``). The delete has to
        reach the very same address with the very same key, and not the raw text of the settings."""
        session = Session()
        provider = make_provider(
            session, bark_url="  http://h.test/push\n", bark_device_key="  KEY-1 \t"
        )
        assert provider.send(event("t1")) is True
        assert provider.retract("t1") is True
        assert [call.url for call in session.calls] == [
            "http://h.test/push",
            "http://h.test/push",
        ]
        assert [call.body["device_key"] for call in session.calls] == ["KEY-1", "KEY-1"]

    def test_every_server_that_got_the_push_gets_a_delete(self) -> None:
        session = Session()
        provider = make_provider(session, bark_url="http://old.test/push")
        provider.send(event("t1"))
        provider.config.bark_url = "http://new.test/push"
        provider.send(event("t1"))
        assert provider.retract("t1") is True
        assert [call.url for call in session.deletes] == [
            "http://old.test/push",
            "http://new.test/push",
        ]

    def test_a_delete_that_fails_does_not_stop_the_next(self) -> None:
        """Every server is tried: not ``any`` over a generator, which stops at the first success."""
        session = Session(Answer(), Answer(), Answer(500), Answer())
        provider = make_provider(session, bark_url="http://old.test/push")
        provider.send(event("t1"))
        provider.config.bark_url = "http://new.test/push"
        provider.send(event("t1"))
        assert provider.retract("t1") is True  # the second one was accepted
        assert [call.url for call in session.deletes] == [
            "http://old.test/push",
            "http://new.test/push",
        ]

    def test_it_is_false_when_no_delete_was_accepted(self) -> None:
        session = Session(Answer(), Answer(), Answer(500), Answer(404))
        provider = make_provider(session, bark_url="http://old.test/push")
        provider.send(event("t1"))
        provider.config.bark_url = "http://new.test/push"
        provider.send(event("t1"))
        assert provider.retract("t1") is False
        assert len(session.deletes) == 2

    def test_a_push_the_server_refused_is_not_deleted(self) -> None:
        session = Session(Answer(400))
        provider = make_provider(session)
        provider.send(event("t1"))
        assert provider.retract("t1") is False
        assert session.deletes == []

    # ------------------------------------------------------------------ it never raises
    @pytest.mark.parametrize(
        "failure",
        [
            httpx.ConnectError("refused"),
            httpx.ReadTimeout("no answer"),
            RuntimeError("closed"),
            ValueError("odd"),
        ],
        ids=lambda error: type(error).__name__,
    )
    def test_a_delete_that_raises_is_logged_and_is_false(
        self, failure: Exception, logged: list[str]
    ) -> None:
        session = Session(Answer(), failure)
        provider = make_provider(session)
        provider.send(event("t1"))
        assert provider.retract("t1") is False
        assert any(type(failure).__name__ in message for message in logged)

    def test_the_log_does_not_show_the_device_key_or_an_apns_token(
        self, logged: list[str]
    ) -> None:
        secret = "0123456789abcdef0123456789abcdef"
        session = Session(
            Answer(),
            httpx.ConnectError(
                f"https://api.push.apple.com/3/device/{secret} {secret}"
            ),
        )
        provider = make_provider(session, bark_device_key=secret)
        provider.send(event("t1"))
        provider.retract("t1")
        assert logged
        assert secret not in "\n".join(logged)

    def test_a_rejected_delete_is_logged_with_the_status(
        self, logged: list[str]
    ) -> None:
        session = Session(Answer(), Answer(503))
        provider = make_provider(session)
        provider.send(event("t1"))
        assert provider.retract("t1") is False
        assert any("503" in message for message in logged)

    def test_a_closed_provider_does_not_raise(self) -> None:
        """The real client, closed: the call fails inside the provider, not in the caller."""
        provider = BarkNotificationProvider(Config())
        provider.session.close()
        provider._ledger.begin("t1", A)
        provider._ledger.finish("t1", A, reached=True)
        assert provider.retract("t1") is False

    # ------------------------------------------------------------------ the timeout of the request
    @pytest.mark.parametrize(
        ("limit", "expected"),
        [
            (None, 10),
            (2.5, 2.5),
            (0.5, 0.5),
            (0, 0.1),
            (-3, 0.1),
            (0.05, 0.1),
            (99, 10),
        ],
    )
    def test_the_request_waits_as_long_as_the_caller_allows_and_no_longer(
        self, limit: float | None, expected: float
    ) -> None:
        session = Session()
        provider = make_provider(session, bark_timeout=10)
        provider.send(event("t1"))
        provider.retract("t1", limit)
        assert session.deletes[0].timeout == expected

    def test_the_push_itself_keeps_the_timeout_of_the_setting(self) -> None:
        session = Session()
        provider = make_provider(session, bark_timeout=7)
        provider.send(event("t1"))
        provider.retract("t1")
        assert [call.timeout for call in session.calls] == [7, 7]

    def test_a_short_setting_is_not_made_longer_by_the_caller(self) -> None:
        session = Session()
        provider = make_provider(session, bark_timeout=1)
        provider.send(event("t1"))
        provider.retract("t1", 30)
        assert session.deletes[0].timeout == 1


class TestAnEndDuringThePush:
    def test_the_sender_deletes_after_its_own_push_returns(self) -> None:
        started, release = threading.Event(), threading.Event()

        def slow() -> Answer:
            started.set()
            assert release.wait(10)
            return Answer()

        session = Session(slow)
        provider = make_provider(session)
        sent: list[bool] = []
        sender = threading.Thread(
            target=lambda: sent.append(provider.send(event("t1"))), name="sender"
        )
        sender.start()
        assert started.wait(10)

        assert provider.retract("t1") is False  # recorded; nothing is sent from here
        assert len(session.calls) == 1

        release.set()
        sender.join(10)
        assert not sender.is_alive()
        assert sent == [True]
        assert [call.is_delete for call in session.calls] == [False, True]
        assert session.calls[1].thread == "sender"
        assert session.calls[1].body["id"] == session.calls[0].body["id"]

    def test_a_push_that_fails_during_the_end_is_not_followed_by_a_delete(self) -> None:
        started, release = threading.Event(), threading.Event()

        def slow() -> Answer:
            started.set()
            assert release.wait(10)
            return Answer(400)

        session = Session(slow)
        provider = make_provider(session)
        sender = threading.Thread(target=lambda: provider.send(event("t1")))
        sender.start()
        assert started.wait(10)
        provider.retract("t1")
        release.set()
        sender.join(10)
        assert len(session.calls) == 1

    def test_a_push_that_raises_during_the_end_is_followed_by_a_delete(self) -> None:
        started, release = threading.Event(), threading.Event()

        def slow() -> Any:
            started.set()
            assert release.wait(10)
            return httpx.ReadTimeout("no answer")

        session = Session(slow, Answer())
        provider = make_provider(session)
        sender = threading.Thread(target=lambda: provider.send(event("t1")))
        sender.start()
        assert started.wait(10)
        provider.retract("t1")
        release.set()
        sender.join(10)
        assert [call.is_delete for call in session.calls] == [False, True]

    def test_with_two_pushes_in_flight_there_is_one_delete_after_both(self) -> None:
        gates = [threading.Event(), threading.Event()]
        inside = [threading.Event(), threading.Event()]

        def make_step(n: int) -> Any:
            def step() -> Answer:
                inside[n].set()
                assert gates[n].wait(10)
                return Answer()

            return step

        session = Session(make_step(0), make_step(1), Answer())
        provider = make_provider(session)
        first = threading.Thread(target=lambda: provider.send(event("t1")))
        first.start()
        assert inside[0].wait(10)
        second = threading.Thread(target=lambda: provider.send(event("t1")))
        second.start()
        assert inside[1].wait(10)

        provider.retract("t1")
        gates[1].set()
        second.join(10)
        assert session.deletes == []  # the first push is still in flight
        gates[0].set()
        first.join(10)

        assert len(session.pushes) == 2
        assert len(session.deletes) == 1
        assert session.calls[-1].is_delete

    def test_the_delete_goes_to_the_server_the_push_in_flight_was_sent_to(self) -> None:
        started, release = threading.Event(), threading.Event()

        def slow() -> Answer:
            started.set()
            assert release.wait(10)
            return Answer()

        session = Session(slow)
        provider = make_provider(session, bark_url="http://old.test/push")
        sender = threading.Thread(target=lambda: provider.send(event("t1")))
        sender.start()
        assert started.wait(10)
        provider.config.bark_url = "http://new.test/push"
        provider.retract("t1")
        release.set()
        sender.join(10)
        assert session.deletes[0].url == "http://old.test/push"


class TestTheIdCountsInTheSizeOfThePush:
    def prompt_push(self, retract: bool, prompt: str) -> dict[str, Any]:
        session = Session()
        provider = make_provider(session, bark_markdown=True, bark_retract=retract)
        provider.send(event("t1", **{BARK_FULL_MESSAGE_KEY: prompt}))
        return session.calls[0].body

    @pytest.mark.parametrize(
        "prompt", ["<" * 2000, "&" * 1500 + "a" * 1500, "->" * 1200]
    )
    def test_the_id_fits_inside_the_budget_and_inside_apns(self, prompt: str) -> None:
        """A prompt of ``<`` makes every character six bytes: the cut leaves room for the id only if the id
        is in the body before it is made (a push one byte over 4096 is refused and never shown)."""
        body = self.prompt_push(True, prompt)
        assert body["id"] == push_id("t1")
        assert budget_size(body) <= BARK_PAYLOAD_BUDGET
        assert apns_payload_size(body) <= 4096

    def test_the_markdown_gives_way_to_the_id_not_the_other_way_round(self) -> None:
        with_id = self.prompt_push(True, "<" * 2000)
        without = self.prompt_push(False, "<" * 2000)
        # the id is 45 bytes of JSON, a ``<`` is 6: the cut moves by seven or eight characters
        assert 1 <= len(without["markdown"]) - len(with_id["markdown"]) <= 9
        assert len(with_id["markdown"]) > 0


class Blocking:
    """A step for ``Session``: the sender's thread waits in it until the test lets it go."""

    def __init__(self) -> None:
        self.entered = threading.Event()
        self.release = threading.Event()

    def __call__(self) -> Answer:
        self.entered.set()
        assert self.release.wait(20)
        return Answer()


class TestTheBackgroundRetraction:
    """``retract_in_background`` and ``wait_for_retractions``: the delete on a thread of its own.

    The notification pool is not the place for it: its workers are not daemon threads, so the
    interpreter waits at exit for every request of theirs, and a Bark server that does not answer made
    the exit of a real MCP process wait one whole ``bark_timeout`` (5.2 s with a timeout of 5, seen
    with a real stdio server; the budget of the exit path is 1.5 s).
    """

    @staticmethod
    def started(provider: BarkNotificationProvider, session: Session) -> Blocking:
        hold = Blocking()
        session._script.extend(
            [Answer(), hold]
        )  # the push is answered, the delete waits
        provider.send(event("t1"))
        return hold

    def test_it_returns_at_once_and_the_delete_goes_out_on_a_thread_of_its_own(
        self,
    ) -> None:
        session = Session()
        provider = make_provider(session)
        hold = self.started(provider, session)
        try:
            began = time.monotonic()
            provider.retract_in_background("t1")
            assert time.monotonic() - began < 2
            assert hold.entered.wait(10)
            assert [call.thread for call in session.deletes] == ["BarkRetract"]
        finally:
            hold.release.set()
        assert provider.wait_for_retractions(10) is True
        assert len(session.deletes) == 1

    def test_the_delete_is_the_same_as_the_direct_one(self) -> None:
        direct, background = Session(), Session()
        for session, way in ((direct, "direct"), (background, "background")):
            provider = make_provider(session)
            provider.send(event("t1"))
            if way == "direct":
                provider.retract("t1")
            else:
                provider.retract_in_background("t1")
                assert provider.wait_for_retractions(10) is True
        assert background.deletes[0].body == direct.deletes[0].body
        assert background.deletes[0].url == direct.deletes[0].url

    def test_the_thread_is_a_daemon_and_is_registered_while_it_runs(self) -> None:
        session = Session()
        provider = make_provider(session)
        hold = self.started(provider, session)
        try:
            provider.retract_in_background("t1")
            assert hold.entered.wait(10)
            with provider._retractions_lock:
                running = list(provider._retractions)
            assert [(t.name, t.daemon, t.is_alive()) for t in running] == [
                ("BarkRetract", True, True)
            ]
        finally:
            hold.release.set()
        assert provider.wait_for_retractions(10) is True
        assert provider._retractions == set()

    def test_the_wait_has_nothing_to_wait_for_without_a_retraction(self) -> None:
        provider = make_provider(Session())
        began = time.monotonic()
        assert provider.wait_for_retractions(30) is True
        assert provider.wait_for_retractions(0) is True
        assert time.monotonic() - began < 2

    def test_the_wait_waits_for_a_slow_delete_and_then_says_so(self) -> None:
        session = Session()
        provider = make_provider(session)
        hold = self.started(provider, session)
        provider.retract_in_background("t1")
        assert hold.entered.wait(10)
        timer = threading.Timer(0.3, hold.release.set)
        timer.start()
        try:
            began = time.monotonic()
            assert provider.wait_for_retractions(20) is True
            took = time.monotonic() - began
        finally:
            timer.cancel()
            hold.release.set()
        assert 0.2 <= took < 10
        assert len(session.deletes) == 1

    def test_the_wait_gives_up_when_the_time_is_up(self) -> None:
        session = Session()
        provider = make_provider(session)
        hold = self.started(provider, session)
        try:
            provider.retract_in_background("t1")
            assert hold.entered.wait(10)
            began = time.monotonic()
            assert provider.wait_for_retractions(0.3) is False
            took = time.monotonic() - began
            assert 0.25 <= took < 5
        finally:
            hold.release.set()

    def test_a_thread_that_was_given_up_is_not_waited_for_a_second_time(self) -> None:
        """The exit path runs more than once (the hook of ``cleanup_all``, then ``atexit``); a wait that
        started over each time would multiply the budget (3.2 s for 1.5 s, seen with a real server)."""
        session = Session()
        provider = make_provider(session)
        hold = self.started(provider, session)
        try:
            provider.retract_in_background("t1")
            assert hold.entered.wait(10)
            assert provider.wait_for_retractions(0.2) is False
            began = time.monotonic()
            assert provider.wait_for_retractions(30) is True  # that thread had its time
            assert time.monotonic() - began < 2
            assert not hold.release.is_set()  # it is still stuck in the request
        finally:
            hold.release.set()
        assert provider._retractions == set()

    @pytest.mark.parametrize("seconds", [0, 0.0, -1, -30.5])
    def test_a_wait_of_nothing_or_less_gives_up_at_once(self, seconds: float) -> None:
        session = Session()
        provider = make_provider(session)
        hold = self.started(provider, session)
        try:
            provider.retract_in_background("t1")
            assert hold.entered.wait(10)
            began = time.monotonic()
            assert provider.wait_for_retractions(seconds) is False
            assert time.monotonic() - began < 2
        finally:
            hold.release.set()

    def test_a_thread_started_during_the_wait_is_waited_for_too(self) -> None:
        session = Session()
        provider = make_provider(session)
        first, second = Blocking(), Blocking()
        session._script.extend([Answer(), Answer(), first, second])
        provider.send(event("t1"))
        provider.send(event("t2"))
        provider.retract_in_background("t1")
        assert first.entered.wait(10)
        outcome: list[bool] = []
        waiter = threading.Thread(
            target=lambda: outcome.append(provider.wait_for_retractions(30))
        )
        waiter.start()
        try:
            time.sleep(0.1)
            provider.retract_in_background("t2")  # started while the wait is going on
            assert second.entered.wait(10)
            first.release.set()  # the first one is done; the wait must go on for the second
            time.sleep(0.3)
            assert waiter.is_alive() and outcome == []
            second.release.set()
            waiter.join(10)
            assert outcome == [True]
        finally:
            first.release.set()
            second.release.set()
            waiter.join(10)
        assert len(session.deletes) == 2

    def test_retractions_of_different_tasks_do_not_wait_for_each_other(self) -> None:
        session = Session()
        provider = make_provider(session)
        first, second = Blocking(), Blocking()
        session._script.extend([Answer(), Answer(), first, second])
        provider.send(event("t1"))
        provider.send(event("t2"))
        try:
            provider.retract_in_background("t1")
            provider.retract_in_background("t2")
            assert first.entered.wait(10) and second.entered.wait(
                10
            )  # both in flight at once
        finally:
            first.release.set()
            second.release.set()
        assert provider.wait_for_retractions(10) is True
        assert len(session.deletes) == 2

    def test_a_thread_that_cannot_start_leaves_nothing_behind(
        self, monkeypatch: pytest.MonkeyPatch
    ) -> None:
        class Refusing:
            def __init__(self, *_args: Any, **_kwargs: Any) -> None:
                return None

            def start(self) -> None:
                raise RuntimeError("can't start new thread")

        provider = make_provider(Session())
        monkeypatch.setattr(
            notification_providers_module,
            "threading",
            SimpleNamespace(
                Thread=Refusing,
                Lock=threading.Lock,
                current_thread=threading.current_thread,
            ),
        )
        with pytest.raises(RuntimeError, match="can't start"):
            provider.retract_in_background("t1")
        assert provider._retractions == set()

    def test_the_registration_never_comes_after_the_end_of_the_thread(
        self, monkeypatch: pytest.MonkeyPatch
    ) -> None:
        """A thread that is done before it is registered would stay in the set for ever; the wait would
        never see an empty set. The thread's last act takes the lock the registration holds."""

        class SlowStart(threading.Thread):
            def start(self) -> None:
                super().start()
                time.sleep(
                    0.1
                )  # the thread has all the time to finish before ``start`` returns

        provider = make_provider(Session())
        monkeypatch.setattr(
            notification_providers_module,
            "threading",
            SimpleNamespace(
                Thread=SlowStart,
                Lock=threading.Lock,
                current_thread=threading.current_thread,
            ),
        )
        provider.retract_in_background("never-pushed")
        assert provider.wait_for_retractions(10) is True
        assert provider._retractions == set()

    def test_the_thread_never_raises_and_clears_its_registration(
        self, monkeypatch: pytest.MonkeyPatch, logged: list[str]
    ) -> None:
        provider = make_provider(Session())

        def broken(task_id: str, timeout: float | None = None) -> bool:
            raise ValueError("broken retraction")

        monkeypatch.setattr(provider, "retract", broken)
        provider.retract_in_background("t1")
        assert provider.wait_for_retractions(10) is True
        assert provider._retractions == set()
        assert any("broken retraction" in message for message in logged)

    def test_many_quick_retractions_leave_nothing_registered(self) -> None:
        provider = make_provider(Session())
        for index in range(100):
            provider.retract_in_background(f"never-pushed-{index}")
        assert provider.wait_for_retractions(20) is True
        assert provider._retractions == set()


# --------------------------------------------------------------------------------------------------
# D. The manager
# --------------------------------------------------------------------------------------------------
class Recorder:
    """A Bark channel that records what the manager asks of it."""

    def __init__(self) -> None:
        self.calls: list[tuple[str, str, float | None, str]] = []
        self.waited: list[float] = []
        self.wait_result = True
        self.closed = False

    def retract(self, task_id: str, timeout: float | None = None) -> bool:
        self.calls.append(("inline", task_id, timeout, threading.current_thread().name))
        return True

    def retract_in_background(self, task_id: str) -> None:
        self.calls.append(
            ("background", task_id, None, threading.current_thread().name)
        )

    def wait_for_retractions(self, timeout: float) -> bool:
        self.waited.append(timeout)
        return self.wait_result

    def close(self) -> None:
        self.closed = True


def manager_with(provider: Any | None) -> NotificationManager:
    manager = NotificationManager._create_test_instance()
    manager._executor = ThreadPoolExecutor(max_workers=2, thread_name_prefix="R1096")
    if provider is not None:
        manager.register_provider(NotificationType.BARK, provider)
    return manager


class TestTheManager:
    def test_without_a_timeout_the_channel_is_asked_to_retract_in_the_background(
        self,
    ) -> None:
        """The channel starts its own thread; the manager only asks, in the caller's thread, and returns."""
        provider = Recorder()
        manager = manager_with(provider)
        try:
            manager.retract_task("t1")
        finally:
            manager.shutdown(wait=True)
        assert provider.calls == [
            ("background", "t1", None, threading.current_thread().name)
        ]

    def test_with_a_timeout_it_is_done_in_the_calling_thread_before_it_returns(
        self,
    ) -> None:
        provider = Recorder()
        manager = manager_with(provider)
        try:
            manager.retract_task("t1", 1.5)
            assert provider.calls == [
                ("inline", "t1", 1.5, threading.current_thread().name)
            ]
        finally:
            manager.shutdown(wait=True)

    def test_a_timeout_of_zero_is_a_timeout_too(self) -> None:
        provider = Recorder()
        manager = manager_with(provider)
        try:
            manager.retract_task("t1", 0)
            assert provider.calls == [
                ("inline", "t1", 0, threading.current_thread().name)
            ]
        finally:
            manager.shutdown(wait=True)

    def test_inline_it_needs_neither_a_pool_nor_a_new_thread(self) -> None:
        """At process exit the pool refuses work and no thread can be started."""
        provider = Recorder()
        manager = manager_with(provider)
        manager._executor.shutdown(wait=True)
        manager.retract_task("t1", 1.0)
        assert provider.calls[0][:3] == ("inline", "t1", 1.0)

    def test_without_a_bark_channel_nothing_happens_and_nothing_is_said(
        self, logged: list[str]
    ) -> None:
        """Silence is part of it: the debug line about a thread that cannot start would be a lie here."""
        manager = manager_with(None)
        try:
            logged.clear()
            manager.retract_task("t1")
            manager.retract_task("t1", 1.0)
            assert logged == []
        finally:
            manager.shutdown(wait=True)

    def test_a_channel_that_cannot_retract_is_left_alone_and_nothing_is_said(
        self, logged: list[str]
    ) -> None:
        class Other:
            def close(self) -> None:
                return None

        manager = manager_with(Other())
        try:
            logged.clear()
            manager.retract_task("t1")
            manager.retract_task("t1", 1.0)
            assert logged == []
        finally:
            manager.shutdown(wait=True)

    def test_after_the_shutdown_it_does_nothing_and_does_not_raise(self) -> None:
        provider = Recorder()
        manager = manager_with(provider)
        manager.shutdown(wait=True)
        manager.retract_task("t1")
        manager.retract_task("t1", 1.0)
        time.sleep(0.05)
        assert provider.calls == []

    def test_the_flag_of_the_shutdown_stops_the_background_way_before_the_channel_is_gone(
        self,
    ) -> None:
        """The shutdown sets the flag first and closes the channels last: in between nothing new starts."""
        provider = Recorder()
        manager = manager_with(provider)
        try:
            manager._shutdown_called = True
            manager.retract_task("t1")
        finally:
            manager._shutdown_called = False
            manager.shutdown(wait=True)
        assert provider.calls == []

    def test_a_thread_that_cannot_start_is_not_an_error(
        self, logged: list[str]
    ) -> None:
        class Refusing(Recorder):
            def retract_in_background(self, task_id: str) -> None:
                raise RuntimeError("can't start new thread")

        manager = manager_with(Refusing())
        try:
            logged.clear()
            manager.retract_task("t1")
        finally:
            manager.shutdown(wait=True)
        assert any("can't start new thread" in message for message in logged)

    def test_a_thread_that_cannot_start_is_not_a_warning(
        self, monkeypatch: pytest.MonkeyPatch
    ) -> None:
        """The interpreter that is going down refuses new threads: that is expected and no news, while any
        other failure of the channel is a warning (next test)."""
        warnings: list[str] = []
        monkeypatch.setattr(
            notification_manager_module.logger,
            "warning",
            lambda message, *_args, **_kwargs: warnings.append(str(message)),
        )

        class Refusing(Recorder):
            def retract_in_background(self, task_id: str) -> None:
                raise RuntimeError("can't create new thread at interpreter shutdown")

        manager = manager_with(Refusing())
        try:
            manager.retract_task("t1")
        finally:
            manager.shutdown(wait=True)
        assert warnings == []

    @pytest.mark.parametrize("error", [ValueError, KeyError, OSError])
    def test_a_channel_that_fails_in_another_way_is_a_warning_and_not_an_error(
        self, monkeypatch: pytest.MonkeyPatch, error: type[Exception]
    ) -> None:
        warnings: list[str] = []
        monkeypatch.setattr(
            notification_manager_module.logger,
            "warning",
            lambda message, *_args, **_kwargs: warnings.append(str(message)),
        )

        class Failing(Recorder):
            def retract_in_background(self, task_id: str) -> None:
                raise error("channel trouble")

        manager = manager_with(Failing())
        try:
            manager.retract_task("t1")
        finally:
            manager.shutdown(wait=True)
        assert any("channel trouble" in message for message in warnings)

    @pytest.mark.parametrize("error", [ValueError, KeyError, OSError])
    def test_a_channel_that_fails_in_another_way_is_not_an_error_either(
        self, logged: list[str], error: type[Exception]
    ) -> None:
        class Failing(Recorder):
            def retract_in_background(self, task_id: str) -> None:
                raise error("channel trouble")

        manager = manager_with(Failing())
        try:
            manager.retract_task("t1")
        finally:
            manager.shutdown(wait=True)
        assert any("channel trouble" in message for message in logged)

    @pytest.mark.parametrize("error", [RuntimeError, ValueError, KeyError, OSError])
    def test_inline_a_channel_that_raises_does_not_raise_out_of_the_manager(
        self, logged: list[str], error: type[Exception]
    ) -> None:
        """Any exception, not only the ``RuntimeError`` of a thread that cannot start (a branch of its own)."""

        class Broken(Recorder):
            def retract(self, task_id: str, timeout: float | None = None) -> bool:
                raise error("broken inline")

        manager = manager_with(Broken())
        try:
            manager.retract_task("t1", 1.0)
        finally:
            manager.shutdown(wait=True)
        assert any("broken inline" in message for message in logged)

    def test_the_provider_only_exists_while_bark_is_on(self) -> None:
        """Turning Bark off closes the channel and its ledger: later ends find nothing to do."""
        provider = Recorder()
        manager = manager_with(provider)
        manager.config.bark_enabled = False
        manager._update_bark_provider()
        try:
            manager.retract_task("t1", 1.0)
            manager.retract_task("t1")
        finally:
            manager.shutdown(wait=True)
        assert provider.calls == []

    def test_the_real_channel_registered_in_a_manager_retracts(self) -> None:
        session = Session()
        provider = make_provider(session)
        manager = manager_with(provider)
        try:
            provider.send(event("t1"))
            manager.retract_task("t1", 1.0)
        finally:
            manager.shutdown(wait=True)
        assert len(session.deletes) == 1
        assert session.deletes[0].timeout == 1.0

    def test_the_real_channel_retracts_on_a_thread_of_its_own_and_the_caller_is_not_held(
        self,
    ) -> None:
        session = Session()
        provider = make_provider(session)
        hold = Blocking()
        session._script.extend([Answer(), hold])
        manager = manager_with(provider)
        try:
            provider.send(event("t1"))
            began = time.monotonic()
            manager.retract_task("t1")
            assert (
                time.monotonic() - began < 2
            )  # the delete is stuck, the caller is not
            assert hold.entered.wait(10)
            assert session.deletes[0].thread == "BarkRetract"
        finally:
            hold.release.set()
        assert manager.wait_for_retractions(10) is True
        manager.shutdown(wait=True)
        assert len(session.deletes) == 1

    def test_the_wait_is_handed_to_the_channel(self) -> None:
        provider = Recorder()
        manager = manager_with(provider)
        try:
            assert manager.wait_for_retractions(2.5) is True
            provider.wait_result = False
            assert manager.wait_for_retractions(0.5) is False
        finally:
            manager.shutdown(wait=True)
        assert provider.waited == [2.5, 0.5]

    def test_the_wait_has_nothing_to_wait_for_without_a_channel_that_can(self) -> None:
        class Other:
            def close(self) -> None:
                return None

        for channel in (None, Other()):
            manager = manager_with(channel)
            try:
                assert manager.wait_for_retractions(5) is True
            finally:
                manager.shutdown(wait=True)

    def test_a_channel_that_raises_in_the_wait_is_not_an_error(
        self, logged: list[str]
    ) -> None:
        class Broken(Recorder):
            def wait_for_retractions(self, timeout: float) -> bool:
                raise ValueError("broken wait")

        manager = manager_with(Broken())
        try:
            assert manager.wait_for_retractions(1) is False
        finally:
            manager.shutdown(wait=True)
        assert any("broken wait" in message for message in logged)


# --------------------------------------------------------------------------------------------------
# E. The MCP server
# --------------------------------------------------------------------------------------------------
class TestTheServerHelper:
    def test_it_hands_the_task_to_the_manager(
        self, monkeypatch: pytest.MonkeyPatch
    ) -> None:
        manager = MagicMock()
        monkeypatch.setattr(server, "notification_manager", manager)
        monkeypatch.setattr(server, "NOTIFICATION_AVAILABLE", True)
        server._retract_bark_push("t1")
        manager.retract_task.assert_called_once_with("t1", None)

    def test_the_timeout_is_passed_on(self, monkeypatch: pytest.MonkeyPatch) -> None:
        manager = MagicMock()
        monkeypatch.setattr(server, "notification_manager", manager)
        monkeypatch.setattr(server, "NOTIFICATION_AVAILABLE", True)
        server._retract_bark_push("t1", 1.25)
        manager.retract_task.assert_called_once_with("t1", 1.25)

    def test_without_the_notification_module_nothing_happens(
        self, monkeypatch: pytest.MonkeyPatch
    ) -> None:
        manager = MagicMock()
        monkeypatch.setattr(server, "notification_manager", manager)
        monkeypatch.setattr(server, "NOTIFICATION_AVAILABLE", False)
        server._retract_bark_push("t1")
        manager.retract_task.assert_not_called()

    def test_an_error_does_not_reach_the_caller(
        self, monkeypatch: pytest.MonkeyPatch
    ) -> None:
        manager = MagicMock()
        manager.retract_task.side_effect = RuntimeError("manager is broken")
        monkeypatch.setattr(server, "notification_manager", manager)
        monkeypatch.setattr(server, "NOTIFICATION_AVAILABLE", True)
        server._retract_bark_push("t1")

    def test_the_wait_is_handed_to_the_manager_and_its_answer_comes_back(
        self, monkeypatch: pytest.MonkeyPatch
    ) -> None:
        manager = MagicMock()
        manager.wait_for_retractions.return_value = False
        monkeypatch.setattr(server, "notification_manager", manager)
        monkeypatch.setattr(server, "NOTIFICATION_AVAILABLE", True)
        assert server._wait_for_bark_retractions(0.75) is False
        manager.wait_for_retractions.assert_called_once_with(0.75)
        manager.wait_for_retractions.return_value = True
        assert server._wait_for_bark_retractions(0.5) is True

    def test_without_the_notification_module_there_is_nothing_to_wait_for(
        self, monkeypatch: pytest.MonkeyPatch
    ) -> None:
        manager = MagicMock()
        monkeypatch.setattr(server, "notification_manager", manager)
        monkeypatch.setattr(server, "NOTIFICATION_AVAILABLE", False)
        assert server._wait_for_bark_retractions(1.0) is True
        manager.wait_for_retractions.assert_not_called()

    def test_an_error_in_the_wait_does_not_reach_the_caller(
        self, monkeypatch: pytest.MonkeyPatch
    ) -> None:
        manager = MagicMock()
        manager.wait_for_retractions.side_effect = RuntimeError("manager is broken")
        monkeypatch.setattr(server, "notification_manager", manager)
        monkeypatch.setattr(server, "NOTIFICATION_AVAILABLE", True)
        assert server._wait_for_bark_retractions(1.0) is False


class WebUI:
    """A Web UI whose task stays pending until ``status`` says otherwise."""

    def __init__(self, *, status: str = "pending", http_status: int = 200) -> None:
        self.status = status
        self.http_status = http_status
        self.trace: list[str] = []
        self.polled = asyncio.Event()
        self.closed = asyncio.Event()
        self.client = MagicMock()
        self.client.get = AsyncMock(side_effect=self._get)
        self.client.post = AsyncMock(side_effect=self._post)
        self.client.stream = MagicMock(side_effect=RuntimeError("SSE blocked in test"))

    async def _get(self, *_args: Any, **_kwargs: Any) -> MagicMock:
        await asyncio.sleep(0)
        self.polled.set()
        response = MagicMock()
        response.status_code = self.http_status
        completed = self.status == "completed"
        response.json.return_value = {
            "success": True,
            "task": {
                "status": self.status,
                "result": {"interactive_feedback": "yes"} if completed else None,
            },
        }
        return response

    async def _post(self, url: str, **_kwargs: Any) -> MagicMock:
        await asyncio.sleep(0)
        self.trace.append("close")
        self.closed.set()
        return MagicMock(status_code=200)


def run_wait(
    monkeypatch: pytest.MonkeyPatch,
    web_ui: WebUI,
    scenario: Any,
    *,
    minimum: float = 1,
) -> list[tuple[str, float | None]]:
    """Run ``scenario(web_ui)`` with ``wait_for_task_completion`` pointed at ``web_ui``."""
    calls: list[tuple[str, float | None]] = []

    def record(task_id: str, timeout: float | None = None) -> None:
        calls.append((task_id, timeout))
        web_ui.trace.append("retract")

    monkeypatch.setattr(server, "_retract_bark_push", record)
    monkeypatch.setattr(
        "ai_intervention_agent.service_manager.get_web_ui_config",
        lambda: (WebUIConfig(host="127.0.0.1", port=18999), 120),
    )
    monkeypatch.setattr(
        "ai_intervention_agent.service_manager.get_async_client",
        lambda _config: web_ui.client,
    )
    monkeypatch.setattr("ai_intervention_agent.server_config.BACKEND_MIN", minimum)
    monkeypatch.setattr(server, "_FETCH_RETRY_BACKOFF_S", (0.0,))

    async def main() -> None:
        await scenario(web_ui)
        for _ in range(200):
            if not server._DETACHED_CLEANUPS:
                break
            await asyncio.sleep(0.01)

    asyncio.run(main())
    return calls


class TestTheWaitEndsTheTask:
    def test_an_answer(self, monkeypatch: pytest.MonkeyPatch) -> None:
        results: list[Any] = []

        async def scenario(web_ui: WebUI) -> None:
            results.append(await server.wait_for_task_completion("t-1", timeout=30))

        calls = run_wait(monkeypatch, WebUI(status="completed"), scenario)
        assert results == [{"interactive_feedback": "yes"}]
        assert calls == [("t-1", None)]

    def test_a_timeout(self, monkeypatch: pytest.MonkeyPatch) -> None:
        results: list[Any] = []

        async def scenario(web_ui: WebUI) -> None:
            # a fraction of a second: the wait takes any number, its annotation says ``int``
            short: Any = 0.3
            results.append(await server.wait_for_task_completion("t-1", timeout=short))

        calls = run_wait(monkeypatch, WebUI(), scenario, minimum=0.3)
        assert len(results) == 1 and "text" in results[0]
        assert calls == [("t-1", None)]

    def test_a_task_the_web_ui_no_longer_has(
        self, monkeypatch: pytest.MonkeyPatch
    ) -> None:
        results: list[Any] = []

        async def scenario(web_ui: WebUI) -> None:
            results.append(await server.wait_for_task_completion("t-1", timeout=30))

        calls = run_wait(monkeypatch, WebUI(http_status=404), scenario)
        assert len(results) == 1
        assert calls == [("t-1", None)]

    def test_a_cancel_by_the_mcp_runner_retracts_before_anything_is_awaited(
        self, monkeypatch: pytest.MonkeyPatch
    ) -> None:
        """Every ``await`` of a cancelled handler is cancelled again (anyio): the first statement of the
        clean-up is the only one that is sure to run, so the retraction is that statement."""
        outcome: list[str] = []

        async def scenario(web_ui: WebUI) -> None:
            async def handler() -> None:
                try:
                    await server.wait_for_task_completion("t-1", timeout=60)
                except asyncio.CancelledError:
                    outcome.append("cancelled")
                    raise

            async with anyio.create_task_group() as group:
                group.start_soon(handler)
                await asyncio.wait_for(web_ui.polled.wait(), 5)
                group.cancel_scope.cancel()
            await asyncio.wait_for(web_ui.closed.wait(), 5)

        web_ui = WebUI()
        calls = run_wait(monkeypatch, web_ui, scenario)
        assert outcome == ["cancelled"]
        assert calls == [("t-1", None)]
        assert web_ui.trace == ["retract", "close"]

    def test_a_cancel_of_the_task_retracts_too(
        self, monkeypatch: pytest.MonkeyPatch
    ) -> None:
        async def scenario(web_ui: WebUI) -> None:
            waiting = asyncio.ensure_future(
                server.wait_for_task_completion("t-1", timeout=60)
            )
            await asyncio.wait_for(web_ui.polled.wait(), 5)
            waiting.cancel()
            with pytest.raises(asyncio.CancelledError):
                await waiting

        calls = run_wait(monkeypatch, WebUI(), scenario)
        assert calls == [("t-1", None)]

    def test_the_wait_does_not_wait_for_bark(
        self, monkeypatch: pytest.MonkeyPatch
    ) -> None:
        """The real hook and a real Bark channel whose server sits on the delete: the answer is returned at once."""
        session = Session()
        provider = make_provider(session)
        hold = Blocking()
        session._script.extend([Answer(), hold])
        manager = manager_with(provider)
        monkeypatch.setattr(server, "notification_manager", manager)
        monkeypatch.setattr(server, "NOTIFICATION_AVAILABLE", True)
        took: list[float] = []

        async def scenario(web_ui: WebUI) -> None:
            began = time.monotonic()
            await server.wait_for_task_completion("t-1", timeout=30)
            took.append(time.monotonic() - began)

        try:
            provider.send(event("t-1"))
            _run_wait_with_the_real_hook(
                monkeypatch, WebUI(status="completed"), scenario
            )
            assert took and took[0] < 3
            assert hold.entered.wait(
                10
            )  # the delete is on its way, stuck at the server
        finally:
            hold.release.set()
        assert manager.wait_for_retractions(10) is True
        manager.shutdown(wait=True)
        assert len(session.deletes) == 1


def _run_wait_with_the_real_hook(
    monkeypatch: pytest.MonkeyPatch, web_ui: WebUI, scenario: Any
) -> None:
    monkeypatch.setattr(
        "ai_intervention_agent.service_manager.get_web_ui_config",
        lambda: (WebUIConfig(host="127.0.0.1", port=18999), 120),
    )
    monkeypatch.setattr(
        "ai_intervention_agent.service_manager.get_async_client",
        lambda _config: web_ui.client,
    )
    monkeypatch.setattr("ai_intervention_agent.server_config.BACKEND_MIN", 1)
    monkeypatch.setattr(server, "_FETCH_RETRY_BACKOFF_S", (0.0,))
    asyncio.run(scenario(web_ui))


class TestTheCancelWindowBeforeTheWait:
    @pytest.fixture
    def harness(self, monkeypatch: pytest.MonkeyPatch) -> _Harness:
        return _Harness(monkeypatch)

    @staticmethod
    def watch(
        monkeypatch: pytest.MonkeyPatch, client: _Client
    ) -> list[tuple[str, float | None]]:
        calls: list[tuple[str, float | None]] = []

        def record(task_id: str, timeout: float | None = None) -> None:
            calls.append((task_id, timeout))
            client.posts.append("retract")

        monkeypatch.setattr(server, "_retract_bark_push", record)
        return calls

    def test_a_cancel_while_the_push_is_in_flight_retracts_before_it_closes(
        self, harness: _Harness, monkeypatch: pytest.MonkeyPatch
    ) -> None:
        client = harness.client
        calls = self.watch(monkeypatch, client)
        started, release = threading.Event(), threading.Event()

        def stuck(**_kwargs: Any) -> str:
            started.set()
            release.wait(timeout=10)
            return "event-1"

        harness.notifier.send_notification.side_effect = stuck

        async def armed() -> None:
            for _ in range(500):
                if started.is_set():
                    return
                await asyncio.sleep(0.01)
            raise AssertionError("the notification never started")

        outcome = asyncio.run(
            _cancel_like_the_mcp_runner(harness, client, armed=armed, release=release)
        )
        assert outcome == ["cancelled"]
        assert calls == [(TASK_ID, None)]
        assert client.posts == [TASKS_URL, "retract", CLOSE_URL]

    def test_a_cancel_while_the_task_is_being_created_retracts_too(
        self, harness: _Harness, monkeypatch: pytest.MonkeyPatch
    ) -> None:
        """No push was sent yet, but one may be queued by the time the cancel is seen: the end is
        recorded, and a push that comes after it is not sent."""
        client = _Client(hold_task_post=True)
        harness.use_client(client)
        calls = self.watch(monkeypatch, client)

        async def armed() -> None:
            await asyncio.wait_for(client.task_post_started.wait(), 5)

        outcome = asyncio.run(_cancel_like_the_mcp_runner(harness, client, armed=armed))
        assert outcome == ["cancelled"]
        assert calls == [(TASK_ID, None)]
        assert client.posts == [TASKS_URL, "retract", CLOSE_URL]

    def test_a_call_that_reaches_the_wait_leaves_the_retraction_to_the_wait(
        self, harness: _Harness, monkeypatch: pytest.MonkeyPatch
    ) -> None:
        calls = self.watch(monkeypatch, harness.client)

        async def main() -> list[Any]:
            return await harness.call()

        result = asyncio.run(main())
        assert "the answer" in result[0].text
        assert harness.waited == [TASK_ID]
        assert (
            calls == []
        )  # ``wait_for_task_completion`` is replaced here: its own hook is E.1


class TestTheExit:
    @pytest.fixture(autouse=True)
    def exit_state(self, monkeypatch: pytest.MonkeyPatch) -> None:
        monkeypatch.setattr(server, "NOTIFICATION_AVAILABLE", True)
        monkeypatch.setattr(server, "_INFLIGHT_TASKS", {})

    @staticmethod
    def watch(monkeypatch: pytest.MonkeyPatch) -> list[tuple[str, float | None, str]]:
        calls: list[tuple[str, float | None, str]] = []

        def record(task_id: str, timeout: float | None = None) -> None:
            calls.append((task_id, timeout, threading.current_thread().name))

        monkeypatch.setattr(server, "_retract_bark_push", record)
        return calls

    def test_the_limits_are_what_the_module_says(self) -> None:
        assert server._SHUTDOWN_RETRACT_BUDGET_S == 1.5
        assert server._SHUTDOWN_RETRACT_REQUEST_TIMEOUT_S == 1.0

    def test_every_waiting_task_is_retracted_with_a_timeout(
        self, monkeypatch: pytest.MonkeyPatch
    ) -> None:
        monkeypatch.setattr(
            server,
            "_INFLIGHT_TASKS",
            {"a": "http://127.0.0.1:9", "b": "http://127.0.0.1:9"},
        )
        calls = self.watch(monkeypatch)
        server._close_inflight_tasks_sync()
        assert [(task, timeout) for task, timeout, _ in calls] == [
            ("a", server._SHUTDOWN_RETRACT_REQUEST_TIMEOUT_S),
            ("b", server._SHUTDOWN_RETRACT_REQUEST_TIMEOUT_S),
        ]

    def test_it_runs_in_a_daemon_thread_so_that_the_exit_cannot_hang_on_it(
        self, monkeypatch: pytest.MonkeyPatch
    ) -> None:
        monkeypatch.setattr(server, "_INFLIGHT_TASKS", {"a": "http://127.0.0.1:9"})
        calls = self.watch(monkeypatch)
        threads: list[threading.Thread] = []
        original = threading.Thread.start

        def start(self: threading.Thread) -> None:
            threads.append(self)
            original(self)

        monkeypatch.setattr(threading.Thread, "start", start)
        server._close_inflight_tasks_sync()
        assert calls[0][2] == "BarkRetractAtExit"
        assert [t.daemon for t in threads if t.name == "BarkRetractAtExit"] == [True]

    def test_a_channel_that_hangs_is_waited_for_one_budget_and_no_longer(
        self, monkeypatch: pytest.MonkeyPatch
    ) -> None:
        monkeypatch.setattr(server, "_INFLIGHT_TASKS", {"a": "http://127.0.0.1:9"})
        monkeypatch.setattr(server, "_SHUTDOWN_RETRACT_BUDGET_S", 0.3)
        release = threading.Event()
        entered = threading.Event()

        def hang(task_id: str, timeout: float | None = None) -> None:
            entered.set()
            release.wait(8)

        monkeypatch.setattr(server, "_retract_bark_push", hang)
        try:
            began = time.monotonic()
            server._close_inflight_tasks_sync()
            took = time.monotonic() - began
        finally:
            release.set()
        assert entered.is_set()
        assert 0.25 <= took < 5

    def test_a_quick_channel_does_not_cost_the_budget(
        self, monkeypatch: pytest.MonkeyPatch
    ) -> None:
        monkeypatch.setattr(server, "_INFLIGHT_TASKS", {"a": "http://127.0.0.1:9"})
        monkeypatch.setattr(server, "_SHUTDOWN_RETRACT_BUDGET_S", 30.0)
        self.watch(monkeypatch)
        began = time.monotonic()
        server._close_inflight_tasks_sync()
        assert time.monotonic() - began < 10

    def test_nothing_waiting_means_nothing_to_retract(
        self, monkeypatch: pytest.MonkeyPatch
    ) -> None:
        calls = self.watch(monkeypatch)
        server._close_inflight_tasks_sync()
        assert calls == []

    def test_without_the_notification_module_nothing_is_retracted(
        self, monkeypatch: pytest.MonkeyPatch
    ) -> None:
        monkeypatch.setattr(server, "_INFLIGHT_TASKS", {"a": "http://127.0.0.1:9"})
        monkeypatch.setattr(server, "NOTIFICATION_AVAILABLE", False)
        calls = self.watch(monkeypatch)
        server._close_inflight_tasks_sync()
        assert calls == []

    def test_a_thread_that_cannot_start_is_not_an_error(
        self, monkeypatch: pytest.MonkeyPatch
    ) -> None:
        monkeypatch.setattr(server, "_INFLIGHT_TASKS", {"a": "http://127.0.0.1:9"})
        calls = self.watch(monkeypatch)

        def refuse(self: threading.Thread) -> None:
            raise RuntimeError("can't create new thread at interpreter shutdown")

        monkeypatch.setattr(threading.Thread, "start", refuse)
        server._close_inflight_tasks_sync()
        assert calls == []

    def test_a_retraction_that_raises_does_not_stop_the_others(
        self, monkeypatch: pytest.MonkeyPatch
    ) -> None:
        monkeypatch.setattr(
            server,
            "_INFLIGHT_TASKS",
            {"a": "http://127.0.0.1:9", "b": "http://127.0.0.1:9"},
        )
        seen: list[str] = []
        manager = MagicMock()

        def retract_task(task_id: str, timeout: float | None = None) -> None:
            seen.append(task_id)
            if task_id == "a":
                raise RuntimeError("broken")

        manager.retract_task.side_effect = retract_task
        monkeypatch.setattr(server, "notification_manager", manager)
        server._close_inflight_tasks_sync()
        assert seen == ["a", "b"]

    def test_a_task_the_web_ui_closed_is_retracted_too(
        self, monkeypatch: pytest.MonkeyPatch
    ) -> None:
        """The close worked (200): the task is gone from the list, but its push is still on the phone."""
        monkeypatch.setattr(httpx.Client, "send", _REAL_CLIENT_SEND)
        web_ui = FakeWebUI()
        try:
            web_ui.tasks["a"] = "pending"
            monkeypatch.setattr(server, "_INFLIGHT_TASKS", {"a": web_ui.base_url})
            calls = self.watch(monkeypatch)
            server._close_inflight_tasks_sync()
            assert web_ui.removed == ["a"]
            assert server._INFLIGHT_TASKS == {}
            assert [task for task, _, _ in calls] == ["a"]
        finally:
            web_ui.stop()

    def test_the_second_run_finds_nothing_left_to_do_for_closed_tasks(
        self, monkeypatch: pytest.MonkeyPatch
    ) -> None:
        """The hook and ``atexit`` both call it."""
        monkeypatch.setattr(httpx.Client, "send", _REAL_CLIENT_SEND)
        web_ui = FakeWebUI()
        try:
            web_ui.tasks["a"] = "pending"
            monkeypatch.setattr(server, "_INFLIGHT_TASKS", {"a": web_ui.base_url})
            calls = self.watch(monkeypatch)
            server._close_inflight_tasks_sync()
            server._close_inflight_tasks_sync()
            assert [task for task, _, _ in calls] == ["a"]
        finally:
            web_ui.stop()

    # ------------------------------------------------------------------ the retractions already running
    @staticmethod
    def watch_the_wait(monkeypatch: pytest.MonkeyPatch) -> list[float]:
        waits: list[float] = []

        def record(timeout: float) -> bool:
            waits.append(timeout)
            return True

        monkeypatch.setattr(server, "_wait_for_bark_retractions", record)
        return waits

    def test_the_retractions_already_running_are_waited_for_when_no_task_is_left(
        self, monkeypatch: pytest.MonkeyPatch
    ) -> None:
        """The tasks were retracted when they ended (on their own threads); the process must not go
        before those requests have left."""
        monkeypatch.setattr(server, "_SHUTDOWN_RETRACT_BUDGET_S", 30.0)
        self.watch(monkeypatch)
        waits = self.watch_the_wait(monkeypatch)
        server._close_inflight_tasks_sync()
        assert len(waits) == 1
        assert 29.0 < waits[0] <= 30.0

    def test_the_wait_comes_after_the_retraction_of_the_waiting_tasks(
        self, monkeypatch: pytest.MonkeyPatch
    ) -> None:
        monkeypatch.setattr(server, "_INFLIGHT_TASKS", {"a": "http://127.0.0.1:9"})
        order: list[str] = []
        monkeypatch.setattr(
            server,
            "_retract_bark_push",
            lambda task_id, timeout=None: order.append("retract"),
        )
        monkeypatch.setattr(
            server,
            "_wait_for_bark_retractions",
            lambda timeout: order.append("wait") or True,
        )
        server._close_inflight_tasks_sync()
        assert order == ["retract", "wait"]

    def test_the_wait_gets_what_is_left_of_the_budget_and_not_a_whole_one(
        self, monkeypatch: pytest.MonkeyPatch
    ) -> None:
        monkeypatch.setattr(server, "_INFLIGHT_TASKS", {"a": "http://127.0.0.1:9"})
        monkeypatch.setattr(server, "_SHUTDOWN_RETRACT_BUDGET_S", 2.0)

        def slow(task_id: str, timeout: float | None = None) -> None:
            time.sleep(0.5)

        monkeypatch.setattr(server, "_retract_bark_push", slow)
        waits = self.watch_the_wait(monkeypatch)
        server._close_inflight_tasks_sync()
        assert len(waits) == 1
        assert 0.5 < waits[0] <= 1.55  # 2.0 minus the 0.5 s the retraction took

    def test_a_budget_that_the_retraction_used_up_leaves_a_wait_of_nothing(
        self, monkeypatch: pytest.MonkeyPatch
    ) -> None:
        monkeypatch.setattr(server, "_INFLIGHT_TASKS", {"a": "http://127.0.0.1:9"})
        monkeypatch.setattr(server, "_SHUTDOWN_RETRACT_BUDGET_S", 0.2)
        release = threading.Event()
        monkeypatch.setattr(
            server, "_retract_bark_push", lambda task_id, timeout=None: release.wait(8)
        )
        waits = self.watch_the_wait(monkeypatch)
        try:
            server._close_inflight_tasks_sync()
        finally:
            release.set()
        assert waits == [0.0]

    def test_a_wait_that_runs_out_of_time_is_not_an_error(
        self, monkeypatch: pytest.MonkeyPatch
    ) -> None:
        monkeypatch.setattr(server, "_wait_for_bark_retractions", lambda timeout: False)
        server._close_inflight_tasks_sync()

    def test_without_the_notification_module_nothing_is_waited_for(
        self, monkeypatch: pytest.MonkeyPatch
    ) -> None:
        monkeypatch.setattr(server, "NOTIFICATION_AVAILABLE", False)
        manager = MagicMock()
        monkeypatch.setattr(server, "notification_manager", manager)
        server._close_inflight_tasks_sync()
        manager.wait_for_retractions.assert_not_called()

    def test_every_run_of_the_exit_path_waits_but_a_stuck_request_costs_one_budget_in_all(
        self, monkeypatch: pytest.MonkeyPatch
    ) -> None:
        """Seen with a real stdio server and a Bark server that never answers: the hook of ``cleanup_all``
        and ``atexit`` both ran the exit path and each waited a whole budget (3.2 s for 1.5 s)."""
        session = Session()
        provider = make_provider(session)
        hold = Blocking()
        session._script.extend([Answer(), hold])
        manager = manager_with(provider)
        monkeypatch.setattr(server, "notification_manager", manager)
        monkeypatch.setattr(server, "_SHUTDOWN_RETRACT_BUDGET_S", 0.4)
        try:
            provider.send(event("t1"))
            manager.retract_task("t1")
            assert hold.entered.wait(10)
            began = time.monotonic()
            server._close_inflight_tasks_sync()
            first = time.monotonic() - began
            server._close_inflight_tasks_sync()
            server._close_inflight_tasks_sync()
            total = time.monotonic() - began
            assert 0.3 <= first < 3
            assert (
                total < first + 0.3
            )  # the second and the third run did not wait again
        finally:
            hold.release.set()
            manager.shutdown(wait=True)

    def test_a_quick_background_retraction_is_waited_for_and_costs_no_more_than_itself(
        self, monkeypatch: pytest.MonkeyPatch
    ) -> None:
        session = Session()
        provider = make_provider(session)
        hold = Blocking()
        session._script.extend([Answer(), hold])
        manager = manager_with(provider)
        monkeypatch.setattr(server, "notification_manager", manager)
        monkeypatch.setattr(server, "_SHUTDOWN_RETRACT_BUDGET_S", 30.0)
        timer = threading.Timer(0.3, hold.release.set)
        try:
            provider.send(event("t1"))
            manager.retract_task("t1")
            assert hold.entered.wait(10)
            timer.start()
            began = time.monotonic()
            server._close_inflight_tasks_sync()
            took = time.monotonic() - began
            assert 0.2 <= took < 10  # it waited for the delete, not for the budget
            assert len(session.deletes) == 1
        finally:
            timer.cancel()
            hold.release.set()
            manager.shutdown(wait=True)


# --------------------------------------------------------------------------------------------------
# F. A Bark server on a real socket
# --------------------------------------------------------------------------------------------------
class FakeBark:
    """Records the requests it gets, in the order they arrive. ``hold[kind]`` keeps the answer back."""

    def __init__(self) -> None:
        self.requests: list[dict[str, Any]] = []
        self.entered = {"push": threading.Event(), "delete": threading.Event()}
        self.hold: dict[str, threading.Event] = {}
        self.status = {"push": 200, "delete": 200}
        outer = self

        class Handler(BaseHTTPRequestHandler):
            protocol_version = "HTTP/1.1"

            def log_message(self, format: str, *args: Any) -> None:
                return

            def do_POST(self) -> None:
                length = int(self.headers.get("Content-Length") or 0)
                raw = self.rfile.read(length)
                body = json.loads(raw)
                kind = "delete" if body.get("delete") == "1" else "push"
                outer.requests.append(
                    {"kind": kind, "path": self.path, "body": body, "raw": raw}
                )
                outer.entered[kind].set()
                gate = outer.hold.get(kind)
                if gate is not None:
                    gate.wait(15)
                code = outer.status[kind]
                payload = json.dumps({"code": code, "message": "x"}).encode()
                self.send_response(code)
                self.send_header("Content-Type", "application/json")
                self.send_header("Content-Length", str(len(payload)))
                # One request per connection: a stopped server then really is unreachable, instead of
                # still being served on a connection the client kept.
                self.send_header("Connection", "close")
                self.close_connection = True
                self.end_headers()
                self.wfile.write(payload)

        self.server = ThreadingHTTPServer(("127.0.0.1", 0), Handler)
        self.server.daemon_threads = True
        self.url = f"http://127.0.0.1:{self.server.server_address[1]}/push"
        self._thread = threading.Thread(target=self.server.serve_forever, daemon=True)
        self._thread.start()

    @property
    def kinds(self) -> list[str]:
        return [request["kind"] for request in self.requests]

    def stop(self) -> None:
        for gate in self.hold.values():
            gate.set()
        self.server.shutdown()
        self.server.server_close()
        self._thread.join(5)


@pytest.fixture
def bark(monkeypatch: pytest.MonkeyPatch) -> Iterator[FakeBark]:
    monkeypatch.setattr(httpx.Client, "send", _REAL_CLIENT_SEND)
    fake = FakeBark()
    try:
        yield fake
    finally:
        fake.stop()


@pytest.fixture
def real_provider(bark: FakeBark) -> Iterator[BarkNotificationProvider]:
    provider = BarkNotificationProvider(Config(bark_url=bark.url, bark_timeout=5))
    try:
        yield provider
    finally:
        provider.close()


class TestOnARealSocket:
    def test_the_push_and_the_delete_are_what_bark_reads(
        self, bark: FakeBark, real_provider: BarkNotificationProvider
    ) -> None:
        assert real_provider.send(event("t1")) is True
        assert real_provider.retract("t1") is True
        assert bark.kinds == ["push", "delete"]
        push, delete = bark.requests
        assert push["path"] == delete["path"] == "/push"
        assert push["body"]["id"] == "aiia-628b49d96dcde97a430dd4f597705899"
        assert push["body"]["device_key"] == "DEVICEKEY123"
        assert json.loads(delete["raw"]) == {
            "device_key": "DEVICEKEY123",
            "id": "aiia-628b49d96dcde97a430dd4f597705899",
            "delete": "1",
        }

    def test_with_the_setting_off_the_server_sees_one_plain_push(
        self, bark: FakeBark
    ) -> None:
        provider = BarkNotificationProvider(
            Config(bark_url=bark.url, bark_retract=False)
        )
        try:
            assert provider.send(event("t1")) is True
            assert provider.retract("t1") is False
        finally:
            provider.close()
        assert bark.kinds == ["push"]
        assert "id" not in bark.requests[0]["body"]

    def test_an_end_during_the_push_makes_the_delete_come_after_the_push(
        self, bark: FakeBark, real_provider: BarkNotificationProvider
    ) -> None:
        gate = threading.Event()
        bark.hold["push"] = gate
        sent: list[bool] = []
        sender = threading.Thread(
            target=lambda: sent.append(real_provider.send(event("t1")))
        )
        sender.start()
        assert bark.entered["push"].wait(10)

        assert real_provider.retract("t1") is False
        assert bark.kinds == [
            "push"
        ]  # nothing went out from the thread that ended the task

        gate.set()
        sender.join(10)
        assert sent == [True]
        assert bark.kinds == ["push", "delete"]
        assert bark.requests[1]["body"]["id"] == bark.requests[0]["body"]["id"]

    def test_a_delete_the_server_refuses_is_false_and_is_not_sent_again(
        self, bark: FakeBark, real_provider: BarkNotificationProvider
    ) -> None:
        bark.status["delete"] = 500
        real_provider.send(event("t1"))
        assert real_provider.retract("t1") is False
        assert real_provider.retract("t1") is False
        assert bark.kinds == ["push", "delete"]

    def test_a_delete_that_hangs_is_given_up_after_the_timeout(
        self, bark: FakeBark, real_provider: BarkNotificationProvider
    ) -> None:
        real_provider.send(event("t1"))
        bark.hold["delete"] = threading.Event()
        began = time.monotonic()
        assert real_provider.retract("t1", 0.3) is False
        took = time.monotonic() - began
        assert 0.25 <= took < 4
        assert bark.entered["delete"].is_set()

    def test_a_server_that_is_gone_makes_the_push_fail_and_leaves_nothing_to_delete(
        self, bark: FakeBark, real_provider: BarkNotificationProvider
    ) -> None:
        bark.stop()
        assert real_provider.send(event("t1")) is False  # refused: it never left
        assert real_provider.retract("t1") is False
        assert bark.kinds == []

    def test_a_server_that_goes_away_after_the_push_is_not_an_error_for_the_caller(
        self, bark: FakeBark, real_provider: BarkNotificationProvider
    ) -> None:
        real_provider.send(event("t1"))
        bark.stop()
        began = time.monotonic()
        assert real_provider.retract("t1", 1.0) is False
        assert time.monotonic() - began < 5

    def test_the_whole_path_from_the_dispatch_to_the_delete(
        self, bark: FakeBark, monkeypatch: pytest.MonkeyPatch
    ) -> None:
        """``_dispatch_new_task_notification`` (what ``interactive_feedback`` calls) with a real manager and
        a real channel, then the hook the wait calls when the task is over."""
        manager = NotificationManager._create_test_instance()
        manager._executor = ThreadPoolExecutor(
            max_workers=3, thread_name_prefix="R1096"
        )
        manager.refresh_config_from_file = lambda force=False: None  # ty: ignore[invalid-assignment]
        manager.config.bark_enabled = True
        manager.config.bark_url = bark.url
        manager.config.bark_device_key = "ABCDEF1234567890abcdef"
        manager.config.bark_timeout = 5
        manager.config.retry_count = 0
        manager.config.bark_retract = True
        provider = BarkNotificationProvider(manager.config)
        manager.register_provider(NotificationType.BARK, provider)
        monkeypatch.setattr(server, "notification_manager", manager)
        monkeypatch.setattr(server, "NOTIFICATION_AVAILABLE", True)
        try:
            server._dispatch_new_task_notification(
                "t-path", "Please confirm", WebUIConfig(host="127.0.0.1", port=18998)
            )
            assert bark.entered["push"].wait(10)
            server._retract_bark_push("t-path")
            deadline = time.monotonic() + 10
            while len(bark.requests) < 2 and time.monotonic() < deadline:
                time.sleep(0.01)
        finally:
            manager.shutdown(wait=True)
        assert bark.kinds == ["push", "delete"]
        assert bark.requests[0]["body"]["id"] == push_id("t-path")
        assert bark.requests[1]["body"] == {
            "device_key": "ABCDEF1234567890abcdef",
            "id": push_id("t-path"),
            "delete": "1",
        }

    def test_an_end_before_the_push_is_sent_means_no_push_at_all(
        self, bark: FakeBark, monkeypatch: pytest.MonkeyPatch
    ) -> None:
        manager = NotificationManager._create_test_instance()
        manager._executor = ThreadPoolExecutor(
            max_workers=2, thread_name_prefix="R1096"
        )
        manager.refresh_config_from_file = lambda force=False: None  # ty: ignore[invalid-assignment]
        manager.config.bark_enabled = True
        manager.config.bark_url = bark.url
        manager.config.bark_device_key = "ABCDEF1234567890abcdef"
        manager.config.retry_count = 0
        manager.config.bark_retract = True
        manager.register_provider(
            NotificationType.BARK, BarkNotificationProvider(manager.config)
        )
        monkeypatch.setattr(server, "notification_manager", manager)
        monkeypatch.setattr(server, "NOTIFICATION_AVAILABLE", True)
        try:
            manager.retract_task("t-early", 1.0)
            server._dispatch_new_task_notification(
                "t-early", "Please confirm", WebUIConfig(host="127.0.0.1", port=18998)
            )
        finally:
            manager.shutdown(wait=True)
        assert bark.kinds == []


# --------------------------------------------------------------------------------------------------
# G. The setting, the documents, and a module without I/O
# --------------------------------------------------------------------------------------------------
class TestTheSetting:
    def test_the_template_has_it_off(self) -> None:
        template = tomllib.loads((REPO / "config.toml.default").read_text("utf-8"))
        assert template["notification"]["bark_retract"] is False

    def test_it_is_a_key_of_the_registry_and_not_a_parameter_of_the_push(self) -> None:
        assert bark_options.BARK_OPTION_DEFAULTS["bark_retract"] is False
        assert (
            bark_options.BARK_OPTION_NORMALIZERS["bark_retract"] is bark_options.as_flag
        )

        class Settings:
            bark_retract = True

        assert bark_options.payload_options(Settings()) == {}

    @pytest.mark.parametrize("name", ["configuration.md", "configuration.zh-CN.md"])
    def test_the_documents_name_what_the_user_needs_to_know(self, name: str) -> None:
        text = (REPO / "docs" / name).read_text("utf-8")
        row = next(
            line for line in text.splitlines() if line.startswith("| `bark_retract`")
        )
        for needed in ("1.5.2", "2.2.5", "`id`", "`false`"):
            assert needed in row, (name, needed)
        assert "Background App Refresh" in row or "后台 App 刷新" in row

    def test_the_template_comment_names_the_versions(self) -> None:
        lines = (REPO / "config.toml.default").read_text("utf-8").splitlines()
        at = lines.index("bark_retract = false")
        comment = "\n".join(lines[max(at - 5, 0) : at])
        for needed in ("1.5.2", "2.2.5", "Background App Refresh"):
            assert needed in comment


class TestTheLedgerModuleHasNoIo:
    def test_it_imports_nothing_but_the_standard_library(self) -> None:
        """It is state, shared by threads; the requests are the provider's. A module that could do I/O
        would be one more thing that blocks while it holds a lock."""
        source = (REPO / "src/ai_intervention_agent/bark_retract.py").read_text("utf-8")
        imported: set[str] = set()
        for node in ast.walk(ast.parse(source)):
            if isinstance(node, ast.Import):
                imported |= {alias.name.split(".")[0] for alias in node.names}
            elif isinstance(node, ast.ImportFrom) and node.module:
                imported.add(node.module.split(".")[0])
        assert imported <= {
            "__future__",
            "collections",
            "dataclasses",
            "hashlib",
            "threading",
            "time",
            "typing",
        }

    def test_a_clock_that_raises_does_not_leave_the_lock_held(self) -> None:
        """The clock is called inside the lock; a clock that raises must not leave the lock held."""
        calls: list[int] = []

        def clock() -> float:
            calls.append(1)
            if len(calls) == 1:
                raise RuntimeError("clock failed")
            return 0.0

        ledger = RetractionLedger(clock)
        with pytest.raises(RuntimeError):
            ledger.begin("t", A)
        assert ledger.begin("t", A) is True

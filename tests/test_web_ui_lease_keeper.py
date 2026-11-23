"""The keeper holds this process's lease on the Web UI and gives it back on exit.

A fake client stands in for ``httpx.Client``. It answers from a script and records each call.
"""

from __future__ import annotations

import threading
import time
from collections.abc import Callable, Iterator
from typing import Any

import httpx
import pytest

from ai_intervention_agent.web_ui_lease import HOLDER_PATTERN
from ai_intervention_agent.web_ui_lease_keeper import (
    LeaseKeeper,
    _web_ui_client,
    _Worker,
)

URL = "http://127.0.0.1:18981"
OTHER_URL = "http://127.0.0.1:18982"
HOLDER = "keeper-test-0001"


class Answer:
    def __init__(
        self,
        status: int = 200,
        body: Any = None,
        *,
        text: str | None = None,
    ) -> None:
        self.status_code = status
        self._body = body
        self._text = text

    def json(self) -> Any:
        if self._text is not None:
            raise ValueError(self._text)
        return self._body


class Hub:
    """What the fake Web UI does. A script entry is an ``Answer`` or an exception to raise."""

    def __init__(self) -> None:
        self.calls: list[tuple[str, dict[str, Any]]] = []
        self.renewals: list[Answer | Exception] = []
        self.release_answer: Answer | Exception = Answer(
            200, {"status": "ok", "leases": 0, "exiting": True}
        )
        self.clients_made = 0
        self.clients_closed = 0
        self.changed = threading.Condition()

    def renewal(self) -> Answer | Exception:
        if self.renewals:
            return self.renewals.pop(0) if len(self.renewals) > 1 else self.renewals[0]
        return Answer(200, {"status": "ok", "leases": 1})

    def client(self) -> Any:
        self.clients_made += 1
        return FakeClient(self)

    def urls(self, path: str) -> list[str]:
        return [url for url, _ in self.calls if url.endswith(path)]

    def count(self, path: str) -> int:
        return sum(1 for url, _ in self.calls if url.endswith(path))

    def wait_for(self, predicate: Callable[[], bool], timeout: float = 5.0) -> bool:
        deadline = time.monotonic() + timeout
        with self.changed:
            while not predicate():
                left = deadline - time.monotonic()
                if left <= 0:
                    return False
                self.changed.wait(left)
        return True


class FakeClient:
    def __init__(self, hub: Hub) -> None:
        self._hub = hub

    def post(self, url: str, json: dict[str, Any] | None = None) -> Answer:
        hub = self._hub
        with hub.changed:
            hub.calls.append((url, dict(json or {})))
            hub.changed.notify_all()
        if url.endswith("/api/lease/release"):
            outcome = hub.release_answer
        else:
            outcome = hub.renewal()
        if isinstance(outcome, Exception):
            raise outcome
        return outcome

    def close(self) -> None:
        self._hub.clients_closed += 1

    def __enter__(self) -> FakeClient:
        return self

    def __exit__(self, *_exc: object) -> None:
        self.close()


@pytest.fixture
def hub() -> Hub:
    return Hub()


@pytest.fixture
def make_keeper(hub: Hub) -> Iterator[Callable[..., LeaseKeeper]]:
    made: list[LeaseKeeper] = []

    def make(renew_seconds: float = 60.0) -> LeaseKeeper:
        keeper = LeaseKeeper(
            renew_seconds=renew_seconds,
            client_factory=hub.client,
            holder=HOLDER,
        )
        made.append(keeper)
        return keeper

    yield make
    for keeper in made:
        keeper.abandon()


def renewals(hub: Hub, url: str = URL) -> int:
    return sum(1 for called, _ in hub.calls if called == f"{url}/api/lease")


def wait_until(predicate: Callable[[], bool], timeout: float = 5.0) -> bool:
    deadline = time.monotonic() + timeout
    while not predicate():
        if time.monotonic() >= deadline:
            return False
        time.sleep(0.005)
    return True


class TestKeeping:
    def test_the_first_renewal_goes_out_at_once(
        self, hub: Hub, make_keeper: Callable[..., LeaseKeeper]
    ) -> None:
        keeper = make_keeper(renew_seconds=60)

        keeper.keep(URL)

        assert hub.wait_for(lambda: bool(hub.calls))
        assert hub.calls == [(f"{URL}/api/lease", {"holder": HOLDER})]

    def test_it_renews_again_every_interval(
        self, hub: Hub, make_keeper: Callable[..., LeaseKeeper]
    ) -> None:
        keeper = make_keeper(renew_seconds=0.02)

        keeper.keep(URL)

        assert hub.wait_for(lambda: renewals(hub) >= 4)

    def test_it_does_not_renew_sooner_than_the_interval(
        self, hub: Hub, make_keeper: Callable[..., LeaseKeeper]
    ) -> None:
        keeper = make_keeper(renew_seconds=60)

        keeper.keep(URL)
        assert hub.wait_for(lambda: renewals(hub) == 1)
        time.sleep(0.2)

        assert renewals(hub) == 1

    def test_keeping_twice_runs_one_thread_and_renews_at_once_again(
        self, hub: Hub, make_keeper: Callable[..., LeaseKeeper]
    ) -> None:
        keeper = make_keeper(renew_seconds=60)
        keeper.keep(URL)
        assert hub.wait_for(lambda: renewals(hub) == 1)

        keeper.keep(URL)

        assert hub.wait_for(lambda: renewals(hub) == 2)
        assert hub.clients_made == 1

    def test_a_new_address_gets_the_lease_at_once(
        self, hub: Hub, make_keeper: Callable[..., LeaseKeeper]
    ) -> None:
        # A Web UI that was restarted on another port is a new place to hold the lease.
        keeper = make_keeper(renew_seconds=60)
        keeper.keep(URL)
        assert hub.wait_for(lambda: renewals(hub, URL) == 1)

        keeper.keep(OTHER_URL)

        assert hub.wait_for(lambda: renewals(hub, OTHER_URL) == 1)

    def test_it_uses_the_holder_it_was_given(
        self, hub: Hub, make_keeper: Callable[..., LeaseKeeper]
    ) -> None:
        keeper = make_keeper()

        assert keeper.holder == HOLDER

    def test_every_keeper_makes_up_its_own_holder_name(self) -> None:
        first, second = LeaseKeeper(), LeaseKeeper()

        assert first.holder != second.holder
        assert HOLDER_PATTERN.fullmatch(first.holder)
        assert HOLDER_PATTERN.fullmatch(second.holder)

    def test_a_web_ui_that_does_not_answer_is_asked_again(
        self, hub: Hub, make_keeper: Callable[..., LeaseKeeper]
    ) -> None:
        hub.renewals = [httpx.ConnectError("refused"), Answer(200, {"status": "ok"})]
        keeper = make_keeper(renew_seconds=0.02)

        keeper.keep(URL)

        assert hub.wait_for(lambda: renewals(hub) >= 3)
        assert keeper.release() is not None

    def test_a_refusal_is_not_a_lease(
        self, hub: Hub, make_keeper: Callable[..., LeaseKeeper]
    ) -> None:
        hub.renewals = [Answer(503, {"status": "error"})]
        keeper = make_keeper(renew_seconds=60)
        keeper.keep(URL)
        assert hub.wait_for(lambda: renewals(hub) == 1)

        assert keeper.release() is None

        assert hub.count("/api/lease/release") == 0


class TestAWebUiWithoutLeases:
    def test_a_404_ends_the_renewals_for_that_web_ui(
        self, hub: Hub, make_keeper: Callable[..., LeaseKeeper]
    ) -> None:
        hub.renewals = [Answer(404)]
        keeper = make_keeper(renew_seconds=0.02)

        keeper.keep(URL)
        assert hub.wait_for(lambda: renewals(hub) == 1)
        time.sleep(0.2)

        assert renewals(hub) == 1

    def test_it_sends_no_release_to_a_web_ui_that_never_took_a_lease(
        self, hub: Hub, make_keeper: Callable[..., LeaseKeeper]
    ) -> None:
        hub.renewals = [Answer(404)]
        keeper = make_keeper(renew_seconds=0.02)
        keeper.keep(URL)
        assert hub.wait_for(lambda: renewals(hub) == 1)

        assert keeper.release() is None

        assert hub.count("/api/lease/release") == 0

    def test_the_next_keep_asks_again(
        self, hub: Hub, make_keeper: Callable[..., LeaseKeeper]
    ) -> None:
        # The Web UI may have been replaced by one that has leases.
        hub.renewals = [Answer(404), Answer(200, {"status": "ok"})]
        keeper = make_keeper(renew_seconds=0.02)
        keeper.keep(URL)
        assert hub.wait_for(lambda: renewals(hub) == 1)

        keeper.keep(URL)

        assert hub.wait_for(lambda: renewals(hub) >= 3)

    def test_another_address_is_not_held_back_by_the_404(
        self, hub: Hub, make_keeper: Callable[..., LeaseKeeper]
    ) -> None:
        hub.renewals = [Answer(404)]
        keeper = make_keeper(renew_seconds=60)
        keeper.keep(URL)
        assert hub.wait_for(lambda: renewals(hub, URL) == 1)

        hub.renewals = [Answer(200, {"status": "ok"})]
        keeper.keep(OTHER_URL)

        assert hub.wait_for(lambda: renewals(hub, OTHER_URL) == 1)


class TestReleasing:
    def test_it_gives_the_lease_back_and_returns_the_answer(
        self, hub: Hub, make_keeper: Callable[..., LeaseKeeper]
    ) -> None:
        keeper = make_keeper(renew_seconds=60)
        keeper.keep(URL)
        assert hub.wait_for(lambda: renewals(hub) == 1)

        answer = keeper.release()

        assert answer == {"status": "ok", "leases": 0, "exiting": True}
        assert hub.calls[-1] == (f"{URL}/api/lease/release", {"holder": HOLDER})

    def test_it_goes_to_the_web_ui_that_holds_the_lease(
        self, hub: Hub, make_keeper: Callable[..., LeaseKeeper]
    ) -> None:
        keeper = make_keeper(renew_seconds=60)
        keeper.keep(URL)
        assert hub.wait_for(lambda: renewals(hub, URL) == 1)
        keeper.keep(OTHER_URL)
        assert hub.wait_for(lambda: renewals(hub, OTHER_URL) == 1)

        keeper.release()

        assert hub.urls("/api/lease/release") == [f"{OTHER_URL}/api/lease/release"]

    def test_the_renewals_stop(
        self, hub: Hub, make_keeper: Callable[..., LeaseKeeper]
    ) -> None:
        keeper = make_keeper(renew_seconds=0.02)
        keeper.keep(URL)
        assert hub.wait_for(lambda: renewals(hub) >= 2)

        keeper.release()
        seen = renewals(hub)
        time.sleep(0.2)

        assert renewals(hub) == seen

    def test_the_thread_ends_and_both_clients_are_closed(
        self, hub: Hub, make_keeper: Callable[..., LeaseKeeper]
    ) -> None:
        keeper = make_keeper(renew_seconds=60)
        keeper.keep(URL)
        assert hub.wait_for(lambda: renewals(hub) == 1)
        assert keeper._worker is not None
        thread = keeper._worker.thread

        keeper.release()

        assert not thread.is_alive()
        # the client of the thread, then the client of the release call
        assert hub.clients_closed == 2

    def test_a_second_release_sends_nothing(
        self, hub: Hub, make_keeper: Callable[..., LeaseKeeper]
    ) -> None:
        keeper = make_keeper(renew_seconds=60)
        keeper.keep(URL)
        assert hub.wait_for(lambda: renewals(hub) == 1)
        keeper.release()

        assert keeper.release() is None

        assert hub.count("/api/lease/release") == 1

    def test_a_process_that_never_kept_a_lease_sends_nothing(
        self, hub: Hub, make_keeper: Callable[..., LeaseKeeper]
    ) -> None:
        keeper = make_keeper()

        assert keeper.release() is None

        assert hub.calls == []
        assert hub.clients_made == 0

    def test_a_web_ui_that_has_gone_does_not_break_the_exit(
        self, hub: Hub, make_keeper: Callable[..., LeaseKeeper]
    ) -> None:
        keeper = make_keeper(renew_seconds=60)
        keeper.keep(URL)
        assert hub.wait_for(lambda: renewals(hub) == 1)
        hub.release_answer = httpx.ConnectError("gone")

        assert keeper.release() is None

    @pytest.mark.parametrize(
        "answer",
        [
            Answer(500, {"status": "error"}),
            Answer(200, text="not json"),
            Answer(200, ["a", "list"]),
            Answer(200, "a string"),
            Answer(200, None),
        ],
    )
    def test_an_answer_that_is_not_an_object_counts_as_no_answer(
        self, hub: Hub, make_keeper: Callable[..., LeaseKeeper], answer: Answer
    ) -> None:
        keeper = make_keeper(renew_seconds=60)
        keeper.keep(URL)
        assert hub.wait_for(lambda: renewals(hub) == 1)
        hub.release_answer = answer

        assert keeper.release() is None

    def test_a_keep_after_a_release_starts_over(
        self, hub: Hub, make_keeper: Callable[..., LeaseKeeper]
    ) -> None:
        keeper = make_keeper(renew_seconds=60)
        keeper.keep(URL)
        assert hub.wait_for(lambda: renewals(hub) == 1)
        keeper.release()

        keeper.keep(URL)

        assert hub.wait_for(lambda: renewals(hub) == 2)
        assert keeper.release() is not None


class TestASignalDuringKeep:
    def test_a_release_on_the_thread_that_is_inside_keep_does_not_hang(
        self, hub: Hub
    ) -> None:
        # A SIGTERM handler runs on the main thread, possibly while that thread holds the lock
        # of ``keep``. The handler calls ``release``.
        keeper = LeaseKeeper(renew_seconds=60, client_factory=hub.client, holder=HOLDER)
        keeper.keep(URL)
        assert hub.wait_for(lambda: renewals(hub) == 1)
        done = threading.Event()
        answers: list[Any] = []

        def interrupted_keep() -> None:
            with keeper._lock:
                answers.append(keeper.release())
            done.set()

        threading.Thread(target=interrupted_keep, daemon=True).start()

        finished = done.wait(5)
        if finished:
            keeper.abandon()
        # Without a re-entrant lock the thread above never ends, and ``abandon`` would wait for
        # it too, so a failure must not call it.
        assert finished, "release waited for a lock that its own thread holds"
        assert answers == [{"status": "ok", "leases": 0, "exiting": True}]

    def test_a_release_before_the_thread_has_started_does_not_fail(
        self, hub: Hub, make_keeper: Callable[..., LeaseKeeper]
    ) -> None:
        keeper = make_keeper(renew_seconds=60)
        stop, wake = threading.Event(), threading.Event()
        never_started = threading.Thread(target=lambda: None)
        keeper._worker = _Worker(stop, wake, never_started)

        assert keeper.release() is None

        assert stop.is_set()


class TestAbandoning:
    def test_it_stops_the_renewals_and_tells_the_web_ui_nothing(
        self, hub: Hub, make_keeper: Callable[..., LeaseKeeper]
    ) -> None:
        keeper = make_keeper(renew_seconds=0.02)
        keeper.keep(URL)
        assert hub.wait_for(lambda: renewals(hub) >= 2)

        keeper.abandon()
        time.sleep(0.1)
        seen = renewals(hub)
        time.sleep(0.2)

        assert renewals(hub) == seen
        assert keeper.release() is None
        assert hub.count("/api/lease/release") == 0

    def test_it_does_nothing_when_nothing_runs(
        self, make_keeper: Callable[..., LeaseKeeper]
    ) -> None:
        make_keeper().abandon()


class TestTheDefaultClient:
    def test_it_ignores_the_proxy_settings_and_waits_a_short_time(self) -> None:
        client = _web_ui_client()
        try:
            assert client.trust_env is False
            assert client.timeout.connect == 0.5
            assert client.timeout.read == 2.0
        finally:
            client.close()

    def test_a_client_that_cannot_be_made_ends_the_thread_and_the_next_keep_starts_one(
        self,
    ) -> None:
        attempts: list[int] = []

        def broken() -> Any:
            attempts.append(1)
            raise RuntimeError("no client today")

        keeper = LeaseKeeper(client_factory=broken, holder=HOLDER)
        try:
            keeper.keep(URL)
            assert wait_until(lambda: len(attempts) == 1)
            assert keeper._worker is not None
            thread = keeper._worker.thread
            thread.join(5)
            assert not thread.is_alive()

            keeper.keep(URL)

            assert wait_until(lambda: len(attempts) == 2)
        finally:
            keeper.abandon()

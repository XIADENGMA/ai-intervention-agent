"""The two lease routes, and the Web UI that exits when no lease is left.

``shutdown_server`` sends SIGINT to the process itself. Every test replaces it with a recorder.
"""

from __future__ import annotations

import functools
import threading
from collections.abc import Callable, Iterator
from types import SimpleNamespace
from typing import Any

import pytest
from flask.testing import FlaskClient

import ai_intervention_agent.web_ui_routes.lease as lease_routes
from ai_intervention_agent.runtime_constants import WEB_UI_LEASE_RENEW_SECONDS
from ai_intervention_agent.web_ui import WebFeedbackUI
from ai_intervention_agent.web_ui_lease import MAX_LEASES, LeaseBook, watch_until_unused

A = "holder-aaaa"
B = "holder-bbbb"


class Clock:
    def __init__(self) -> None:
        self.now = 1000.0

    def __call__(self) -> float:
        return self.now

    def advance(self, seconds: float) -> None:
        self.now += seconds


class Box:
    """One Web UI, its client, the clock of its lease book, and what asked it to stop."""

    def __init__(
        self, monkeypatch: pytest.MonkeyPatch, *, exit_when_unused: bool
    ) -> None:
        self.clock = Clock()
        self.ui = WebFeedbackUI(
            prompt="lease routes",
            task_id="lease-routes",
            port=19180,
            exit_when_unused=exit_when_unused,
        )
        self.ui.app.config["TESTING"] = True
        self.ui._lease_book = LeaseBook(ttl=30.0, clock=self.clock)
        self.stopped = threading.Event()
        self.shutdowns: list[int] = []
        monkeypatch.setattr(self.ui, "shutdown_server", self._shutdown)
        self.client: FlaskClient = self.ui.app.test_client()

    def _shutdown(self) -> None:
        self.shutdowns.append(1)
        self.stopped.set()

    def renew(self, holder: str = A) -> Any:
        return self.client.post("/api/lease", json={"holder": holder})

    def release(self, holder: str = A) -> Any:
        return self.client.post("/api/lease/release", json={"holder": holder})

    def pass_time(self, seconds: float) -> None:
        """Move the clock in the 2 s steps of the monitor, and stop when the Web UI stops.

        One big jump would look like a sleep of the computer, and the monitor forgives a sleep.
        """
        for _ in range(int(seconds // 2)):
            self.clock.advance(2)
            if self.stopped.wait(0.02):
                return


@pytest.fixture(autouse=True)
def quick_exit(monkeypatch: pytest.MonkeyPatch) -> None:
    """The exit that follows a last release comes at once, and the monitor looks often."""
    monkeypatch.setattr(lease_routes, "_EXIT_DELAY_SECONDS", 0.01)
    monkeypatch.setattr(
        lease_routes,
        "watch_until_unused",
        functools.partial(watch_until_unused, interval=0.01),
    )


@pytest.fixture
def armed(monkeypatch: pytest.MonkeyPatch) -> Iterator[Box]:
    box = Box(monkeypatch, exit_when_unused=True)
    yield box
    box.ui._stop_lease_monitor()


@pytest.fixture
def unarmed(monkeypatch: pytest.MonkeyPatch) -> Iterator[Box]:
    box = Box(monkeypatch, exit_when_unused=False)
    yield box
    box.ui._stop_lease_monitor()


class TestRenewing:
    def test_a_lease_is_counted(self, armed: Box) -> None:
        response = armed.renew()

        assert response.status_code == 200
        assert response.get_json() == {
            "status": "ok",
            "leases": 1,
            "exits_when_unused": True,
        }

    def test_the_answer_says_whether_this_web_ui_exits_by_itself(
        self, unarmed: Box
    ) -> None:
        assert unarmed.renew().get_json()["exits_when_unused"] is False

    def test_two_holders_are_two_leases_and_one_holder_is_one(self, armed: Box) -> None:
        assert armed.renew(A).get_json()["leases"] == 1
        assert armed.renew(A).get_json()["leases"] == 1
        assert armed.renew(B).get_json()["leases"] == 2

    @pytest.mark.parametrize(
        "body",
        [
            {},
            {"holder": None},
            {"holder": 12345678},
            {"holder": ["holder-aaaa"]},
            {"holder": ""},
            {"holder": "short"},
            {"holder": "x" * 65},
            {"holder": "has space"},
            {"holder": "name/with/slash"},
            {"other": "holder-aaaa"},
        ],
    )
    def test_a_holder_that_is_not_a_name_is_refused(
        self, armed: Box, body: dict[str, Any]
    ) -> None:
        response = armed.client.post("/api/lease", json=body)

        assert response.status_code == 400
        assert response.get_json() == {"status": "error", "error": "invalid_holder"}
        assert armed.ui._lease_book.live_count() == 0

    @pytest.mark.parametrize(
        ("kwargs", "error"),
        [
            ({"data": "holder-aaaa"}, "invalid_json"),
            ({"data": "{not json", "content_type": "application/json"}, "invalid_json"),
            ({"json": ["holder-aaaa"]}, "invalid_body"),
            ({"json": "holder-aaaa"}, "invalid_body"),
        ],
    )
    def test_a_body_that_is_not_a_json_object_is_refused(
        self, armed: Box, kwargs: dict[str, Any], error: str
    ) -> None:
        response = armed.client.post("/api/lease", **kwargs)

        assert response.status_code == 400
        assert response.get_json()["error"] == error
        assert armed.ui._lease_book.live_count() == 0

    def test_a_get_is_not_a_renewal(self, armed: Box) -> None:
        assert armed.client.get("/api/lease").status_code == 405
        assert armed.ui._lease_book.live_count() == 0

    def test_a_full_book_turns_a_new_holder_away_with_503(self, armed: Box) -> None:
        for number in range(MAX_LEASES):
            armed.ui._lease_book.renew(f"holder-{number:04d}")

        response = armed.renew("holder-new1")

        assert response.status_code == 503
        assert response.get_json() == {"status": "error", "error": "too_many_leases"}
        assert armed.renew("holder-0000").status_code == 200


class TestReleasing:
    def test_the_answer_counts_the_leases_that_are_left(self, armed: Box) -> None:
        armed.renew(A)
        armed.renew(B)

        response = armed.release(A)

        assert response.status_code == 200
        assert response.get_json() == {"status": "ok", "leases": 1, "exiting": False}

    def test_a_release_that_leaves_a_lease_does_not_stop_the_web_ui(
        self, armed: Box
    ) -> None:
        armed.renew(A)
        armed.renew(B)

        armed.release(A)

        assert not armed.stopped.wait(0.3)

    def test_the_last_release_stops_a_web_ui_that_exits_by_itself(
        self, armed: Box
    ) -> None:
        armed.renew(A)

        response = armed.release(A)

        assert response.get_json() == {"status": "ok", "leases": 0, "exiting": True}
        assert armed.stopped.wait(5)
        assert armed.shutdowns == [1]

    def test_the_last_release_leaves_a_web_ui_that_a_person_started(
        self, unarmed: Box
    ) -> None:
        unarmed.renew(A)

        response = unarmed.release(A)

        assert response.get_json() == {"status": "ok", "leases": 0, "exiting": False}
        assert not unarmed.stopped.wait(0.3)

    def test_a_holder_that_never_leased_changes_nothing(self, armed: Box) -> None:
        armed.renew(A)

        response = armed.release("stranger-1")

        assert response.get_json() == {"status": "ok", "leases": 1, "exiting": False}
        assert not armed.stopped.wait(0.3)

    def test_a_stranger_cannot_stop_a_web_ui_that_has_no_lease_left(
        self, armed: Box
    ) -> None:
        response = armed.release("stranger-1")

        assert response.get_json() == {"status": "ok", "leases": 0, "exiting": False}
        assert not armed.stopped.wait(0.3)

    def test_a_late_release_of_an_ended_lease_does_not_decide_the_exit(
        self, armed: Box
    ) -> None:
        armed.renew(A)
        armed.clock.advance(31)

        response = armed.release(A)

        assert response.get_json() == {"status": "ok", "leases": 0, "exiting": False}
        assert not armed.stopped.wait(0.3)

    def test_a_second_release_does_not_ask_for_a_second_exit(self, armed: Box) -> None:
        armed.renew(A)
        armed.release(A)
        assert armed.stopped.wait(5)

        response = armed.release(A)

        assert response.get_json()["exiting"] is False
        assert armed.shutdowns == [1]

    @pytest.mark.parametrize(
        "body",
        [{}, {"holder": "short"}, {"holder": 5}],
    )
    def test_a_holder_that_is_not_a_name_is_refused(
        self, armed: Box, body: dict[str, Any]
    ) -> None:
        response = armed.client.post("/api/lease/release", json=body)

        assert response.status_code == 400
        assert response.get_json() == {"status": "error", "error": "invalid_holder"}

    def test_a_body_that_is_not_json_is_refused(self, armed: Box) -> None:
        response = armed.client.post("/api/lease/release", data="holder-aaaa")

        assert response.status_code == 400
        assert response.get_json()["error"] == "invalid_json"


class RecordedTimer:
    """Stands in for ``threading.Timer``: it remembers what it was asked and never fires."""

    made: list[RecordedTimer] = []

    def __init__(self, interval: float, function: Callable[[], None]) -> None:
        self.interval = interval
        self.function = function
        self.daemon = False
        self.started = False
        RecordedTimer.made.append(self)

    def start(self) -> None:
        self.started = True


@pytest.fixture
def timers(monkeypatch: pytest.MonkeyPatch) -> list[RecordedTimer]:
    RecordedTimer.made = []
    monkeypatch.setattr(
        lease_routes,
        "threading",
        SimpleNamespace(
            Timer=RecordedTimer, Thread=threading.Thread, Event=threading.Event
        ),
    )
    return RecordedTimer.made


class TestTheExitCheckThatFollowsARelease:
    def test_the_last_release_starts_one_daemon_timer_for_the_check(
        self, armed: Box, timers: list[RecordedTimer]
    ) -> None:
        armed.renew(A)

        armed.release(A)

        (timer,) = timers
        assert timer.started
        assert timer.daemon is True
        assert timer.interval == lease_routes._EXIT_DELAY_SECONDS
        assert timer.function == armed.ui._exit_if_unused

    def test_a_release_that_leaves_a_lease_starts_no_timer(
        self, armed: Box, timers: list[RecordedTimer]
    ) -> None:
        armed.renew(A)
        armed.renew(B)

        armed.release(A)

        assert timers == []

    def test_a_web_ui_that_a_person_started_starts_no_timer(
        self, unarmed: Box, timers: list[RecordedTimer]
    ) -> None:
        unarmed.renew(A)

        unarmed.release(A)

        assert timers == []

    def test_a_lease_that_arrives_after_the_decision_keeps_the_web_ui_up(
        self, armed: Box, timers: list[RecordedTimer]
    ) -> None:
        armed.renew(A)
        armed.release(A)
        # A new MCP process arrives between the release and the timer.
        armed.renew(B)

        timers[0].function()

        assert armed.shutdowns == []

    def test_the_check_stops_the_web_ui_when_no_lease_is_alive(
        self, armed: Box, timers: list[RecordedTimer]
    ) -> None:
        armed.renew(A)
        armed.release(A)

        timers[0].function()

        assert armed.shutdowns == [1]

    def test_a_lease_that_came_and_went_again_does_not_keep_it_up(
        self, armed: Box, timers: list[RecordedTimer]
    ) -> None:
        armed.renew(A)
        armed.release(A)
        armed.renew(B)
        armed.release(B)

        timers[0].function()

        assert armed.shutdowns == [1]


class TestTheMonitor:
    def test_a_web_ui_that_never_gets_a_lease_exits_after_the_first_wait(
        self, armed: Box
    ) -> None:
        armed.ui._start_lease_monitor()
        assert not armed.stopped.wait(0.2)

        armed.pass_time(32)

        assert armed.stopped.wait(5)
        assert armed.shutdowns == [1]

    def test_a_web_ui_whose_leases_all_ended_exits(self, armed: Box) -> None:
        armed.renew(A)
        armed.ui._start_lease_monitor()

        armed.pass_time(30)
        assert not armed.stopped.wait(0.2)

        armed.pass_time(10)

        assert armed.stopped.wait(5)
        assert armed.shutdowns == [1]

    def test_a_sleep_of_the_computer_does_not_end_a_live_lease(
        self, armed: Box
    ) -> None:
        armed.renew(A)
        armed.ui._start_lease_monitor()
        armed.pass_time(6)

        armed.clock.advance(3600)

        assert not armed.stopped.wait(0.3)
        assert armed.ui._lease_book.live_count() == 1

    def test_a_declined_exit_does_not_stop_the_monitor(
        self, armed: Box, monkeypatch: pytest.MonkeyPatch
    ) -> None:
        # A lease arrives between the check and the exit. It ends later, and then the Web UI leaves.
        book = armed.ui._lease_book
        original = book.should_exit
        arrived: list[int] = []

        def should_exit(*args: Any, **kwargs: Any) -> bool:
            answer = original(*args, **kwargs)
            if answer and not arrived:
                arrived.append(1)
                book.renew(B)
            return answer

        monkeypatch.setattr(book, "should_exit", should_exit)
        armed.ui._start_lease_monitor()

        armed.pass_time(32)

        assert arrived == [1]
        assert armed.shutdowns == []
        assert armed.ui._lease_monitor is not None
        assert armed.ui._lease_monitor.is_alive()

        armed.pass_time(60)

        assert armed.stopped.wait(5)
        assert armed.shutdowns == [1]

    def test_a_live_lease_keeps_the_web_ui_up(self, armed: Box) -> None:
        armed.renew(A)
        armed.ui._start_lease_monitor()

        armed.clock.advance(25)

        assert not armed.stopped.wait(0.3)

    def test_the_monitor_runs_once(self, armed: Box) -> None:
        armed.ui._start_lease_monitor()
        first = armed.ui._lease_monitor

        armed.ui._start_lease_monitor()

        assert armed.ui._lease_monitor is first
        assert first is not None
        assert first.name == "ai-agent-lease-monitor"
        assert first.daemon is True

    def test_a_web_ui_that_a_person_started_has_no_monitor(self, unarmed: Box) -> None:
        unarmed.ui._start_lease_monitor()

        assert unarmed.ui._lease_monitor is None
        unarmed.clock.advance(10_000)
        assert not unarmed.stopped.wait(0.3)

    def test_stopping_the_monitor_ends_its_thread(self, armed: Box) -> None:
        armed.ui._start_lease_monitor()
        thread = armed.ui._lease_monitor
        assert thread is not None

        armed.ui._stop_lease_monitor()
        thread.join(5)

        assert not thread.is_alive()
        assert armed.ui._lease_monitor is None
        armed.clock.advance(10_000)
        assert not armed.stopped.wait(0.3)

    def test_it_can_start_again_after_a_stop(self, armed: Box) -> None:
        armed.ui._start_lease_monitor()
        armed.ui._stop_lease_monitor()

        armed.ui._start_lease_monitor()

        assert armed.ui._lease_monitor is not None
        assert armed.ui._lease_monitor.is_alive()


class TestTheRoutesAreDocumented:
    def test_both_routes_are_in_the_url_map_as_post_only(self, armed: Box) -> None:
        rules = {
            rule.rule: rule.methods
            for rule in armed.ui.app.url_map.iter_rules()
            if rule.rule.startswith("/api/lease")
        }

        assert set(rules) == {"/api/lease", "/api/lease/release"}
        for methods in rules.values():
            assert methods is not None
            assert {"POST"} <= methods
            assert not methods & {"PUT", "DELETE", "PATCH"}

    def test_the_limit_leaves_room_for_a_hundred_mcp_processes(self) -> None:
        limit = int(lease_routes._LIMIT.split()[0])

        assert limit >= 100 * 60 / WEB_UI_LEASE_RENEW_SECONDS

    def test_the_routes_carry_a_rate_limit(self, unarmed: Box) -> None:
        limit = int(lease_routes._LIMIT.split()[0])

        statuses = [unarmed.renew().status_code for _ in range(limit + 5)]

        assert statuses[:limit] == [200] * limit
        assert set(statuses[limit:]) == {429}

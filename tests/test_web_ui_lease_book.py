"""The book of leases decides when a Web UI has no user left.

Time comes from a fake clock, so no test sleeps to see a lease end.
"""

from __future__ import annotations

import threading
from collections.abc import Callable
from typing import cast

import pytest

from ai_intervention_agent.runtime_constants import (
    WEB_UI_EXIT_GRACE_SECONDS,
    WEB_UI_LEASE_RENEW_SECONDS,
    WEB_UI_LEASE_TTL_SECONDS,
    WEB_UI_STARTUP_GRACE_SECONDS,
)
from ai_intervention_agent.web_ui_lease import (
    CHECK_INTERVAL_SECONDS,
    FROZEN_GAP_SECONDS,
    HOLDER_PATTERN,
    MAX_LEASES,
    LeaseBook,
    TooManyLeases,
    watch_until_unused,
)

A = "holder-aaaa"
B = "holder-bbbb"


class Clock:
    def __init__(self) -> None:
        self.now = 1000.0

    def __call__(self) -> float:
        return self.now

    def advance(self, seconds: float) -> None:
        self.now += seconds


@pytest.fixture
def clock() -> Clock:
    return Clock()


@pytest.fixture
def book(clock: Clock) -> LeaseBook:
    return LeaseBook(ttl=30.0, clock=clock)


class TestTheDefaults:
    def test_the_numbers_fit_together(self) -> None:
        # Three renewals fit into one lease: a single late renewal does not end it.
        assert WEB_UI_LEASE_TTL_SECONDS >= 3 * WEB_UI_LEASE_RENEW_SECONDS
        assert WEB_UI_EXIT_GRACE_SECONDS > 0
        # A new Web UI waits longer than a Web UI that lost its last user: the process
        # that started it needs time to take its first lease.
        assert WEB_UI_STARTUP_GRACE_SECONDS >= WEB_UI_LEASE_TTL_SECONDS

    def test_a_book_made_without_arguments_uses_them(self) -> None:
        book = LeaseBook()

        book.renew(A)

        assert book.live_count() == 1
        assert book.should_exit() is False


class TestHoldingALease:
    def test_a_new_book_holds_nothing(self, book: LeaseBook) -> None:
        assert book.live_count() == 0

    def test_each_holder_counts_once(self, book: LeaseBook) -> None:
        assert book.renew(A) == 1
        assert book.renew(A) == 1
        assert book.renew(B) == 2
        assert book.live_count() == 2

    def test_a_lease_ends_when_nobody_renews_it_in_time(
        self, book: LeaseBook, clock: Clock
    ) -> None:
        book.renew(A)

        clock.advance(29.5)
        assert book.live_count() == 1

        clock.advance(0.5)
        assert book.live_count() == 0

    def test_a_renewal_moves_the_end_forward(
        self, book: LeaseBook, clock: Clock
    ) -> None:
        book.renew(A)
        clock.advance(20)
        book.renew(A)

        clock.advance(20)

        assert book.live_count() == 1

    def test_one_lease_ending_leaves_the_other(
        self, book: LeaseBook, clock: Clock
    ) -> None:
        book.renew(A)
        clock.advance(20)
        book.renew(B)

        clock.advance(15)

        assert book.live_count() == 1
        assert book.release(B) == (True, 0)

    def test_a_holder_whose_lease_ended_can_take_a_new_one(
        self, book: LeaseBook, clock: Clock
    ) -> None:
        book.renew(A)
        clock.advance(100)

        assert book.renew(A) == 1


class TestGivingALeaseBack:
    def test_release_ends_the_own_lease_and_counts_the_rest(
        self, book: LeaseBook
    ) -> None:
        book.renew(A)
        book.renew(B)

        assert book.release(A) == (True, 1)
        assert book.release(B) == (True, 0)

    def test_a_second_release_changes_nothing(self, book: LeaseBook) -> None:
        book.renew(A)
        book.renew(B)
        book.release(A)

        assert book.release(A) == (False, 1)

    def test_a_holder_that_never_leased_cannot_end_anything(
        self, book: LeaseBook
    ) -> None:
        book.renew(A)

        assert book.release("stranger-1") == (False, 1)
        assert book.live_count() == 1

    def test_a_holder_whose_lease_ended_cannot_release_it(
        self, book: LeaseBook, clock: Clock
    ) -> None:
        book.renew(A)
        clock.advance(31)

        assert book.release(A) == (False, 0)

    def test_a_stranger_does_not_restart_the_wait_for_an_exit(
        self, book: LeaseBook, clock: Clock
    ) -> None:
        book.renew(A)
        book.release(A)
        clock.advance(6)

        book.release("stranger-1")
        clock.advance(4)

        assert book.should_exit(exit_grace=10, startup_grace=30) is True


class TestWhenTheWebUiShouldExit:
    def test_a_new_web_ui_waits_for_its_first_lease(
        self, book: LeaseBook, clock: Clock
    ) -> None:
        clock.advance(29.5)
        assert book.should_exit(exit_grace=10, startup_grace=30) is False

        clock.advance(0.5)
        assert book.should_exit(exit_grace=10, startup_grace=30) is True

    def test_a_live_lease_keeps_it_up(self, book: LeaseBook, clock: Clock) -> None:
        book.renew(A)

        clock.advance(25)

        assert book.should_exit(exit_grace=10, startup_grace=30) is False

    def test_after_the_last_release_it_waits_the_exit_grace(
        self, book: LeaseBook, clock: Clock
    ) -> None:
        book.renew(A)
        clock.advance(5)
        book.release(A)

        clock.advance(9.5)
        assert book.should_exit(exit_grace=10, startup_grace=30) is False

        clock.advance(0.5)
        assert book.should_exit(exit_grace=10, startup_grace=30) is True

    def test_the_longer_wait_of_a_new_web_ui_ends_with_its_first_lease(
        self, book: LeaseBook, clock: Clock
    ) -> None:
        book.renew(A)
        book.release(A)

        clock.advance(10)

        assert book.should_exit(exit_grace=10, startup_grace=30) is True

    def test_a_lease_that_ends_by_itself_starts_the_wait_at_its_end(
        self, book: LeaseBook, clock: Clock
    ) -> None:
        # Nobody looks at the book between the end of the lease (30 s) and the check (45 s).
        # The wait counts from the end, so 15 s without a lease is enough.
        book.renew(A)

        clock.advance(45)

        assert book.should_exit(exit_grace=10, startup_grace=30) is True

    def test_a_lease_that_ended_a_moment_ago_does_not_end_the_wait_yet(
        self, book: LeaseBook, clock: Clock
    ) -> None:
        book.renew(A)

        clock.advance(39.5)

        assert book.should_exit(exit_grace=10, startup_grace=30) is False

    def test_a_new_lease_in_the_gap_starts_the_wait_over(
        self, book: LeaseBook, clock: Clock
    ) -> None:
        book.renew(A)
        book.release(A)
        clock.advance(9)
        book.renew(B)
        book.release(B)

        clock.advance(9.5)
        assert book.should_exit(exit_grace=10, startup_grace=30) is False

        clock.advance(0.5)
        assert book.should_exit(exit_grace=10, startup_grace=30) is True

    def test_one_lease_left_is_enough_to_stay(
        self, book: LeaseBook, clock: Clock
    ) -> None:
        book.renew(A)
        book.renew(B)
        book.release(A)

        clock.advance(25)

        assert book.should_exit(exit_grace=10, startup_grace=30) is False


class TestALimitOnLeases:
    def _fill(self, book: LeaseBook) -> None:
        for number in range(MAX_LEASES):
            book.renew(f"holder-{number:04d}")

    def test_a_full_book_turns_a_new_holder_away(self, book: LeaseBook) -> None:
        self._fill(book)

        with pytest.raises(TooManyLeases):
            book.renew("holder-new1")

        assert book.live_count() == MAX_LEASES

    def test_a_full_book_still_renews_the_holders_it_has(self, book: LeaseBook) -> None:
        self._fill(book)

        assert book.renew("holder-0000") == MAX_LEASES

    def test_ended_leases_make_room(self, book: LeaseBook, clock: Clock) -> None:
        self._fill(book)
        clock.advance(31)

        assert book.renew("holder-new1") == 1


class TestHolderNames:
    @pytest.mark.parametrize(
        "name",
        ["12345678", "a" * 64, "A1_b-2c3", "0123456789abcdef0123456789abcdef"],
    )
    def test_these_are_names(self, name: str) -> None:
        assert HOLDER_PATTERN.fullmatch(name)

    @pytest.mark.parametrize(
        "name",
        [
            "",
            "short",
            "a" * 65,
            "has space",
            "line\nbreak",
            "a/b/c/d/e/f",
            "名字名字名字名字名字",
        ],
    )
    def test_these_are_not(self, name: str) -> None:
        assert not HOLDER_PATTERN.fullmatch(name)


class TestWatchingTheBook:
    def test_it_calls_back_once_when_nobody_uses_the_web_ui(
        self, book: LeaseBook, clock: Clock
    ) -> None:
        book.renew(A)
        called = threading.Event()
        calls: list[int] = []

        def on_unused() -> None:
            calls.append(1)
            called.set()

        watcher = threading.Thread(
            target=watch_until_unused,
            args=(book, threading.Event(), on_unused),
            kwargs={"interval": 0.01},
            daemon=True,
        )
        watcher.start()

        assert not called.wait(0.15)

        # The clock moves in the steps of a real watcher. One jump of 100 s would look like a
        # sleep of the computer, and the book forgives a sleep.
        for _ in range(60):
            clock.advance(CHECK_INTERVAL_SECONDS)
            if called.wait(0.02):
                break

        assert called.is_set()
        watcher.join(5)
        assert not watcher.is_alive()
        assert calls == [1]

    def test_it_ends_without_a_call_when_told_to_stop(self, book: LeaseBook) -> None:
        stop = threading.Event()
        stop.set()
        calls: list[int] = []

        watch_until_unused(book, stop, lambda: calls.append(1), interval=0.01)

        assert calls == []

    def test_a_stop_during_the_wait_ends_it_without_a_call(
        self, book: LeaseBook, clock: Clock
    ) -> None:
        book.renew(A)
        stop = threading.Event()
        calls: list[int] = []
        watcher = threading.Thread(
            target=watch_until_unused,
            args=(book, stop, lambda: calls.append(1)),
            kwargs={"interval": 0.01},
            daemon=True,
        )
        watcher.start()

        stop.set()
        watcher.join(5)
        clock.advance(100)

        assert not watcher.is_alive()
        assert calls == []


class SteppingStop:
    """A stand-in for the stop signal. A wait moves the fake clock and does not sleep."""

    def __init__(
        self,
        clock: Clock,
        ticks: int,
        *,
        before_tick: Callable[[int], None] | None = None,
    ) -> None:
        self._clock = clock
        self._ticks_left = ticks
        self._tick = 0
        self._before_tick = before_tick

    def wait(self, timeout: float) -> bool:
        if self._ticks_left == 0:
            return True
        self._ticks_left -= 1
        self._tick += 1
        if self._before_tick is not None:
            self._before_tick(self._tick)
        self._clock.advance(timeout)
        return False


def _watch(
    book: LeaseBook, stop: SteppingStop, on_unused: Callable[[], bool | None]
) -> None:
    watch_until_unused(
        book,
        cast(threading.Event, stop),
        on_unused,
        interval=CHECK_INTERVAL_SECONDS,
    )


class TestAFrozenGap:
    """A computer that sleeps freezes every process. Some clocks run on during the sleep."""

    def test_a_long_silence_between_two_checks_starts_the_leases_again(
        self, book: LeaseBook, clock: Clock
    ) -> None:
        book.renew(A)
        book.forgive_a_frozen_gap()
        clock.advance(3600)

        assert book.forgive_a_frozen_gap() is True

        assert book.live_count() == 1
        assert book.should_exit() is False

    def test_the_forgiven_lease_ends_after_a_full_lease_time_without_a_renewal(
        self, book: LeaseBook, clock: Clock
    ) -> None:
        book.renew(A)
        clock.advance(3600)
        book.forgive_a_frozen_gap()

        clock.advance(29)
        assert book.live_count() == 1

        clock.advance(2)
        assert book.live_count() == 0

    def test_the_usual_pause_between_checks_is_not_a_gap(
        self, book: LeaseBook, clock: Clock
    ) -> None:
        book.renew(A)

        answers = []
        for _ in range(10):
            clock.advance(CHECK_INTERVAL_SECONDS)
            answers.append(book.forgive_a_frozen_gap())

        assert answers == [False] * 10

    def test_the_limit_is_the_longest_pause_that_is_not_a_gap(
        self, book: LeaseBook, clock: Clock
    ) -> None:
        clock.advance(FROZEN_GAP_SECONDS)
        assert book.forgive_a_frozen_gap() is False

        clock.advance(FROZEN_GAP_SECONDS + 0.5)
        assert book.forgive_a_frozen_gap() is True

    def test_a_gap_restarts_the_wait_of_a_book_without_leases(
        self, book: LeaseBook, clock: Clock
    ) -> None:
        book.renew(A)
        book.release(A)
        clock.advance(3600)

        assert book.forgive_a_frozen_gap() is True

        assert book.should_exit() is False
        clock.advance(WEB_UI_EXIT_GRACE_SECONDS)
        assert book.should_exit() is True


class TestWatchingAcrossSurprises:
    def test_it_keeps_watching_after_a_call_that_declined_to_exit(
        self, book: LeaseBook, clock: Clock
    ) -> None:
        # A new holder takes a lease between the check and the exit. That lease ends later.
        calls: list[int] = []

        def on_unused() -> bool:
            calls.append(1)
            if len(calls) == 1:
                book.renew(B)
                return False
            return True

        _watch(book, SteppingStop(clock, ticks=200), on_unused)

        assert len(calls) == 2

    def test_a_call_that_answers_nothing_ends_the_watch(
        self, book: LeaseBook, clock: Clock
    ) -> None:
        calls: list[int] = []

        _watch(book, SteppingStop(clock, ticks=200), lambda: calls.append(1))

        assert calls == [1]

    @staticmethod
    def _a_sleep_at_the_fifth_check(clock: Clock) -> Callable[[int], None]:
        def sleep(tick: int) -> None:
            if tick == 5:
                clock.advance(3600)

        return sleep

    def test_a_sleep_of_the_computer_does_not_end_a_lease(
        self, book: LeaseBook, clock: Clock
    ) -> None:
        book.renew(A)
        calls: list[int] = []
        stop = SteppingStop(
            clock, ticks=10, before_tick=self._a_sleep_at_the_fifth_check(clock)
        )

        _watch(book, stop, lambda: calls.append(1))

        assert calls == []
        assert book.live_count() == 1

    def test_a_holder_that_died_in_the_sleep_still_makes_the_web_ui_leave(
        self, book: LeaseBook, clock: Clock
    ) -> None:
        book.renew(A)
        calls: list[int] = []
        stop = SteppingStop(
            clock, ticks=40, before_tick=self._a_sleep_at_the_fifth_check(clock)
        )

        _watch(book, stop, lambda: calls.append(1))

        assert calls == [1]

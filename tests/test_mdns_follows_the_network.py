"""``ai.local`` has to keep working after the computer moves to another network.

``zeroconf.Zeroconf()`` binds its sockets and joins the multicast group once, when it is built. It
does not follow a Wi-Fi switch, a cable that is plugged in or out, a new IP address, or a night of
sleep. The record that the Web UI published at start then points to an address the computer no
longer has, or is not answered at all, and ``ai.local`` stays dead until the service restarts.

``MdnsMixin`` now watches the network in a second background thread (``watch_network``) and
publishes again (``_refresh_mdns``): it withdraws the old record, closes that ``Zeroconf`` and builds
a new one for the network it finds then.

What the tests pin:

* the loop: it stays quiet while nothing changes, acts only on a picture that held still for two
  looks, spaces its refreshes, notices sleep with either clock, does not take a slow refresh for
  sleep, retries what did not work with growing gaps up to a cap and never gives up, starts over on a
  new network or a wake, and survives a refresh or a snapshot that raises;
* the publisher: a refresh withdraws before it publishes, publishes the address of the network it
  finds, keeps the settings the service started with, tells the loop whether another try is worth it
  (a missing network, a ``Zeroconf()`` that cannot start and a refused registration are; a bad
  setting is not), says why a try failed only for the first few failures of a run, and closes the
  ``Zeroconf`` it built when the service is already stopping;
* the thread: it starts only when mDNS is on, waits for the first publish, leaves when nothing was
  published, and ``_stop_mdns`` ends it;
* the whole chain on real threads and a fast clock;
* ``run()`` starts it; the setting, the template and both guides say what the code does.
"""

from __future__ import annotations

import functools
import logging
import socket
import threading
import time
import tomllib
from collections.abc import Callable, Generator
from contextlib import contextmanager
from itertools import pairwise
from pathlib import Path
from typing import Any, NamedTuple
from unittest.mock import MagicMock, patch

import pytest
import zeroconf

from ai_intervention_agent import web_ui, web_ui_mdns
from ai_intervention_agent import web_ui_mdns_utils as utils
from ai_intervention_agent.shared_types import MdnsSectionConfig
from ai_intervention_agent.web_ui_mdns import MdnsMixin
from ai_intervention_agent.web_ui_mdns_utils import (
    MdnsOutcome,
    NetworkSnapshot,
    mdns_auto_refresh,
    watch_network,
)

REPO_ROOT = Path(__file__).resolve().parent.parent
SRC = REPO_ROOT / "src" / "ai_intervention_agent"
DOCS = REPO_ROOT / "docs"

INTERVAL = utils.MDNS_WATCH_INTERVAL_SECONDS
HOME = NetworkSnapshot("192.168.1.10", ("192.168.1.10",))
OFFICE = NetworkSnapshot("10.20.30.40", ("10.20.30.40",))
HOME_AND_OFFICE = NetworkSnapshot("192.168.1.10", ("10.20.30.40", "192.168.1.10"))
OFFLINE = NetworkSnapshot(None, ())
UTILS_LOGGER = "ai_intervention_agent.web_ui_mdns_utils"
MIXIN_LOGGER = "ai_intervention_agent.web_ui_mdns"


# ---------------------------------------------------------------- a simulated world


class Call(NamedTuple):
    tick: int
    reason: str
    time: float


class World:
    """The clocks, the network and the publication that ``watch_network`` sees.

    One tick is one ``interval`` of the watcher. ``at[n]`` runs at the start of tick ``n``, before
    the watcher looks: that is where a test changes the network or lets the computer sleep.
    ``refresh`` behaves like the publisher: a refresh that finds an address publishes it, one that
    does not leaves a failed publication behind, and both write down the network they saw.
    """

    def __init__(
        self,
        network: NetworkSnapshot,
        *,
        kind: str = "published",
        basis: NetworkSnapshot | None = None,
        refresh_takes: float = 2.0,
        ticks: int = 1200,
        outcome: Callable[[int, str], MdnsOutcome] | None = None,
    ) -> None:
        self.mono = 5_000.0
        self.wall = 1_800_000_000.0
        self.network = network
        self.kind = kind
        self.basis: NetworkSnapshot | None = (
            network if kind == "published" and basis is None else basis
        )
        self.refresh_takes = refresh_takes
        self.max_ticks = ticks
        self.outcome = outcome
        self.tick = 0
        self.at: dict[int, Callable[[], None]] = {}
        self.calls: list[Call] = []
        self.snapshot_fails = False

    def snapshot(self) -> NetworkSnapshot:
        if self.snapshot_fails:
            raise OSError("the interface list is not readable just now")
        return self.network

    def phase(self) -> tuple[Any, NetworkSnapshot | None]:
        return self.kind, self.basis

    def refresh(self, reason: str) -> MdnsOutcome:
        self.calls.append(Call(self.tick, reason, self.mono))
        self.mono += self.refresh_takes
        self.wall += self.refresh_takes
        if self.outcome is not None:
            result = self.outcome(len(self.calls), reason)
        else:
            result = "published" if self.network.publish_ip else "retry"
        if result == "published":
            self.kind, self.basis = "published", self.network
        elif result == "retry":
            self.kind, self.basis = "failed", self.network
        else:
            self.kind, self.basis = "idle", None
        return result

    def sleep_for(
        self, seconds: float, *, wall: bool = True, mono: bool = False
    ) -> None:
        if wall:
            self.wall += seconds
        if mono:
            self.mono += seconds

    def move_to(self, network: NetworkSnapshot) -> Callable[[], None]:
        def move() -> None:
            self.network = network

        return move

    def run(self) -> int:
        """Run the watcher until the ticks are used up; returns the tick it ended at."""
        watch_network(
            self.snapshot,
            self.phase,
            self.refresh,
            Ticks(self),
            interval=INTERVAL,
            clock=lambda: self.mono,
            wall_clock=lambda: self.wall,
        )
        return self.tick


class Ticks(threading.Event):
    """A stop event that the test drives: each ``wait`` is one tick of the watcher."""

    def __init__(self, world: World) -> None:
        super().__init__()
        self.world = world

    def wait(self, timeout: float | None = None) -> bool:
        world = self.world
        world.tick += 1
        if world.tick > world.max_ticks:
            return True
        step = INTERVAL if timeout is None else timeout
        world.mono += step
        world.wall += step
        action = world.at.get(world.tick)
        if action is not None:
            action()
        return False


class Collect(logging.Handler):
    def __init__(self) -> None:
        super().__init__(logging.WARNING)
        self.records: list[logging.LogRecord] = []

    def emit(self, record: logging.LogRecord) -> None:
        self.records.append(record)


@contextmanager
def warnings_of(name: str) -> Generator[list[logging.LogRecord]]:
    handler = Collect()
    target = logging.getLogger(name)
    level = target.level
    target.setLevel(logging.WARNING)
    target.addHandler(handler)
    try:
        yield handler.records
    finally:
        target.removeHandler(handler)
        target.setLevel(level)


def gaps(calls: list[Call], refresh_takes: float = 2.0) -> list[float]:
    """The time between the end of one refresh and the start of the next."""
    return [
        later.time - (earlier.time + refresh_takes)
        for earlier, later in pairwise(calls)
    ]


def scripted(
    *outcomes: MdnsOutcome, then: MdnsOutcome
) -> Callable[[int, str], MdnsOutcome]:
    """A ``World`` outcome: the given results in order, then ``then`` for ever."""
    remaining = iter(outcomes)
    return lambda number, reason: next(remaining, then)


# ---------------------------------------------------------------- the loop: quiet


class TestItStaysQuietWhileNothingChanges:
    def test_an_hour_on_the_same_network_refreshes_nothing(self) -> None:
        world = World(HOME)
        world.run()
        assert world.calls == []

    def test_a_network_that_flaps_and_settles_back_is_left_alone(self) -> None:
        world = World(HOME)
        world.at[5] = world.move_to(OFFICE)
        world.at[6] = world.move_to(HOME)
        world.run()
        assert world.calls == []

    def test_a_picture_that_never_holds_still_is_never_acted_on(self) -> None:
        world = World(HOME)
        for tick in range(5, 60):
            world.at[tick] = world.move_to(OFFICE if tick % 2 else HOME_AND_OFFICE)
        world.at[60] = world.move_to(HOME)
        world.run()
        assert world.calls == []

    def test_nothing_published_and_nothing_tried_means_nothing_to_do(self) -> None:
        world = World(HOME, kind="idle")
        world.at[5] = world.move_to(OFFICE)
        world.at[10] = lambda: world.sleep_for(3600)
        world.run()
        assert world.calls == []

    def test_a_snapshot_that_cannot_be_read_is_skipped(self) -> None:
        world = World(HOME)

        def break_snapshot() -> None:
            world.snapshot_fails = True

        def repair_snapshot() -> None:
            world.snapshot_fails = False

        world.at[3] = break_snapshot
        world.at[8] = repair_snapshot
        world.at[20] = world.move_to(OFFICE)
        world.run()
        assert [call.reason for call in world.calls] == ["network"]


# ---------------------------------------------------------------- the loop: follows the network


class TestItFollowsTheNetwork:
    def test_a_new_network_is_published_once_it_has_held_still_for_two_looks(
        self,
    ) -> None:
        world = World(HOME)
        world.at[5] = world.move_to(OFFICE)
        world.run()

        assert [(call.tick, call.reason) for call in world.calls] == [(6, "network")]
        assert world.phase() == ("published", OFFICE)

    def test_it_is_quiet_again_after_the_refresh(self) -> None:
        world = World(HOME)
        world.at[5] = world.move_to(OFFICE)
        world.run()
        assert len(world.calls) == 1

    def test_an_extra_interface_alone_is_a_change(self) -> None:
        world = World(HOME)
        world.at[5] = world.move_to(HOME_AND_OFFICE)
        world.run()
        assert [call.reason for call in world.calls] == ["network"]
        assert world.phase() == ("published", HOME_AND_OFFICE)

    def test_losing_the_network_withdraws_the_record_and_its_return_publishes_again(
        self,
    ) -> None:
        world = World(HOME)
        world.at[5] = world.move_to(OFFLINE)
        world.at[50] = world.move_to(HOME)
        world.run()

        assert [call.reason for call in world.calls] == ["network", "retry"]
        assert world.calls[0].tick == 6
        assert world.calls[1].tick > 50, "it tried while there was no network at all"
        assert world.phase() == ("published", HOME)

    def test_two_changes_close_together_are_spaced(self) -> None:
        world = World(HOME)
        world.at[5] = world.move_to(OFFICE)
        world.at[8] = world.move_to(HOME)
        world.run()

        assert [call.reason for call in world.calls] == ["network", "network"]
        (gap,) = gaps(world.calls)
        assert gap >= utils.MDNS_MIN_REFRESH_SPACING_SECONDS
        assert world.phase() == ("published", HOME)

    def test_it_never_refreshes_more_often_than_the_spacing_says(self) -> None:
        world = World(HOME, ticks=600)
        for tick in range(5, 600, 4):
            world.at[tick] = world.move_to(
                OFFICE if (tick // 4) % 2 else HOME_AND_OFFICE
            )
        world.run()

        assert len(world.calls) > 3
        assert min(gaps(world.calls)) >= utils.MDNS_MIN_REFRESH_SPACING_SECONDS


# ---------------------------------------------------------------- the loop: sleep


class TestItNoticesSleep:
    def test_a_nap_on_a_clock_that_stops_in_sleep_still_counts(self) -> None:
        """macOS and Linux stop the monotonic clock in sleep; the wall clock goes on."""
        world = World(HOME)
        world.at[5] = lambda: world.sleep_for(3600, wall=True, mono=False)
        world.run()

        assert [(call.tick, call.reason) for call in world.calls] == [(6, "wake")]

    def test_a_nap_that_both_clocks_see_counts_once(self) -> None:
        world = World(HOME)
        world.at[5] = lambda: world.sleep_for(3600, wall=True, mono=True)
        world.run()

        assert [call.reason for call in world.calls] == ["wake"]

    def test_a_jump_of_the_monotonic_clock_alone_counts(self) -> None:
        world = World(HOME)
        world.at[5] = lambda: world.sleep_for(3600, wall=False, mono=True)
        world.run()

        assert [call.reason for call in world.calls] == ["wake"]

    def test_the_wall_clock_set_backwards_is_not_a_sleep(self) -> None:
        world = World(HOME)
        world.at[5] = lambda: world.sleep_for(-3600)
        world.run()

        assert world.calls == []

    def test_a_pause_a_little_shorter_than_the_limit_is_not_a_sleep(self) -> None:
        world = World(HOME)
        pause = utils.MDNS_FROZEN_GAP_SECONDS - INTERVAL - 1.0
        world.at[5] = lambda: world.sleep_for(pause, wall=True, mono=True)
        world.run()

        assert world.calls == []

    def test_a_refresh_that_takes_long_is_not_taken_for_sleep(self) -> None:
        """The refresh itself may take longer than the frozen gap: it must not call itself back."""
        world = World(HOME, refresh_takes=utils.MDNS_FROZEN_GAP_SECONDS + 5)
        world.at[5] = world.move_to(OFFICE)
        world.run()

        assert [call.reason for call in world.calls] == ["network"]

    def test_a_wake_that_comes_with_a_new_network_is_one_refresh(self) -> None:
        world = World(HOME)

        def wake_somewhere_else() -> None:
            world.sleep_for(3600)
            world.network = OFFICE

        world.at[5] = wake_somewhere_else
        world.run()

        assert len(world.calls) == 1
        assert world.phase() == ("published", OFFICE)

    def test_waking_up_without_a_network_withdraws_the_stale_record_and_waits(
        self,
    ) -> None:
        world = World(HOME)

        def wake_offline() -> None:
            world.sleep_for(3600)
            world.network = OFFLINE

        world.at[5] = wake_offline
        world.at[40] = world.move_to(HOME)
        world.run()

        assert [call.reason for call in world.calls] == ["network", "retry"]
        assert world.calls[1].tick > 40
        assert world.phase() == ("published", HOME)

    def test_a_wake_waits_for_an_address_before_it_refreshes(self) -> None:
        """Waking up offline with nothing to compare against must not refresh into the void."""
        world = World(OFFLINE, kind="failed", basis=OFFLINE)
        world.at[5] = lambda: world.sleep_for(3600)
        world.at[40] = world.move_to(HOME)
        world.run()

        assert [call.reason for call in world.calls] == ["wake"]
        assert world.calls[0].tick > 40


# ---------------------------------------------------------------- the loop: what did not work


class TestItRetriesWhatDidNotWork:
    def test_a_first_publish_that_found_no_network_is_made_when_an_address_shows_up(
        self,
    ) -> None:
        world = World(OFFLINE, kind="failed", basis=OFFLINE)
        world.at[10] = world.move_to(HOME)
        world.run()

        assert [call.reason for call in world.calls] == ["retry"]
        assert world.calls[0].tick > 10
        assert world.phase() == ("published", HOME)

    def test_it_waits_for_a_network_without_trying(self) -> None:
        world = World(OFFLINE, kind="failed", basis=OFFLINE)
        world.run()

        assert world.calls == []

    def test_it_retries_with_growing_gaps_up_to_a_cap_and_never_gives_up(self) -> None:
        world = World(
            HOME,
            kind="failed",
            basis=HOME,
            outcome=scripted(then="retry"),
            ticks=3000,
        )
        with warnings_of(UTILS_LOGGER) as records:
            world.run()

        assert {call.reason for call in world.calls} == {"retry"}
        assert len(world.calls) > utils.MDNS_QUIET_AFTER_FAILURES + 5, (
            "it was still trying two and a half hours after the first failure"
        )
        wanted = [
            min(utils.MDNS_RETRY_FIRST_SECONDS * 2**step, utils.MDNS_RETRY_MAX_SECONDS)
            for step in range(len(world.calls) - 1)
        ]
        for gap, floor in zip(gaps(world.calls), wanted, strict=True):
            assert floor <= gap <= floor + 2 * INTERVAL
        assert wanted[-1] == utils.MDNS_RETRY_MAX_SECONDS, (
            "the last gaps are the capped ones"
        )
        said = [r.getMessage() for r in records if "没发布成" in r.getMessage()]
        assert len(said) == 1, "the loop speaks once, not on every look"
        assert "还会继续试" in said[0]
        assert "不再提示" in said[0]

    def test_the_cap_is_reached_and_is_not_lower_than_the_last_doubling(self) -> None:
        """The numbers the guides give: 10, 20, 40, 80, 160, 320 seconds, then every 10 minutes."""
        assert _the_gaps_that_grow() == [10, 20, 40, 80, 160, 320]
        assert utils.MDNS_RETRY_MAX_SECONDS == 600.0

    def test_a_new_network_during_the_slow_retries_is_tried_at_once(self) -> None:
        world = World(HOME, kind="failed", basis=HOME, ticks=2000)
        world.outcome = lambda number, reason: (
            "published" if world.network is OFFICE else "retry"
        )
        world.at[1000] = world.move_to(OFFICE)
        world.run()

        before = [call for call in world.calls if call.tick <= 1000]
        after = [call for call in world.calls if call.tick > 1000]
        assert len(before) > utils.MDNS_QUIET_AFTER_FAILURES, (
            "it was in the slow retries"
        )
        assert before[-1].tick < 1000 - 20, "the next timer was far off"
        assert len(after) == 1
        assert after[0].tick <= 1000 + 4, "a new network does not wait for the timer"
        assert world.phase() == ("published", OFFICE)

    def test_waking_up_during_the_slow_retries_is_tried_at_once(self) -> None:
        world = World(HOME, kind="failed", basis=HOME, ticks=2000)
        world.outcome = lambda number, reason: (
            "published" if reason == "wake" else "retry"
        )
        world.at[1000] = lambda: world.sleep_for(3600)
        world.run()

        before = [call for call in world.calls if call.tick <= 1000]
        after = [call for call in world.calls if call.tick > 1000]
        assert len(before) > utils.MDNS_QUIET_AFTER_FAILURES
        assert before[-1].tick < 1000 - 20, "the next timer was far off"
        assert [call.reason for call in after] == ["wake"]
        assert after[0].tick <= 1000 + 4
        assert world.phase() == ("published", HOME)

    def test_the_gaps_start_from_the_first_again_after_a_wake(self) -> None:
        world = World(HOME, kind="failed", basis=HOME, ticks=2000)
        world.outcome = lambda number, reason: "retry"
        world.at[1000] = lambda: world.sleep_for(3600)
        world.run()

        woke = next(i for i, call in enumerate(world.calls) if call.reason == "wake")
        later = gaps(world.calls[woke:])
        first = utils.MDNS_RETRY_FIRST_SECONDS
        assert first <= later[0] <= first + 2 * INTERVAL
        assert 2 * first <= later[1] <= 2 * first + 2 * INTERVAL

    def test_a_success_starts_the_gaps_from_the_first_again(self) -> None:
        """Two failures, a success, then trouble on a new network: the gaps are the short ones again."""
        world = World(
            HOME,
            kind="failed",
            basis=HOME,
            outcome=scripted("retry", "retry", "published", then="retry"),
        )
        world.at[600] = world.move_to(OFFICE)
        world.run()

        after = [call for call in world.calls if call.tick > 600]
        assert len(after) > 4
        first = utils.MDNS_RETRY_FIRST_SECONDS
        for gap, floor in zip(
            gaps(after)[:3], (first, 2 * first, 4 * first), strict=True
        ):
            assert floor <= gap <= floor + 2 * INTERVAL

    def test_a_refresh_that_raises_is_survived_and_counted_as_a_failure(self) -> None:
        def explode(number: int, reason: str) -> MdnsOutcome:
            raise RuntimeError(f"bug no. {number} ({reason})")

        world = World(HOME, outcome=explode, ticks=3000)
        world.at[5] = world.move_to(OFFICE)
        with warnings_of(UTILS_LOGGER) as records:
            world.run()

        assert len(world.calls) > utils.MDNS_QUIET_AFTER_FAILURES + 3, (
            "it goes on trying"
        )
        said = [r for r in records if "刷新抛出异常" in r.getMessage()]
        assert len(said) == utils.MDNS_QUIET_AFTER_FAILURES, (
            "the first few are said; the later ones are not repeated every ten minutes"
        )

    def test_a_refresh_that_raises_once_is_tried_again(self) -> None:
        attempts = {"count": 0}

        def explode_once(number: int, reason: str) -> MdnsOutcome:
            attempts["count"] += 1
            if attempts["count"] == 1:
                raise RuntimeError("once")
            return "published"

        world = World(HOME, outcome=explode_once)
        world.at[5] = world.move_to(OFFICE)
        world.run()

        assert [call.reason for call in world.calls] == ["network", "network"]
        assert world.phase() == ("published", OFFICE)

    def test_off_ends_the_loop(self) -> None:
        world = World(HOME, outcome=scripted(then="off"))
        world.at[5] = world.move_to(OFFICE)
        ended_at = world.run()

        assert len(world.calls) == 1
        assert ended_at < world.max_ticks

    def test_a_stop_that_is_already_set_ends_it_at_once(self) -> None:
        world = World(HOME)
        world.at[1] = world.move_to(OFFICE)
        stop = threading.Event()
        stop.set()

        watch_network(
            world.snapshot,
            world.phase,
            world.refresh,
            stop,
            interval=INTERVAL,
            clock=lambda: world.mono,
            wall_clock=lambda: world.wall,
        )

        assert world.calls == []

    def test_a_published_service_with_no_picture_to_compare_is_left_alone(
        self,
    ) -> None:
        world = World(HOME, kind="published", basis=None)
        world.basis = None
        world.at[5] = world.move_to(OFFICE)
        world.run()

        assert world.calls == []


# ---------------------------------------------------------------- the helpers


class TestTheHelpers:
    @pytest.mark.parametrize(
        "value",
        [True, "true", "TRUE", " yes ", "on", "1", 1, "auto", None, "", "maybe", 2],
    )
    def test_auto_refresh_is_on_unless_it_is_clearly_off(self, value: Any) -> None:
        assert mdns_auto_refresh(value) is True

    @pytest.mark.parametrize(
        "value", [False, "false", "False", " OFF ", "0", "no", "disabled", 0]
    )
    def test_auto_refresh_clearly_off(self, value: Any) -> None:
        assert mdns_auto_refresh(value) is False

    def test_the_words_for_off_are_the_ones_mdns_enabled_reads(self) -> None:
        for word in sorted(utils._MDNS_OFF_WORDS):
            assert mdns_auto_refresh(word) is False
            assert utils.mdns_enabled(word, "0.0.0.0") is False

    def test_the_addresses_are_the_physical_ones_in_order(self) -> None:
        asked: list[bool] = []

        def listing(prefer_physical: bool = True) -> list[str]:
            asked.append(prefer_physical)
            return ["192.168.1.10", "10.20.30.40", "172.16.0.9"]

        with patch.object(utils, "_list_non_loopback_ipv4", side_effect=listing):
            addresses = utils.network_addresses()

        assert addresses == ("10.20.30.40", "172.16.0.9", "192.168.1.10")
        assert asked == [True]

    def test_two_equal_pictures_are_equal_and_a_changed_one_is_not(self) -> None:
        assert NetworkSnapshot("1.1.1.1", ("1.1.1.1",)) == NetworkSnapshot(
            "1.1.1.1", ("1.1.1.1",)
        )
        assert HOME != HOME_AND_OFFICE
        assert HOME != OFFICE
        assert OFFLINE != HOME


# ---------------------------------------------------------------- the publisher


PUBLISH_IP = HOME.publish_ip
assert PUBLISH_IP is not None


class Host(MdnsMixin):
    """The part of ``WebFeedbackUI`` that the mDNS mixin reads and writes."""

    def __init__(self, **settings: Any) -> None:
        self.host = "0.0.0.0"
        self.port = 8081
        self._mdns_zeroconf = None
        self._mdns_service_info = None
        self._mdns_hostname = None
        self._mdns_publish_ip = None
        self._mdns_thread = None
        self.settings: dict[str, Any] = {
            "enabled": True,
            "hostname": "ai.local",
            "service_name": "AI Intervention Agent",
            **settings,
        }
        self.config_reads = 0

    def _get_mdns_config(self) -> dict[str, Any]:
        self.config_reads += 1
        return dict(self.settings)


class Zeroconfs:
    """A stand-in for the ``Zeroconf`` class: no socket, and it remembers each one it made."""

    def __init__(self) -> None:
        self.made: list[MagicMock] = []
        self.order: list[str] = []
        self.fail: Exception | None = None
        self.register_fails: Exception | None = None

    def __call__(self, *args: Any, **kwargs: Any) -> MagicMock:
        if self.fail is not None:
            raise self.fail
        instance = MagicMock(name=f"zeroconf-{len(self.made) + 1}")
        number = len(self.made) + 1
        self.order.append(f"new-{number}")

        def register(info: Any, **_: Any) -> None:
            if self.register_fails is not None:
                raise self.register_fails
            self.order.append(f"register-{number}")

        instance.register_service.side_effect = register
        instance.unregister_service.side_effect = lambda info: self.order.append(
            f"unregister-{number}"
        )
        instance.close.side_effect = lambda: self.order.append(f"close-{number}")
        self.made.append(instance)
        return instance


class Network:
    """What the mixin sees of the network; a test changes it between calls."""

    def __init__(self, picture: NetworkSnapshot) -> None:
        self.picture = picture

    def detect(self, bind_interface: str) -> str | None:
        return self.picture.publish_ip

    def addresses(self) -> tuple[str, ...]:
        return self.picture.addresses


@contextmanager
def a_world(
    picture: NetworkSnapshot = HOME,
) -> Generator[tuple[Network, Zeroconfs]]:
    network = Network(picture)
    zeroconfs = Zeroconfs()
    with (
        patch.object(web_ui_mdns, "detect_best_publish_ipv4", network.detect),
        patch.object(web_ui_mdns, "network_addresses", network.addresses),
        patch.object(zeroconf, "Zeroconf", zeroconfs),
    ):
        yield network, zeroconfs


def registered_info(zeroconfs: Zeroconfs, number: int) -> Any:
    return zeroconfs.made[number - 1].register_service.call_args.args[0]


class TestPublishingAgain:
    def test_the_first_publish_remembers_the_network_it_was_made_for(self) -> None:
        host = Host()
        with a_world(HOME) as (_, zeroconfs):
            host._start_mdns_if_needed()

        assert host._mdns_zeroconf is zeroconfs.made[0]
        assert host._mdns_published_from == HOME
        assert host._mdns_phase() == ("published", HOME)

    def test_a_refresh_withdraws_the_old_record_before_it_publishes_the_new_one(
        self,
    ) -> None:
        host = Host()
        with a_world(HOME) as (network, zeroconfs):
            host._start_mdns_if_needed()
            network.picture = OFFICE
            outcome = host._refresh_mdns("network")

        assert outcome == "published"
        assert zeroconfs.order == [
            "new-1",
            "register-1",
            "unregister-1",
            "close-1",
            "new-2",
            "register-2",
        ]
        assert host._mdns_zeroconf is zeroconfs.made[1]

    def test_the_new_record_points_to_the_address_of_the_new_network(self) -> None:
        host = Host()
        with a_world(HOME) as (network, zeroconfs):
            host._start_mdns_if_needed()
            network.picture = OFFICE
            host._refresh_mdns("network")

        old, new = registered_info(zeroconfs, 1), registered_info(zeroconfs, 2)
        assert old.addresses == [socket.inet_aton("192.168.1.10")]
        assert new.addresses == [socket.inet_aton("10.20.30.40")]
        assert new.properties[b"publish_ip"] == b"10.20.30.40"
        assert host._mdns_publish_ip == "10.20.30.40"
        assert host._mdns_phase() == ("published", OFFICE)

    def test_the_old_zeroconf_is_unregistered_and_closed_once_each(self) -> None:
        host = Host()
        with a_world(HOME) as (network, zeroconfs):
            host._start_mdns_if_needed()
            first = zeroconfs.made[0]
            first_info = registered_info(zeroconfs, 1)
            network.picture = OFFICE
            host._refresh_mdns("wake")

        first.unregister_service.assert_called_once_with(first_info)
        first.close.assert_called_once_with()

    def test_a_refresh_keeps_the_settings_the_service_started_with(self) -> None:
        host = Host(hostname="first.local", service_name="First name")
        with a_world(HOME) as (network, zeroconfs):
            host._start_mdns_if_needed()
            reads = host.config_reads
            host.settings.update(
                hostname="second.local", service_name="Second name", enabled=False
            )
            network.picture = OFFICE
            outcome = host._refresh_mdns("network")

        assert outcome == "published"
        assert host.config_reads == reads, "a refresh must not read mdns.* again"
        info = registered_info(zeroconfs, 2)
        assert info.name == "First name._http._tcp.local."
        assert info.server == "first.local."
        assert host._mdns_hostname == "first.local"

    def test_a_new_start_reads_the_settings_again(self) -> None:
        host = Host(hostname="first.local")
        with a_world(HOME) as (_, zeroconfs):
            host._start_mdns_if_needed()
            host._teardown_mdns()
            host.settings["hostname"] = "second.local"
            host._start_mdns_if_needed()

        assert registered_info(zeroconfs, 2).server == "second.local."

    def test_a_refresh_without_a_network_leaves_nothing_published_and_asks_for_a_retry(
        self,
    ) -> None:
        host = Host()
        with a_world(HOME) as (network, zeroconfs):
            host._start_mdns_if_needed()
            network.picture = OFFLINE
            outcome = host._refresh_mdns("network")

        assert outcome == "retry"
        assert host._mdns_zeroconf is None
        assert host._mdns_service_info is None
        assert host._mdns_publish_ip is None
        assert host._mdns_phase() == ("failed", OFFLINE)
        zeroconfs.made[0].close.assert_called_once_with()
        assert len(zeroconfs.made) == 1, "no new Zeroconf without an address"

    def test_the_return_of_the_network_publishes_again(self) -> None:
        host = Host()
        with a_world(HOME) as (network, zeroconfs):
            host._start_mdns_if_needed()
            network.picture = OFFLINE
            host._refresh_mdns("network")
            network.picture = HOME
            outcome = host._refresh_mdns("retry")

        assert outcome == "published"
        assert host._mdns_phase() == ("published", HOME)
        assert len(zeroconfs.made) == 2

    def test_a_zeroconf_that_cannot_start_asks_for_a_retry(self) -> None:
        host = Host()
        with a_world(HOME) as (_, zeroconfs):
            zeroconfs.fail = OSError(98, "Address already in use")
            outcome = host._publish_mdns()

        assert outcome == "retry"
        assert host._mdns_phase() == ("failed", HOME)

    def test_a_refused_registration_closes_the_new_zeroconf_and_asks_for_a_retry(
        self,
    ) -> None:
        host = Host()
        with a_world(HOME) as (_, zeroconfs):
            zeroconfs.register_fails = RuntimeError("the socket is gone")
            outcome = host._publish_mdns()

        assert outcome == "retry"
        zeroconfs.made[0].close.assert_called_once_with()
        assert host._mdns_zeroconf is None
        assert host._mdns_phase() == ("failed", HOME)

    def test_a_name_taken_on_this_network_may_be_free_on_the_next(self) -> None:
        host = Host()
        with a_world(HOME) as (_, zeroconfs):
            zeroconfs.register_fails = zeroconf.NonUniqueNameException("taken")
            outcome = host._publish_mdns()

        assert outcome == "retry"
        zeroconfs.made[0].close.assert_called_once_with()
        assert host._mdns_phase() == ("failed", HOME)

    def test_a_success_after_a_failure_clears_the_failure(self) -> None:
        host = Host()
        with a_world(HOME) as (_, zeroconfs):
            zeroconfs.fail = OSError("not yet")
            assert host._publish_mdns() == "retry"
            zeroconfs.fail = None
            assert host._publish_mdns() == "published"

        assert host._mdns_failed_on is None
        assert host._mdns_phase() == ("published", HOME)

    def test_no_address_at_start_is_a_failure_worth_a_retry(self) -> None:
        host = Host()
        with a_world(OFFLINE):
            outcome = host._publish_mdns()

        assert outcome == "retry"
        assert host._mdns_phase() == ("failed", OFFLINE)

    @pytest.mark.parametrize(
        "settings, why",
        [
            ({"enabled": False}, "switched off"),
            ({"service_name": "x" * 64}, "a service name zeroconf refuses"),
            ({"service_name": "tab\tname"}, "a control character in the service name"),
        ],
        ids=lambda value: value if isinstance(value, str) else "",
    )
    def test_a_setting_that_will_not_get_better_is_not_retried(
        self, settings: dict[str, Any], why: str
    ) -> None:
        host = Host(**settings)
        with a_world(HOME) as (_, zeroconfs):
            outcome = host._publish_mdns()

        assert outcome == "off", why
        assert host._mdns_phase() == ("idle", None)
        assert zeroconfs.made == []

    def test_a_loopback_bind_is_not_retried(self) -> None:
        host = Host()
        host.host = "127.0.0.1"
        with a_world(HOME) as (_, zeroconfs):
            outcome = host._publish_mdns()

        assert outcome == "off"
        assert zeroconfs.made == []

    def test_a_missing_zeroconf_package_is_not_retried(self) -> None:
        host = Host()
        with a_world(HOME), patch.dict("sys.modules", {"zeroconf": None}):
            outcome = host._publish_mdns()

        assert outcome == "off"
        assert host._mdns_phase() == ("idle", None)

    def test_a_publication_that_finishes_after_the_stop_withdraws_itself(self) -> None:
        host = Host()
        host._mdns_stop = threading.Event()
        host._mdns_stop.set()
        with a_world(HOME) as (_, zeroconfs):
            outcome = host._publish_mdns()

        assert outcome == "off"
        assert host._mdns_zeroconf is None
        assert host._mdns_phase() == ("idle", None)
        zeroconfs.made[0].unregister_service.assert_called_once()
        zeroconfs.made[0].close.assert_called_once_with()

    def test_a_publication_that_is_already_up_is_left_alone(self) -> None:
        host = Host()
        with a_world(HOME) as (_, zeroconfs):
            assert host._publish_mdns() == "published"
            assert host._publish_mdns() == "published"

        assert len(zeroconfs.made) == 1

    def test_withdrawing_nothing_is_fine_and_leaves_no_state(self) -> None:
        host = Host()
        host._teardown_mdns()
        assert host._mdns_phase() == ("idle", None)

    def test_the_phase_needs_a_picture_to_call_a_publication_published(self) -> None:
        host = Host()
        host._mdns_zeroconf = MagicMock()
        assert host._mdns_phase() == ("idle", None)

    def test_withdrawing_survives_an_unregister_that_raises(self) -> None:
        host = Host()
        with a_world(HOME) as (_, zeroconfs):
            host._publish_mdns()
            zeroconfs.made[0].unregister_service.side_effect = OSError("no route")
            zeroconfs.made[0].close.side_effect = OSError("no route")
            host._teardown_mdns()

        assert host._mdns_zeroconf is None
        assert host._mdns_service_info is None
        assert host._mdns_hostname is None
        assert host._mdns_publish_ip is None
        assert host._mdns_published_from is None
        assert host._mdns_phase() == ("idle", None)

    def test_a_failed_refresh_is_not_noisy_in_the_log_when_it_succeeds(self) -> None:
        host = Host()
        with a_world(HOME) as (network, _), warnings_of(MIXIN_LOGGER) as records:
            host._publish_mdns()
            network.picture = OFFICE
            host._refresh_mdns("network")

        assert records == []


# ---------------------------------------------------------------- the log

QUIET = utils.MDNS_QUIET_AFTER_FAILURES

THE_WAYS_A_TRY_FAILS = [
    "zeroconf cannot start",
    "registration refused",
    "name taken",
]
"""The failures that are errors worth a WARNING or an ERROR. "No address" is not one: it is what
switching networks looks like, and ``TestAnEmptyNetworkIsNotAnError`` covers it."""


def break_the_publish(how: str, network: Network, zeroconfs: Zeroconfs) -> None:
    """Make every try fail the way ``how`` says (each of these asks the loop for a retry)."""
    if how == "zeroconf cannot start":
        zeroconfs.fail = OSError(98, "Address already in use")
    elif how == "registration refused":
        zeroconfs.register_fails = RuntimeError("the socket is gone")
    else:
        zeroconfs.register_fails = zeroconf.NonUniqueNameException("taken")


@contextmanager
def watching_the_log() -> Generator[dict[str, MagicMock]]:
    """The calls the publisher makes to its logger: a stand-in, because the real logger drops a
    line that repeats within five seconds, and a test that fails ten times in a row repeats it."""
    names = ("warning", "error", "debug")
    with (
        patch.object(web_ui_mdns.logger, names[0]) as warning,
        patch.object(web_ui_mdns.logger, names[1]) as error,
        patch.object(web_ui_mdns.logger, names[2]) as debug,
    ):
        yield {"warning": warning, "error": error, "debug": debug}


def loud(calls: dict[str, MagicMock]) -> int:
    return calls["warning"].call_count + calls["error"].call_count


class TestTheLogDoesNotFillUp:
    """A publish that keeps failing is tried every ten minutes, for as long as it takes: only the
    first few failures of a run say why, in the log and on the screen."""

    @pytest.mark.parametrize("how", THE_WAYS_A_TRY_FAILS)
    def test_the_first_failures_speak_and_the_later_ones_write_a_debug_line(
        self, how: str, capsys: pytest.CaptureFixture[str]
    ) -> None:
        host = Host()
        seen: list[tuple[int, bool, int]] = []
        with a_world(HOME) as (network, zeroconfs), watching_the_log() as calls:
            break_the_publish(how, network, zeroconfs)
            for _ in range(QUIET + 3):
                capsys.readouterr()
                before = (loud(calls), calls["debug"].call_count)
                assert host._publish_mdns() == "retry"
                seen.append(
                    (
                        loud(calls) - before[0],
                        bool(capsys.readouterr().out),
                        calls["debug"].call_count - before[1],
                    )
                )

        assert seen[:QUIET] == [(1, True, 0)] * QUIET, "the first failures say why"
        assert seen[QUIET:] == [(0, False, 1)] * 3, "later ones leave one debug line"
        assert host._mdns_failures == QUIET + 3
        assert host._mdns_phase()[0] == "failed", "and it is still tried again"

    def test_an_empty_network_says_so_at_info_and_then_goes_quiet(
        self, capsys: pytest.CaptureFixture[str]
    ) -> None:
        host = Host()
        seen: list[tuple[int, int, bool, int]] = []
        with (
            a_world(HOME) as (network, _),
            watching_the_log() as calls,
            patch.object(web_ui_mdns.logger, "info") as info,
        ):
            network.picture = OFFLINE
            for _ in range(QUIET + 3):
                capsys.readouterr()
                before = (loud(calls), info.call_count, calls["debug"].call_count)
                assert host._publish_mdns() == "retry"
                seen.append(
                    (
                        loud(calls) - before[0],
                        info.call_count - before[1],
                        bool(capsys.readouterr().out),
                        calls["debug"].call_count - before[2],
                    )
                )

        assert seen[:QUIET] == [(0, 1, True, 0)] * QUIET, (
            "an INFO line and a screen line"
        )
        assert seen[QUIET:] == [(0, 0, False, 1)] * 3, "later ones leave one debug line"
        assert host._mdns_phase()[0] == "failed", "and it is still tried again"

    def test_the_debug_line_still_has_the_reason(self) -> None:
        host = Host()
        with a_world(HOME) as (_, zeroconfs), watching_the_log() as calls:
            zeroconfs.fail = OSError(98, "Address already in use")
            for _ in range(QUIET + 1):
                host._publish_mdns()

        text = calls["debug"].call_args.args[0]
        assert "Address already in use" in text
        assert "Zeroconf" in text

    def test_a_success_after_a_long_failure_is_announced_as_ever(
        self, capsys: pytest.CaptureFixture[str]
    ) -> None:
        host = Host()
        with a_world(HOME) as (_, zeroconfs):
            zeroconfs.fail = OSError("not yet")
            for _ in range(QUIET + 2):
                host._publish_mdns()
            zeroconfs.fail = None
            capsys.readouterr()
            assert host._publish_mdns() == "published"

        assert "mDNS 已发布" in capsys.readouterr().out
        assert host._mdns_failures == 0

    def test_the_next_failures_after_a_success_speak_again(
        self, capsys: pytest.CaptureFixture[str]
    ) -> None:
        host = Host()
        with a_world(HOME) as (_, zeroconfs), watching_the_log() as calls:
            zeroconfs.fail = OSError("not yet")
            for _ in range(QUIET + 2):
                host._publish_mdns()
            zeroconfs.fail = None
            host._publish_mdns()
            host._teardown_mdns()
            zeroconfs.fail = OSError("again")
            capsys.readouterr()
            before = loud(calls)
            host._publish_mdns()

        assert loud(calls) - before == 1
        assert capsys.readouterr().out

    def test_a_new_network_makes_the_failures_speak_again(
        self, capsys: pytest.CaptureFixture[str]
    ) -> None:
        host = Host()
        with a_world(HOME) as (network, zeroconfs), watching_the_log() as calls:
            zeroconfs.fail = OSError("no")
            for _ in range(QUIET + 2):
                host._publish_mdns()
            quiet_for = loud(calls)
            network.picture = OFFICE
            capsys.readouterr()
            host._publish_mdns()

        assert quiet_for == QUIET
        assert loud(calls) - quiet_for == 1, "the failure on the new network is said"
        assert capsys.readouterr().out
        assert host._mdns_failures == 1

    def test_the_same_network_goes_on_quietly(self) -> None:
        host = Host()
        with a_world(HOME) as (_, zeroconfs), watching_the_log() as calls:
            zeroconfs.fail = OSError("no")
            for _ in range(QUIET + 5):
                host._publish_mdns()
            for reason in ("retry", "network"):
                host._refresh_mdns(reason)

        assert loud(calls) == QUIET

    def test_a_wake_makes_the_failures_speak_again(self) -> None:
        host = Host()
        with a_world(HOME) as (_, zeroconfs), watching_the_log() as calls:
            zeroconfs.fail = OSError("no")
            for _ in range(QUIET + 2):
                host._publish_mdns()
            before = loud(calls)
            assert host._refresh_mdns("wake") == "retry"

        assert loud(calls) - before == 1
        assert host._mdns_failures == 1

    def test_a_stopped_service_starts_its_next_run_with_a_clean_count(self) -> None:
        host = Host()
        with a_world(HOME) as (_, zeroconfs):
            zeroconfs.fail = OSError("no")
            for _ in range(QUIET + 2):
                host._publish_mdns()
            host._stop_mdns()

        assert host._mdns_failures == 0

    def test_a_setting_that_will_not_get_better_is_not_a_failure_to_count(self) -> None:
        host = Host(service_name="x" * 64)
        with a_world(HOME):
            assert host._publish_mdns() == "off"

        assert host._mdns_failures == 0

    def test_each_try_that_asks_for_a_retry_counts_once(self) -> None:
        host = Host()
        with a_world(OFFLINE):
            for number in range(1, 4):
                host._publish_mdns()
                assert host._mdns_failures == number


# ---------------------------------------------------------------- the thread


class Publisher:
    """A stand-in for the thread that makes the first publish: it runs until ``release``."""

    def __init__(self) -> None:
        self.gate = threading.Event()
        self.thread = threading.Thread(target=self.gate.wait, daemon=True)

    def start(self) -> threading.Thread:
        self.thread.start()
        return self.thread

    def release(self) -> None:
        self.gate.set()
        self.thread.join(timeout=5)


def wait_for(condition: Callable[[], bool], seconds: float = 5.0) -> bool:
    deadline = time.monotonic() + seconds
    while time.monotonic() < deadline:
        if condition():
            return True
        time.sleep(0.005)
    return condition()


class TestTheWatcherThread:
    def test_it_does_not_start_when_the_setting_is_off(self) -> None:
        host = Host(auto_refresh=False)
        host._start_mdns_auto_refresh()
        assert host._mdns_watch_thread is None
        assert host._mdns_stop is None

    @pytest.mark.parametrize("value", [False, "false", "off", "0", "no"])
    def test_every_way_to_say_off_keeps_it_off(self, value: Any) -> None:
        host = Host(auto_refresh=value)
        host._start_mdns_auto_refresh()
        assert host._mdns_watch_thread is None

    def test_it_does_not_start_when_mdns_is_off(self) -> None:
        host = Host(enabled=False)
        host._start_mdns_auto_refresh()
        assert host._mdns_watch_thread is None

    def test_it_does_not_start_on_a_loopback_bind(self) -> None:
        host = Host(enabled=True)
        host.host = "127.0.0.1"
        host._start_mdns_auto_refresh()
        assert host._mdns_watch_thread is None

    def test_it_starts_by_default_as_a_daemon_with_its_own_name(self) -> None:
        host = Host()
        publisher = Publisher()
        host._mdns_thread = publisher.start()
        try:
            host._start_mdns_auto_refresh()
            thread = host._mdns_watch_thread
            assert thread is not None
            assert thread.daemon is True
            assert thread.name == "ai-agent-mdns-watch"
            assert isinstance(host._mdns_stop, threading.Event)
        finally:
            publisher.release()
            host._stop_mdns()

    def test_a_second_start_does_not_start_a_second_thread(self) -> None:
        host = Host()
        publisher = Publisher()
        host._mdns_thread = publisher.start()
        try:
            host._start_mdns_auto_refresh()
            first = host._mdns_watch_thread
            host._start_mdns_auto_refresh()
            assert host._mdns_watch_thread is first
        finally:
            publisher.release()
            host._stop_mdns()

    def test_it_waits_for_the_first_publish_before_it_looks_at_anything(self) -> None:
        host = Host()
        publisher = Publisher()
        host._mdns_thread = publisher.start()
        looked = threading.Event()

        def watch(*args: Any, **kwargs: Any) -> None:
            looked.set()

        try:
            with patch.object(web_ui_mdns, "watch_network", watch):
                host._start_mdns_auto_refresh()
                host._mdns_failed_on = HOME
                assert not looked.wait(0.8), "it looked while the first publish ran"
                publisher.release()
                assert looked.wait(5), "it never looked after the first publish"
        finally:
            publisher.release()
            host._stop_mdns()

    def test_it_leaves_when_nothing_was_published_and_nothing_is_worth_a_retry(
        self,
    ) -> None:
        host = Host()
        publisher = Publisher()
        host._mdns_thread = publisher.start()
        looked = threading.Event()

        def watch(*args: Any, **kwargs: Any) -> None:
            looked.set()

        with patch.object(web_ui_mdns, "watch_network", watch):
            host._start_mdns_auto_refresh()
            thread = host._mdns_watch_thread
            assert thread is not None
            publisher.release()
            thread.join(timeout=5)

        assert not thread.is_alive()
        assert not looked.is_set()
        host._stop_mdns()

    def test_it_hands_the_loop_the_mixins_own_callbacks_and_its_stop_event(
        self,
    ) -> None:
        host = Host()
        seen: dict[str, Any] = {}
        done = threading.Event()

        def watch(snapshot: Any, phase: Any, refresh: Any, stop: Any, **_: Any) -> None:
            seen.update(snapshot=snapshot, phase=phase, refresh=refresh, stop=stop)
            done.set()

        with a_world(HOME), patch.object(web_ui_mdns, "watch_network", watch):
            host._mdns_thread = threading.Thread(target=host._start_mdns_if_needed)
            host._mdns_thread.start()
            host._start_mdns_auto_refresh()
            assert done.wait(5)
            assert host._mdns_stop is seen["stop"]
            assert seen["snapshot"]() == HOME
            assert seen["phase"]() == ("published", HOME)
            host._stop_mdns()

    def test_stopping_ends_the_thread_and_withdraws_the_record(self) -> None:
        host = Host()
        with a_world(HOME) as (_, zeroconfs):
            host._mdns_thread = threading.Thread(target=host._start_mdns_if_needed)
            host._mdns_thread.start()
            host._start_mdns_auto_refresh()
            watcher = host._mdns_watch_thread
            assert watcher is not None
            host._mdns_thread.join(timeout=5)

            host._stop_mdns()

        assert not watcher.is_alive()
        assert host._mdns_watch_thread is None
        assert host._mdns_stop is None
        assert host._mdns_zeroconf is None
        zeroconfs.made[0].close.assert_called_once_with()

    def test_a_service_that_runs_twice_publishes_the_second_time_too(self) -> None:
        """``_stop_mdns`` must not leave a set stop event behind for the next ``run()``."""
        host = Host()
        with a_world(HOME) as (_, zeroconfs):
            for _round in range(2):
                host._mdns_thread = threading.Thread(target=host._start_mdns_if_needed)
                host._mdns_thread.start()
                host._start_mdns_auto_refresh()
                assert wait_for(lambda: host._mdns_phase() == ("published", HOME))
                host._stop_mdns()
                assert host._mdns_zeroconf is None

        assert len(zeroconfs.made) == 2
        for instance in zeroconfs.made:
            instance.close.assert_called_once_with()

    def test_stopping_twice_is_harmless(self) -> None:
        host = Host()
        with a_world(HOME):
            host._start_mdns_if_needed()
            host._stop_mdns()
            host._stop_mdns()

        assert host._mdns_zeroconf is None


# ---------------------------------------------------------------- the whole chain


SPEED = 50.0


def fast_clock() -> float:
    return time.monotonic() * SPEED


def fast_wall() -> float:
    return time.time() * SPEED


class TestTheWholeChain:
    """Real threads and the real loop, with a clock that runs 50 times faster."""

    def _fast(self) -> Callable[..., None]:
        return functools.partial(
            watch_network, interval=0.02, clock=fast_clock, wall_clock=fast_wall
        )

    def test_a_new_network_ends_up_published_and_nothing_is_left_after_the_stop(
        self,
    ) -> None:
        host = Host()
        with a_world(HOME) as (network, zeroconfs):
            with patch.object(web_ui_mdns, "watch_network", self._fast()):
                host._mdns_thread = threading.Thread(target=host._start_mdns_if_needed)
                host._mdns_thread.start()
                host._start_mdns_auto_refresh()
                assert wait_for(lambda: host._mdns_publish_ip == "192.168.1.10")

                network.picture = OFFICE
                assert wait_for(lambda: host._mdns_publish_ip == "10.20.30.40")

                host._stop_mdns()

        assert len(zeroconfs.made) >= 2
        assert host._mdns_zeroconf is None
        for instance in zeroconfs.made:
            instance.close.assert_called_once_with()

    def test_a_service_that_started_without_a_network_publishes_when_one_comes(
        self,
    ) -> None:
        host = Host()
        with a_world(OFFLINE) as (network, zeroconfs):
            with patch.object(web_ui_mdns, "watch_network", self._fast()):
                host._mdns_thread = threading.Thread(target=host._start_mdns_if_needed)
                host._mdns_thread.start()
                host._start_mdns_auto_refresh()
                assert wait_for(lambda: host._mdns_phase()[0] == "failed")
                assert zeroconfs.made == []

                network.picture = HOME
                assert wait_for(lambda: host._mdns_publish_ip == "192.168.1.10")

                host._stop_mdns()

        assert host._mdns_zeroconf is None
        for instance in zeroconfs.made:
            instance.close.assert_called_once_with()

    def test_stopping_in_the_middle_of_a_refresh_leaves_nothing_behind(self) -> None:
        host = Host()
        slow = threading.Event()
        release = threading.Event()
        with a_world(HOME) as (network, zeroconfs):
            original = zeroconfs.__call__

            def slow_new(*args: Any, **kwargs: Any) -> MagicMock:
                if len(zeroconfs.made) >= 1:
                    slow.set()
                    release.wait(5)
                return original(*args, **kwargs)

            with (
                patch.object(zeroconf, "Zeroconf", slow_new),
                patch.object(web_ui_mdns, "watch_network", self._fast()),
            ):
                host._mdns_thread = threading.Thread(target=host._start_mdns_if_needed)
                host._mdns_thread.start()
                host._start_mdns_auto_refresh()
                assert wait_for(lambda: host._mdns_publish_ip == "192.168.1.10")

                network.picture = OFFICE
                assert slow.wait(5), "the refresh never began"
                stopper = threading.Thread(target=host._stop_mdns)
                stopper.start()
                time.sleep(0.1)
                release.set()
                stopper.join(timeout=10)

        assert not stopper.is_alive()
        assert host._mdns_zeroconf is None
        assert host._mdns_phase() == ("idle", None)
        for instance in zeroconfs.made:
            instance.close.assert_called_once_with()


# ---------------------------------------------------------------- run() and the source


def _the_body_of(source: str, signature: str) -> str:
    start = source.index(signature)
    rest = source[start + len(signature) :]
    end = rest.find("\n    def ")
    return rest if end == -1 else rest[:end]


class TestRunStartsIt:
    def test_run_starts_the_watcher_before_the_server_and_stops_everything_after(
        self, monkeypatch: pytest.MonkeyPatch
    ) -> None:
        ui = web_ui.WebFeedbackUI("hello", host="0.0.0.0", port=19871)
        order: list[str] = []
        monkeypatch.setattr(web_ui.signal, "signal", lambda *a, **k: None)
        monkeypatch.setattr(ui.app, "run", lambda **kwargs: order.append("serve"))
        monkeypatch.setattr(ui, "_start_mdns_if_needed", lambda: None)
        monkeypatch.setattr(
            ui, "_start_mdns_auto_refresh", lambda: order.append("watch")
        )
        monkeypatch.setattr(ui, "_stop_mdns", lambda: order.append("stop"))

        ui.run()

        assert order == ["watch", "serve", "stop"]

    def test_a_ui_whose_publisher_is_replaced_by_a_stub_leaves_no_thread_running(
        self, monkeypatch: pytest.MonkeyPatch
    ) -> None:
        """Tests (and embedders) that replace the first publish must not get a watcher that
        publishes on its own later, on whatever network the test machine has."""
        ui = web_ui.WebFeedbackUI("hello", host="0.0.0.0", port=19872)
        looked = threading.Event()
        monkeypatch.setattr(web_ui.signal, "signal", lambda *a, **k: None)
        monkeypatch.setattr(ui.app, "run", lambda **kwargs: None)
        monkeypatch.setattr(ui, "_start_mdns_if_needed", lambda: None)
        monkeypatch.setattr(web_ui_mdns, "watch_network", lambda *a, **k: looked.set())
        monkeypatch.setattr(
            ui, "_get_mdns_config", lambda: {"enabled": True, "auto_refresh": True}
        )

        ui.run()

        watcher = ui._mdns_watch_thread
        assert watcher is None, "run() stops the watcher on its way out"
        assert not looked.is_set()

    def test_the_watcher_start_sits_between_the_publisher_and_the_server_in_run(
        self,
    ) -> None:
        body = _the_body_of(
            (SRC / "web_ui.py").read_text(encoding="utf-8"),
            "def run(self) -> FeedbackResult:",
        )
        publisher = body.index("target=self._start_mdns_if_needed")
        watcher = body.index("self._start_mdns_auto_refresh()")
        server = body.index("self.app.run(")
        stop = body.index("self._stop_mdns()")
        assert publisher < watcher < server < stop

    def test_stopping_sets_the_stop_event_before_it_waits_for_any_thread(self) -> None:
        body = _the_body_of(
            (SRC / "web_ui_mdns.py").read_text(encoding="utf-8"),
            "def _stop_mdns(self) -> None:",
        )
        assert (
            body.index("stop.set()")
            < body.index("thread.join(timeout=")
            < body.index("watcher.join(timeout=")
            < body.index("self._teardown_mdns()")
        )

    def test_the_watcher_is_never_waited_for_without_a_limit(self) -> None:
        source = (SRC / "web_ui_mdns.py").read_text(encoding="utf-8")
        assert "watcher.join()" not in source
        assert ".join()" not in source
        limit = web_ui_mdns._WATCH_THREAD_JOIN_SECONDS
        assert 0 < limit <= 5.0, "run() must not hang long on its way out"


# ---------------------------------------------------------------- setting, template, guides


def _section(text: str, start: str, stop: str) -> str:
    begin = text.index(start)
    end = text.find(stop, begin + len(start))
    return text[begin:] if end == -1 else text[begin:end]


def _flat(text: str) -> str:
    return " ".join(text.split())


def _the_gaps_that_grow() -> list[int]:
    """10, 20, 40, ... up to, not including, the cap: what the guides list before 'then every ...'."""
    grown = []
    gap = utils.MDNS_RETRY_FIRST_SECONDS
    while gap < utils.MDNS_RETRY_MAX_SECONDS:
        grown.append(int(gap))
        gap *= 2
    return grown


class TestTheSettingAndTheGuidesSayWhatTheCodeDoes:
    def test_the_setting_is_on_by_default_in_the_model_and_in_the_template(
        self,
    ) -> None:
        assert MdnsSectionConfig().auto_refresh is True
        template = tomllib.loads(
            (REPO_ROOT / "config.toml.default").read_text(encoding="utf-8")
        )
        assert template["mdns"]["auto_refresh"] is True

    @pytest.mark.parametrize("raw", ["false", "no", "0", False])
    def test_the_model_reads_off_the_way_the_publisher_does(self, raw: Any) -> None:
        assert MdnsSectionConfig(auto_refresh=raw).auto_refresh is False
        assert mdns_auto_refresh(raw) is False

    @pytest.mark.parametrize(
        "doc", ["configuration.md", "configuration.zh-CN.md"], ids=["en", "zh-CN"]
    )
    def test_the_guide_has_a_row_for_the_setting_with_its_default(
        self, doc: str
    ) -> None:
        section = _section(
            (DOCS / doc).read_text(encoding="utf-8"), "### `mdns`", "### "
        )
        rows = [
            line for line in section.splitlines() if line.startswith("| `auto_refresh`")
        ]
        assert len(rows) == 1
        cells = [cell.strip() for cell in rows[0].strip("|").split("|")]
        assert cells[1] == "boolean"
        assert cells[2] == "`true`"

    def test_the_english_guide_gives_the_numbers_the_code_uses(self) -> None:
        text = _flat(
            _section(
                (DOCS / "configuration.md").read_text(encoding="utf-8"),
                "### `mdns`",
                "### ",
            )
        )
        grown = _the_gaps_that_grow()
        minutes = int(utils.MDNS_RETRY_MAX_SECONDS // 60)
        spoken = (
            f"{', '.join(map(str, grown[:-1]))} and {grown[-1]} seconds apart, "
            f"then every {minutes} minutes until it works"
        )
        count = {6: "six"}[utils.MDNS_QUIET_AFTER_FAILURES]
        assert spoken in text
        assert "no limit on the number of tries" in text
        assert f"The first {count} failures of a run are logged and printed" in text
        assert "starts the gaps again at 10 seconds" in text
        assert "within about 10 seconds" in text
        assert utils.MDNS_RETRY_FIRST_SECONDS == 10
        assert 2 * INTERVAL <= 6, (
            "two looks plus the publish are what 'about 10 seconds' is"
        )

    def test_the_chinese_guide_gives_the_same_numbers(self) -> None:
        text = _flat(
            _section(
                (DOCS / "configuration.zh-CN.md").read_text(encoding="utf-8"),
                "### `mdns`",
                "### ",
            )
        )
        # A line break inside a Chinese sentence is not a space; the guide may break anywhere.
        text = "".join(text.split())
        grown = _the_gaps_that_grow()
        minutes = int(utils.MDNS_RETRY_MAX_SECONDS // 60)
        spoken = f"间隔{'、'.join(map(str, grown))}秒，之后每{minutes}分钟一次"
        count = {6: "六"}[utils.MDNS_QUIET_AFTER_FAILURES]
        assert spoken in text
        assert "没有次数上限" in text
        assert f"前{count}次失败会写日志并打印" in text
        assert "间隔从10秒重新算" in text
        assert "约10秒内" in text

    @pytest.mark.parametrize(
        "doc", ["troubleshooting.md", "troubleshooting.zh-CN.md"], ids=["en", "zh-CN"]
    )
    def test_the_troubleshooting_page_says_it_publishes_again_by_itself(
        self, doc: str
    ) -> None:
        text = (DOCS / doc).read_text(encoding="utf-8")
        marker = "## 5. mDNS"
        section = _section(text, marker, "\n## 6.")
        assert "mdns.auto_refresh" in section
        assert "10" in section

    def test_the_template_says_what_the_setting_does_in_both_languages(self) -> None:
        template = (REPO_ROOT / "config.toml.default").read_text(encoding="utf-8")
        block = _section(template, "[mdns]", "# ───")
        assert "自动重新发布 mDNS" in block
        assert "publish mDNS again" in block
        assert "auto_refresh = true" in block

    def test_the_unchanged_sentence_about_the_restart_is_still_true(self) -> None:
        """``mdns.*`` is read once at start; a refresh reuses what the first publish read."""
        for doc in ("configuration.md", "configuration.zh-CN.md"):
            text = (DOCS / doc).read_text(encoding="utf-8")
            assert "`mdns.*`" in text
        assert MdnsMixin._mdns_config_used is None

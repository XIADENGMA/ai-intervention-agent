"""A restart inside a change callback must not leave two watcher threads.

The web UI registers change callbacks that call ``get_config()``, and
``get_config()`` starts the file watcher when it is not running. Stop the watcher
while such a callback is still running and the callback starts a new watcher.
All watcher threads shared one stop signal and the new start cleared it, so the old
thread never saw its stop: two threads reloaded the file and ran the callbacks.
Each start now gives its thread a stop signal of its own.
"""

from __future__ import annotations

import os
import shutil
import threading
import time
from collections.abc import Callable, Iterator
from pathlib import Path
from typing import cast

import pytest

from ai_intervention_agent.config_manager import ConfigManager

REPO_ROOT = Path(__file__).resolve().parent.parent
TEMPLATE = REPO_ROOT / "config.toml.default"

INTERVAL = 0.02
#: An interval nobody waits for: a thread that leaves within the test left because it was told to.
LONG_INTERVAL = 600.0
#: Longest wait for something that must happen: far above the interval, so a slow machine passes.
PATIENCE = 10.0


def wait_until(condition: Callable[[], bool], what: str) -> None:
    deadline = time.monotonic() + PATIENCE
    while not condition():
        assert time.monotonic() < deadline, f"gave up waiting for {what}"
        time.sleep(0.01)


def change_the_file(path: Path) -> None:
    """Touch the file as another program would, with an mtime the watcher has not seen."""
    newer = path.stat().st_mtime_ns + 5_000_000_000
    os.utime(path, ns=(newer, newer))


def record_the_threads_of(
    manager: ConfigManager, monkeypatch: pytest.MonkeyPatch
) -> list[threading.Thread]:
    """Make ``manager`` note every thread that runs its watch loop.

    Other managers in the process have watcher threads with the same name, so the
    test follows the loop of this one manager.
    """
    threads: list[threading.Thread] = []
    loop = manager._file_watcher_loop

    def recording_loop(*args: threading.Event) -> None:
        threads.append(threading.current_thread())
        loop(*args)

    monkeypatch.setattr(manager, "_file_watcher_loop", recording_loop)
    return threads


def alive(threads: list[threading.Thread]) -> list[threading.Thread]:
    return [thread for thread in threads if thread.is_alive()]


@pytest.fixture
def manager(tmp_path: Path) -> Iterator[ConfigManager]:
    path = tmp_path / "config.toml"
    shutil.copy(TEMPLATE, path)
    opened = ConfigManager(str(path))
    opened.stop_file_watcher()
    yield opened
    opened.stop_file_watcher()
    opened.shutdown()


class TestARestartInsideACallback:
    """What the callback of a real change does to the watcher that runs it."""

    def test_the_old_thread_leaves_and_one_thread_is_left(
        self, manager: ConfigManager, monkeypatch: pytest.MonkeyPatch
    ) -> None:
        threads = record_the_threads_of(manager, monkeypatch)
        in_callback = threading.Event()
        let_it_go = threading.Event()
        restarted = threading.Event()

        def callback() -> None:
            """What a callback does when it calls ``get_config()``."""
            in_callback.set()
            assert let_it_go.wait(PATIENCE)
            manager.start_file_watcher(interval=LONG_INTERVAL)
            restarted.set()

        manager.register_config_change_callback(callback)
        manager.start_file_watcher(interval=INTERVAL)
        wait_until(lambda: len(threads) == 1, "the watch loop to start")
        (first,) = threads

        change_the_file(manager.config_file)
        assert in_callback.wait(PATIENCE), "the watcher never ran the callback"

        # Stop while the callback is running, and let the callback go during the stop.
        release = threading.Timer(0.05, let_it_go.set)
        release.start()
        manager.stop_file_watcher()
        release.join()
        assert restarted.wait(PATIENCE)

        assert manager.is_file_watcher_running, "the callback starts the watcher again"
        wait_until(lambda: not first.is_alive(), "the old watcher thread to leave")
        wait_until(lambda: len(threads) == 2, "the new watch loop to start")
        assert alive(threads) == [threads[1]]

        manager.stop_file_watcher()
        wait_until(lambda: not alive(threads), "the last thread to leave")

    def test_a_stop_that_nothing_undoes_ends_the_thread(
        self, manager: ConfigManager, monkeypatch: pytest.MonkeyPatch
    ) -> None:
        threads = record_the_threads_of(manager, monkeypatch)
        manager.start_file_watcher(interval=LONG_INTERVAL)
        wait_until(lambda: len(threads) == 1, "the watch loop to start")

        manager.stop_file_watcher()

        assert not manager.is_file_watcher_running
        wait_until(lambda: not alive(threads), "the watcher thread to leave")

    def test_each_start_gives_its_thread_a_stop_signal_of_its_own(
        self, manager: ConfigManager, monkeypatch: pytest.MonkeyPatch
    ) -> None:
        """A second start does not clear the signal that stopped the first thread."""
        signals: list[threading.Event | None] = []

        def loop_that_returns_at_once(
            stop_event: threading.Event | None = None,
        ) -> None:
            signals.append(stop_event)

        monkeypatch.setattr(manager, "_file_watcher_loop", loop_that_returns_at_once)

        manager.start_file_watcher(interval=INTERVAL)
        first = manager._file_watcher_stop_event
        manager.stop_file_watcher()
        manager.start_file_watcher(interval=INTERVAL)
        second = manager._file_watcher_stop_event
        manager.stop_file_watcher()

        wait_until(lambda: len(signals) == 2, "both threads to run")
        assert signals == [first, second]
        assert first is not second
        assert first.is_set(), "the second start cleared the signal of the first thread"
        assert second.is_set()


class TestTheLoopWaitsOnItsOwnSignal:
    def test_it_waits_one_interval_between_two_checks(
        self, manager: ConfigManager
    ) -> None:
        class Signal:
            """A stop signal that notes each wait and ends the loop at the third."""

            def __init__(self) -> None:
                self.timeouts: list[float | None] = []

            def is_set(self) -> bool:
                return False

            def wait(self, timeout: float | None = None) -> bool:
                self.timeouts.append(timeout)
                if len(self.timeouts) == 3:
                    manager._file_watcher_running = False
                return False

        signal = Signal()
        manager._file_watcher_interval = 0.25
        manager._file_watcher_running = True

        manager._file_watcher_loop(cast(threading.Event, signal))

        assert signal.timeouts == [0.25, 0.25, 0.25]


class TestALoopThatIsAlreadyStopped:
    @pytest.mark.parametrize("gets_the_signal_as_argument", [True, False])
    def test_it_does_not_look_at_the_file(
        self, manager: ConfigManager, gets_the_signal_as_argument: bool
    ) -> None:
        """A start can make the flag true again before an old thread has run once.

        Without an argument the loop takes the signal of the manager, which is how a
        test drives the loop by hand.
        """
        calls: list[str] = []

        def callback() -> None:
            calls.append("changed")
            manager._file_watcher_running = False  # ends the loop if it gets here

        manager.register_config_change_callback(callback)
        change_the_file(manager.config_file)
        manager._file_watcher_interval = INTERVAL
        manager._file_watcher_running = True

        if gets_the_signal_as_argument:
            # The signal of the manager stays clear: only the argument says "stop".
            stopped = threading.Event()
            stopped.set()
            manager._file_watcher_loop(stopped)
        else:
            manager._file_watcher_stop_event.set()
            manager._file_watcher_loop()

        assert calls == []

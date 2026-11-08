"""R1054 — a package folder that cannot be written to is warned about once, not at every Web UI start.

Why this exists
---------------
R755 made a package folder that cannot be written to (a system-wide install run by another user, a
container with a read-only root, a read-only store such as Nix) harmless: the Web UI starts without a
log file and says so.  It said so every time.  ``start_web_service`` runs again whenever the Web UI
child has to be started again (it was closed, it crashed, the machine woke up), and each run logged a
WARNING for the same folder that nobody can change from where the server runs; the MCP clients show
the stderr of a server as errors, so a read-only install put one more red line into the log pane at
every restart.  (The duplicate window of ``EnhancedLogger`` does not help: it is five seconds long.)

What these tests pin
--------------------
* ``EnhancedLogger.warning_once(cause, ...)``: the first message for a ``cause`` is a WARNING, every
  later one for the same ``cause`` is a DEBUG line (still there for whoever looks); another ``cause``
  starts again with a WARNING; two loggers do not share their causes; the arguments are passed on as
  in ``warning``; several threads asking at once get exactly one WARNING.
* ``_get_web_ui_log_path`` (the ``logs`` folder cannot be created) and ``start_web_service`` (the log
  file cannot be opened) go through it: the causes are told apart by what failed *and* where, so a
  second folder, or a folder that fails in the other way, is a new cause.
* The conftest forgets the causes before each test (with the duplicate windows), so an earlier test
  cannot make a later one see only DEBUG.

Pattern: C (runtime) — the real functions run against real blocked folders (a file where the folder
should be, a folder where the log file should be: no permission bits, so root is no exception).  The
calls that reach ``warning`` and ``debug`` are counted on the logger, because the duplicate window
would swallow a repeated identical line before any handler saw it.
"""

from __future__ import annotations

import logging
import subprocess
import threading
import time
from collections.abc import Iterator
from contextlib import contextmanager
from dataclasses import dataclass
from pathlib import Path
from unittest.mock import MagicMock, patch

from ai_intervention_agent import service_manager
from ai_intervention_agent.enhanced_logging import EnhancedLogger
from tests.conftest import reset_log_duplicate_windows
from tests.test_read_only_package_dir_r755 import start_with_package_dir


@dataclass
class Routes:
    """The two mocks that stand in for ``warning`` and ``debug`` of one logger."""

    warning: MagicMock
    debug: MagicMock

    def counts(self) -> tuple[int, int]:
        return self.warning.call_count, self.debug.call_count


@contextmanager
def routed(log: EnhancedLogger) -> Iterator[Routes]:
    with (
        patch.object(log, "warning") as warning,
        patch.object(log, "debug") as debug,
    ):
        yield Routes(warning, debug)


class Collect(logging.Handler):
    def __init__(self) -> None:
        super().__init__(logging.DEBUG)
        self.records: list[tuple[int, str]] = []

    def emit(self, record: logging.LogRecord) -> None:
        self.records.append((record.levelno, record.getMessage()))


@contextmanager
def captured(log: EnhancedLogger) -> Iterator[list[tuple[int, str]]]:
    """(level, message) of what the logger writes; caplog is blind to it, it does not propagate."""
    target = log.logger
    handler = Collect()
    previous_level = target.level
    target.addHandler(handler)
    target.setLevel(logging.DEBUG)
    try:
        yield handler.records
    finally:
        target.removeHandler(handler)
        target.setLevel(previous_level)


class SlowToAnswerWhileEmpty(set[str]):
    """A set that takes its time to say "not in" while it is empty.

    Whoever looks and then adds without holding a lock is caught: every thread gets its "not in"
    before the first one has added, so all of them think they are first.  With the lock only the first
    thread waits, and the others find the cause already there.
    """

    def __contains__(self, item: object) -> bool:
        answer = super().__contains__(item)
        if not answer:
            time.sleep(0.02)
        return answer


# ------------------------------------------------------------------------------ the logger method
class TestWarningOnce:
    def test_the_first_message_is_a_warning_and_the_rest_are_debug(self) -> None:
        log = EnhancedLogger("r1054.first")
        with routed(log) as routes:
            for number in range(4):
                log.warning_once("the-same-cause", f"cannot write ({number})")
        assert routes.counts() == (1, 3)
        assert routes.warning.call_args_list[0].args == ("cannot write (0)",)
        assert [call.args for call in routes.debug.call_args_list] == [
            ("cannot write (1)",),
            ("cannot write (2)",),
            ("cannot write (3)",),
        ]

    def test_the_levels_that_come_out_are_warning_then_debug(self) -> None:
        log = EnhancedLogger("r1054.levels")
        with captured(log) as records:
            for number in range(3):
                log.warning_once("the-same-cause", f"cannot write ({number})")
        assert records == [
            (logging.WARNING, "cannot write (0)"),
            (logging.DEBUG, "cannot write (1)"),
            (logging.DEBUG, "cannot write (2)"),
        ]

    def test_another_cause_starts_with_a_warning_again(self) -> None:
        log = EnhancedLogger("r1054.causes")
        with routed(log) as routes:
            log.warning_once("a", "first thing")
            log.warning_once("b", "second thing")
            log.warning_once("a", "first thing again")
            log.warning_once("b", "second thing again")
        assert routes.counts() == (2, 2)

    def test_two_loggers_do_not_share_their_causes(self) -> None:
        one, other = EnhancedLogger("r1054.one"), EnhancedLogger("r1054.other")
        with routed(one) as first, routed(other) as second:
            one.warning_once("cause", "from one")
            other.warning_once("cause", "from the other")
        assert first.counts() == (1, 0) and second.counts() == (1, 0)

    def test_the_arguments_are_passed_on_as_in_warning(self) -> None:
        log = EnhancedLogger("r1054.args")
        with routed(log) as routes:
            log.warning_once(
                "cause", "cannot write %s: %s", "/ro/logs", "denied", exc_info=True
            )
            log.warning_once(
                "cause", "cannot write %s: %s", "/ro/logs", "denied", exc_info=True
            )
        routes.warning.assert_called_once_with(
            "cannot write %s: %s", "/ro/logs", "denied", exc_info=True
        )
        routes.debug.assert_called_once_with(
            "cannot write %s: %s", "/ro/logs", "denied", exc_info=True
        )

    def test_the_text_that_comes_out_is_filled_in(self) -> None:
        log = EnhancedLogger("r1054.filled")
        with captured(log) as records:
            log.warning_once("cause", "cannot write %s: %s", "/ro/logs", "denied")
        assert records == [(logging.WARNING, "cannot write /ro/logs: denied")]

    def test_several_threads_asking_at_once_get_one_warning(self) -> None:
        log = EnhancedLogger("r1054.threads")
        log._once_causes = SlowToAnswerWhileEmpty()
        threads_count = 16
        barrier = threading.Barrier(threads_count)

        def ask() -> None:
            barrier.wait()
            log.warning_once("everybody-at-once", "same trouble")

        with routed(log) as routes:
            threads = [threading.Thread(target=ask) for _ in range(threads_count)]
            for thread in threads:
                thread.start()
            for thread in threads:
                thread.join()
        assert routes.counts() == (1, threads_count - 1)


class TestTheConftestForgetsTheCauses:
    def test_a_cause_said_before_is_said_again_after_the_reset(self) -> None:
        """What the conftest runs before each test reaches the logger that ``service_manager`` holds."""
        cause = "r1054-reset-probe"
        with routed(service_manager.logger) as routes:
            service_manager.logger.warning_once(cause, "before")
            service_manager.logger.warning_once(cause, "again")
            assert routes.counts() == (1, 1)
            reset_log_duplicate_windows()
            service_manager.logger.warning_once(cause, "after the reset")
        assert routes.counts() == (2, 1)


# ------------------------------------------------------------------------------ the log folder
def block_logs_folder(package_dir: Path) -> None:
    """A file where the ``logs`` folder should be: it cannot be created, whoever runs the test."""
    (package_dir / "logs").write_text("not a folder", encoding="utf-8")


class TestTheLogsFolderThatCannotBeCreated:
    def test_it_is_a_warning_once_and_debug_after(self, tmp_path: Path) -> None:
        block_logs_folder(tmp_path)
        with routed(service_manager.logger) as routes:
            results = [service_manager._get_web_ui_log_path(tmp_path) for _ in range(4)]
        assert results == [None] * 4
        assert routes.counts() == (1, 3)
        assert str(tmp_path / "logs") in routes.warning.call_args.args[0]

    def test_another_folder_is_another_cause(self, tmp_path: Path) -> None:
        first, second = tmp_path / "one", tmp_path / "two"
        for package_dir in (first, second):
            package_dir.mkdir()
            block_logs_folder(package_dir)
        with routed(service_manager.logger) as routes:
            service_manager._get_web_ui_log_path(first)
            service_manager._get_web_ui_log_path(second)
            service_manager._get_web_ui_log_path(first)
        assert routes.counts() == (2, 1)

    def test_a_writable_folder_says_nothing(self, tmp_path: Path) -> None:
        with routed(service_manager.logger) as routes:
            path = service_manager._get_web_ui_log_path(tmp_path)
        assert path == tmp_path / "logs" / "web_ui.log"
        assert routes.counts() == (0, 0)


# ------------------------------------------------------------------------------ the log file
def block_log_file(package_dir: Path) -> None:
    """A folder where the log file should be: it cannot be opened for appending, whoever runs the test."""
    (package_dir / "web_ui.py").write_text("", encoding="utf-8")
    (package_dir / "logs" / "web_ui.log").mkdir(parents=True)


def open_failures(mock: MagicMock) -> list[str]:
    return [
        call.args[0]
        for call in mock.call_args_list
        if "无法打开日志文件" in call.args[0]
    ]


def create_failures(mock: MagicMock) -> list[str]:
    return [
        call.args[0]
        for call in mock.call_args_list
        if "无法创建日志目录" in call.args[0]
    ]


class TestTheLogFileThatCannotBeOpened:
    def test_it_is_a_warning_once_and_debug_after(self, tmp_path: Path) -> None:
        block_log_file(tmp_path)
        with routed(service_manager.logger) as routes:
            for _ in range(3):
                start_with_package_dir(tmp_path)
        assert len(open_failures(routes.warning)) == 1
        assert len(open_failures(routes.debug)) == 2

    def test_the_web_ui_still_starts_without_a_log_each_time(
        self, tmp_path: Path
    ) -> None:
        block_log_file(tmp_path)
        for _ in range(2):
            popen = start_with_package_dir(tmp_path)
            popen.assert_called_once()
            assert popen.call_args.kwargs["stderr"] == subprocess.DEVNULL

    def test_another_folder_is_another_cause(self, tmp_path: Path) -> None:
        first, second = tmp_path / "one", tmp_path / "two"
        for package_dir in (first, second):
            package_dir.mkdir()
            block_log_file(package_dir)
        with routed(service_manager.logger) as routes:
            start_with_package_dir(first)
            start_with_package_dir(second)
        assert len(open_failures(routes.warning)) == 2
        assert open_failures(routes.debug) == []


class TestTheTwoCausesAreToldApart:
    def test_a_folder_that_cannot_be_created_and_a_file_that_cannot_be_opened(
        self, tmp_path: Path
    ) -> None:
        """What failed counts, not only where: each kind of failure gets its own first WARNING."""
        first, second = tmp_path / "one", tmp_path / "two"
        first.mkdir()
        second.mkdir()
        block_logs_folder(first)
        block_log_file(second)
        with routed(service_manager.logger) as routes:
            service_manager._get_web_ui_log_path(first)
            start_with_package_dir(second)
        assert len(create_failures(routes.warning)) == 1
        assert len(open_failures(routes.warning)) == 1
        assert create_failures(routes.debug) == []
        assert open_failures(routes.debug) == []

"""Two MCP processes that ask for a Web UI at the same moment start it one after the other.

Two IDE windows can call ``interactive_feedback`` in the same second while no Web UI runs. Each
MCP process took the in-process lock of its own and then both went on: the port probe of one
collided with the probe of the other (``port_in_use``), or the Web UI of one lost the port and
exited while the winner did not answer yet (``process_exited``). About one start in four at the
same moment told the agent "call the tool again" for a start that was fine.

``start_web_service`` now also takes a lock that every MCP process of the user shares (a file next
to ``config.toml``). The second process waits for the first one's start, finds the Web UI that it
started and uses it.
"""

from __future__ import annotations

import errno
import signal
import subprocess
import sys
import threading
import time
from collections.abc import Iterator
from pathlib import Path
from types import SimpleNamespace
from typing import Any
from unittest.mock import MagicMock, patch

import pytest

from ai_intervention_agent import service_manager
from ai_intervention_agent.server_config import WebUIConfig
from ai_intervention_agent.service_manager import ServiceManager

PORT = 18761
PACKAGE_DIR = Path(service_manager.__file__).resolve().parent

needs_posix = pytest.mark.skipif(
    sys.platform == "win32", reason="the child that is killed by a signal is POSIX"
)


def _config() -> WebUIConfig:
    return WebUIConfig(host="127.0.0.1", port=PORT)


@pytest.fixture(autouse=True)
def fresh_service_manager() -> Iterator[None]:
    ServiceManager._instance = None
    yield
    ServiceManager._instance = None


@pytest.fixture
def config_dir(tmp_path: Path) -> Iterator[Path]:
    """Point the lock at a directory of this test: the lock file sits next to ``config.toml``."""
    holder = SimpleNamespace(config_file=tmp_path / "config.toml")
    with patch.object(service_manager, "get_config", return_value=holder):
        yield tmp_path


def _lock_path() -> Path:
    path = service_manager._start_lock_file(_config())
    assert path is not None
    return path


def _lock_is_free() -> bool:
    fd = service_manager._take_file_lock(_lock_path(), 1.0)
    if fd is None:
        return False
    service_manager._release_file_lock(fd)
    return True


class TestWhereTheLockIs:
    def test_the_file_sits_next_to_the_config_file_and_names_the_port(
        self, config_dir: Path
    ) -> None:
        assert _lock_path() == config_dir / f".web-ui-start-{PORT}.lock"

    def test_another_port_is_another_lock(self, config_dir: Path) -> None:
        other = WebUIConfig(host="127.0.0.1", port=PORT + 1)
        assert service_manager._start_lock_file(other) != _lock_path()

    def test_a_missing_config_file_name_means_no_lock(self) -> None:
        holder = SimpleNamespace(config_file=None)
        with patch.object(service_manager, "get_config", return_value=holder):
            assert service_manager._start_lock_file(_config()) is None

    def test_a_configuration_that_cannot_be_read_means_no_lock(self) -> None:
        with patch.object(service_manager, "get_config", side_effect=RuntimeError("x")):
            assert service_manager._start_lock_file(_config()) is None


class TestTheFileLock:
    def test_a_taker_waits_for_the_holder_and_gets_it_after_the_release(
        self, tmp_path: Path
    ) -> None:
        path = tmp_path / "start.lock"
        first = service_manager._take_file_lock(path, 1.0)
        assert first is not None
        started = time.monotonic()
        assert service_manager._take_file_lock(path, 0.3) is None
        assert time.monotonic() - started >= 0.25
        service_manager._release_file_lock(first)
        second = service_manager._take_file_lock(path, 1.0)
        assert second is not None
        service_manager._release_file_lock(second)

    def test_a_taker_that_waits_gets_the_lock_the_moment_it_is_released(
        self, tmp_path: Path
    ) -> None:
        path = tmp_path / "start.lock"
        first = service_manager._take_file_lock(path, 1.0)
        assert first is not None
        threading.Timer(0.3, service_manager._release_file_lock, args=(first,)).start()
        started = time.monotonic()
        second = service_manager._take_file_lock(path, 10.0)
        waited = time.monotonic() - started
        assert second is not None
        assert waited >= 0.2
        service_manager._release_file_lock(second)

    def test_the_file_is_private_to_the_user(self, tmp_path: Path) -> None:
        path = tmp_path / "start.lock"
        fd = service_manager._take_file_lock(path, 1.0)
        assert fd is not None
        service_manager._release_file_lock(fd)
        if sys.platform != "win32":
            assert path.stat().st_mode & 0o077 == 0

    def test_a_directory_that_is_not_there_yet_is_made(self, tmp_path: Path) -> None:
        path = tmp_path / "not" / "there" / "start.lock"
        fd = service_manager._take_file_lock(path, 1.0)
        assert fd is not None
        service_manager._release_file_lock(fd)
        assert path.exists()

    def test_a_child_that_lives_on_does_not_keep_the_lock(self, tmp_path: Path) -> None:
        """The Web UI lives for hours. If it inherited the lock, no other start could ever run."""
        path = tmp_path / "start.lock"
        fd = service_manager._take_file_lock(path, 1.0)
        assert fd is not None
        child = subprocess.Popen(
            [sys.executable, "-c", "import time; time.sleep(60)"],
            stdin=subprocess.DEVNULL,
            stdout=subprocess.DEVNULL,
            stderr=subprocess.DEVNULL,
            close_fds=True,
        )
        try:
            service_manager._release_file_lock(fd)
            again = service_manager._take_file_lock(path, 1.0)
            assert again is not None, "the child that is still running holds the lock"
            service_manager._release_file_lock(again)
        finally:
            child.kill()
            child.wait(timeout=10)

    @needs_posix
    def test_a_process_that_is_killed_leaves_no_lock_behind(
        self, tmp_path: Path
    ) -> None:
        path = tmp_path / "start.lock"
        code = (
            "import os, signal\n"
            "from pathlib import Path\n"
            "from ai_intervention_agent import service_manager\n"
            f"fd = service_manager._take_file_lock(Path({str(path)!r}), 5.0)\n"
            "assert fd is not None\n"
            "print('held', flush=True)\n"
            "os.kill(os.getpid(), signal.SIGKILL)\n"
        )
        done = subprocess.run(
            [sys.executable, "-c", code],
            capture_output=True,
            text=True,
            timeout=120,
            check=False,
        )
        assert done.returncode == -signal.SIGKILL, done.stderr
        assert "held" in done.stdout
        fd = service_manager._take_file_lock(path, 1.0)
        assert fd is not None
        service_manager._release_file_lock(fd)

    def test_a_file_system_that_cannot_lock_raises_and_is_not_waited_for(
        self, tmp_path: Path
    ) -> None:
        with (
            patch.object(
                service_manager,
                "_try_lock",
                side_effect=OSError(errno.ENOLCK, "no locks"),
            ),
            patch.object(service_manager.time, "sleep") as sleep,
            pytest.raises(OSError),
        ):
            service_manager._take_file_lock(tmp_path / "start.lock", 5.0)
        sleep.assert_not_called()


class TestTheBlockRunsEvenWhenTheLockCannotBeTaken:
    def test_it_holds_the_lock_while_the_block_runs(self, config_dir: Path) -> None:
        path = _lock_path()
        with service_manager._one_mcp_process_starts_the_web_ui(_config()):
            assert service_manager._take_file_lock(path, 0.1) is None
        assert _lock_is_free()

    def test_it_lets_go_when_the_block_raises(self, config_dir: Path) -> None:
        with (
            pytest.raises(RuntimeError, match="boom"),
            service_manager._one_mcp_process_starts_the_web_ui(_config()),
        ):
            raise RuntimeError("boom")
        assert _lock_is_free()

    def test_a_file_system_without_locks_runs_the_block_at_once(
        self, config_dir: Path
    ) -> None:
        ran: list[str] = []
        with (
            patch.object(
                service_manager,
                "_try_lock",
                side_effect=OSError(errno.ENOLCK, "no locks"),
            ),
            patch.object(service_manager.time, "sleep") as sleep,
            service_manager._one_mcp_process_starts_the_web_ui(_config()),
        ):
            ran.append("block")
        assert ran == ["block"]
        sleep.assert_not_called()

    def test_no_directory_runs_the_block_at_once(self) -> None:
        ran: list[str] = []
        with (
            patch.object(service_manager, "get_config", side_effect=RuntimeError("x")),
            service_manager._one_mcp_process_starts_the_web_ui(_config()),
        ):
            ran.append("block")
        assert ran == ["block"]

    def test_a_start_that_does_not_end_is_waited_for_only_so_long(
        self, config_dir: Path
    ) -> None:
        holder = service_manager._take_file_lock(_lock_path(), 1.0)
        assert holder is not None
        try:
            with (
                patch.object(service_manager, "_START_LOCK_WAIT_SECONDS", 0.2),
                patch.object(service_manager.logger, "warning_once") as warned,
            ):
                started = time.monotonic()
                with service_manager._one_mcp_process_starts_the_web_ui(_config()):
                    waited = time.monotonic() - started
            assert waited >= 0.15
            warned.assert_called_once()
            assert "不再等它" in str(warned.call_args.args[1])
        finally:
            service_manager._release_file_lock(holder)


class _TheOtherProcess:
    """Another MCP process that is in the middle of starting the Web UI, played by a thread.

    While it holds the lock the port looks taken and the Web UI does not answer yet: exactly what
    the second process saw when it failed. ``finish`` ends the start; with ``started=True`` the
    Web UI answers from then on.
    """

    def __init__(self, lock_path: Path) -> None:
        self.lock_path = lock_path
        self.holding = threading.Event()
        self.port_taken = threading.Event()
        self.answers = threading.Event()
        self._finish = threading.Event()
        self._started = False
        self._thread = threading.Thread(target=self._run, daemon=True)

    def _run(self) -> None:
        fd = service_manager._take_file_lock(self.lock_path, 10.0)
        assert fd is not None
        self.port_taken.set()
        self.holding.set()
        self._finish.wait(timeout=30)
        if self._started:
            self.answers.set()
        else:
            self.port_taken.clear()
        service_manager._release_file_lock(fd)

    def begin(self) -> None:
        self._thread.start()
        assert self.holding.wait(timeout=10)

    def finish(self, *, started: bool) -> None:
        self._started = started
        self._finish.set()

    def join(self) -> None:
        self._thread.join(timeout=10)

    def health(self, config: Any) -> bool:
        return self.answers.is_set()

    def port_free(self, host: str, port: int) -> bool:
        return not self.port_taken.is_set()


@pytest.fixture
def other_process(config_dir: Path) -> Iterator[_TheOtherProcess]:
    other = _TheOtherProcess(_lock_path())
    yield other
    other.finish(started=False)
    other.join()


def _start_while(
    other: _TheOtherProcess,
    delay: float,
    *,
    started: bool,
    spawn: Any = None,
) -> MagicMock:
    """Run ``start_web_service`` while ``other`` starts; that start ends after ``delay``.

    Returns the ``Popen`` mock. ``spawn`` is what a ``Popen`` call does besides making a process.
    """
    process = MagicMock()
    process.pid = 4242
    process.poll.return_value = None

    def popen(*args: Any, **kwargs: Any) -> Any:
        if spawn is not None:
            spawn()
        return process

    popen_mock = MagicMock(side_effect=popen)
    other.begin()
    threading.Timer(delay, other.finish, kwargs={"started": started}).start()
    with (
        patch.object(service_manager, "NOTIFICATION_AVAILABLE", False),
        patch.object(service_manager, "health_check_service", other.health),
        patch.object(service_manager, "_is_port_available", other.port_free),
        patch.object(service_manager.subprocess, "Popen", popen_mock),
        patch.object(service_manager, "_get_web_ui_log_path", return_value=None),
    ):
        service_manager.start_web_service(_config(), PACKAGE_DIR)
    return popen_mock


class TestTheSecondProcessWaitsForTheFirst:
    def test_it_uses_the_web_ui_that_the_other_process_started(
        self, other_process: _TheOtherProcess
    ) -> None:
        # Before the lock, the port looked taken and the Web UI silent: ``port_in_use``.
        popen = _start_while(other_process, 0.4, started=True)
        popen.assert_not_called()

    def test_it_waited_for_the_end_of_the_other_start(
        self, other_process: _TheOtherProcess
    ) -> None:
        began = time.monotonic()
        _start_while(other_process, 0.5, started=True)
        assert time.monotonic() - began >= 0.4

    def test_it_starts_a_web_ui_itself_when_the_other_start_failed(
        self, other_process: _TheOtherProcess
    ) -> None:
        # The other process gave up and let go of the port: this one has its turn.
        popen = _start_while(
            other_process, 0.3, started=False, spawn=other_process.answers.set
        )
        popen.assert_called_once()
        # a child that lives on must not inherit the lock file
        assert popen.call_args.kwargs["close_fds"] is True

    def test_the_lock_is_held_while_the_start_runs(self, config_dir: Path) -> None:
        seen: list[int | None] = []

        def during(config: WebUIConfig, script_dir: Path) -> None:
            seen.append(service_manager._take_file_lock(_lock_path(), 0.05))

        with patch.object(service_manager, "_start_web_service_locked", during):
            service_manager.start_web_service(_config(), PACKAGE_DIR)
        assert seen == [None]
        assert _lock_is_free()

    def test_the_lock_is_free_again_after_the_start(
        self, other_process: _TheOtherProcess
    ) -> None:
        _start_while(other_process, 0.2, started=True)
        assert _lock_is_free()

    def test_the_lock_is_free_again_when_the_start_fails(
        self, config_dir: Path
    ) -> None:
        with (
            patch.object(service_manager, "NOTIFICATION_AVAILABLE", False),
            patch.object(service_manager, "health_check_service", return_value=False),
            patch.object(service_manager, "_is_port_available", return_value=False),
            pytest.raises(service_manager.ServiceUnavailableError) as raised,
        ):
            service_manager.start_web_service(_config(), PACKAGE_DIR)
        assert raised.value.code == "port_in_use"
        assert _lock_is_free()

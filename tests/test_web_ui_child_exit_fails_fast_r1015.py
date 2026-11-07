"""R1015: a Web UI process that exits at startup is reported at once, with its exit code.

``start_web_service`` waited 15 seconds for ``/api/health`` whatever became of the process it had
just started. When that process died (an import error, a port taken between the pre-flight check
and the bind, a crash while the app was built) nothing could ever answer, the loop ran to its end,
and the call failed with "Web 服务启动超时 (15秒)，请检查端口 N 是否被占用": the wrong hint, since
the real reason is in ``logs/web_ui.log`` and the message never names that file. The message goes
to the AI as the reason it shows the user when it gives up, so the user was sent looking at the
port.

The wait loop now looks at the process after each unsuccessful health check. A process that has
exited ends the wait, one last health check still decides (two MCP servers starting together: the
other one's Web UI may be the one that answers), and when nothing answers the call fails with
``ServiceUnavailableError(code="process_exited")`` naming the exit code and the log file.

A. a process that exits ends the wait at once, whatever the exit code, and the error says so;
B. the message names the log file only when the process really writes one;
C. an exit does not undo a Web UI that answers (the other MCP server's);
D. a live process that never answers is still the 15 second timeout, and one that answers late
   still starts normally;
E. a real process that crashes at startup is reported within seconds with its reason in the log.
"""

from __future__ import annotations

import contextlib
import socket
import time
from collections.abc import Iterator
from dataclasses import dataclass
from pathlib import Path
from typing import Any
from unittest.mock import MagicMock, patch

import pytest

from ai_intervention_agent import service_manager
from ai_intervention_agent.exceptions import (
    ServiceTimeoutError,
    ServiceUnavailableError,
)
from ai_intervention_agent.server_config import WebUIConfig
from ai_intervention_agent.service_manager import ServiceManager

PORT = 18757

REAL_LOG: Any = object()

CRASHING_WEB_UI = 'import sys\nsys.stderr.write("boom: cannot start\\n")\nsys.exit(3)\n'


@pytest.fixture(autouse=True)
def fresh_service_manager() -> Iterator[None]:
    ServiceManager._instance = None
    yield
    ServiceManager._instance = None


@pytest.fixture
def package_dir(tmp_path: Path) -> Path:
    (tmp_path / "web_ui.py").write_text("", encoding="utf-8")
    return tmp_path


@dataclass
class Run:
    error: Exception | None
    sleep: MagicMock
    popen: MagicMock
    port_wait: MagicMock


def _start(
    package_dir: Path,
    *,
    polls: list[int | None] | int | None,
    health: list[bool] | bool = False,
    log_path: Path | None = REAL_LOG,
) -> Run:
    """Run ``start_web_service`` against a fake process.

    ``polls`` is what ``process.poll()`` answers: one value per call, the last one repeating, or
    a single value for every call. ``health`` is the same for ``health_check_service``.

    A process that is still alive when the start fails is terminated, and the manager then waits
    for its port to be released by connecting to it again and again. ``time.sleep`` is patched
    here, so that wait would be a loop without a pause: on a computer with something listening on
    the port it makes thousands of connections a second and uses up the loopback ephemeral ports
    (what once failed other tests running at the same time). The wait is replaced; ``port_wait``
    records whether it was asked for.
    """
    process = MagicMock()
    process.pid = 4242
    if isinstance(polls, list):
        process.poll.side_effect = polls + [polls[-1]] * 500
    else:
        process.poll.return_value = polls
    if isinstance(health, list):
        health_patch: Any = patch.object(
            service_manager, "health_check_service", side_effect=health + [False] * 500
        )
    else:
        health_patch = patch.object(
            service_manager, "health_check_service", return_value=health
        )
    log_patch: Any = (
        contextlib.nullcontext()
        if log_path is REAL_LOG
        else patch.object(
            service_manager, "_get_web_ui_log_path", return_value=log_path
        )
    )
    error: Exception | None = None
    with (
        patch.object(service_manager, "_is_port_available", return_value=True),
        patch.object(service_manager, "NOTIFICATION_AVAILABLE", False),
        patch.object(
            service_manager.subprocess, "Popen", return_value=process
        ) as popen,
        patch.object(service_manager.time, "sleep") as sleep,
        patch.object(ServiceManager, "_wait_for_port_release") as port_wait,
        health_patch,
        log_patch,
    ):
        try:
            service_manager.start_web_service(
                WebUIConfig(host="127.0.0.1", port=PORT), package_dir
            )
        except Exception as exc:
            error = exc
    return Run(error, sleep, popen, port_wait)


class TestAProcessThatExitsEndsTheWait:
    def test_it_fails_with_the_exit_code_and_the_port(self, package_dir: Path) -> None:
        run = _start(package_dir, polls=3)
        assert isinstance(run.error, ServiceUnavailableError)
        assert run.error.code == "process_exited"
        assert "3" in str(run.error)
        assert str(PORT) in str(run.error)

    def test_it_does_not_wait_any_longer(self, package_dir: Path) -> None:
        run = _start(package_dir, polls=3)
        assert isinstance(run.error, ServiceUnavailableError)
        assert run.sleep.call_count == 0
        # nothing is left to terminate, so there is no port to wait for either
        assert run.port_wait.call_count == 0

    def test_exit_code_zero_is_a_failed_start_too(self, package_dir: Path) -> None:
        run = _start(package_dir, polls=0)
        assert isinstance(run.error, ServiceUnavailableError)
        assert run.error.code == "process_exited"
        assert "0" in str(run.error)
        assert run.sleep.call_count == 0

    def test_a_death_by_signal_shows_the_negative_code(self, package_dir: Path) -> None:
        run = _start(package_dir, polls=-9)
        assert isinstance(run.error, ServiceUnavailableError)
        assert "-9" in str(run.error)

    def test_an_exit_is_noticed_on_the_round_where_it_happens(
        self, package_dir: Path
    ) -> None:
        run = _start(package_dir, polls=[None, None, 1])
        assert isinstance(run.error, ServiceUnavailableError)
        assert run.error.code == "process_exited"
        assert run.sleep.call_count == 2

    def test_the_dead_process_is_not_left_registered(self, package_dir: Path) -> None:
        run = _start(package_dir, polls=3)
        assert run.error is not None
        assert ServiceManager().get_status() == {}


class TestTheLogFileIsNamedOnlyWhenThereIsOne:
    def test_the_message_names_the_log_file_the_process_writes_to(
        self, package_dir: Path
    ) -> None:
        run = _start(package_dir, polls=3)
        assert isinstance(run.error, ServiceUnavailableError)
        assert str(package_dir / "logs" / "web_ui.log") in str(run.error)

    def test_the_message_names_no_file_when_the_log_cannot_be_written(
        self, package_dir: Path
    ) -> None:
        run = _start(package_dir, polls=3, log_path=None)
        assert isinstance(run.error, ServiceUnavailableError)
        assert run.error.code == "process_exited"
        assert "web_ui.log" not in str(run.error)
        assert "日志" not in str(run.error)


class TestAnExitDoesNotUndoAWebUiThatAnswers:
    def test_the_other_mcp_servers_web_ui_is_used(self, package_dir: Path) -> None:
        # the check before starting, the first round, the last check after the wait
        run = _start(package_dir, polls=1, health=[False, False, True])
        assert run.error is None
        run.popen.assert_called_once()

    def test_it_is_logged_as_the_other_ones_and_not_as_a_start(
        self, package_dir: Path
    ) -> None:
        with patch.object(service_manager.logger, "info") as info:
            run = _start(package_dir, polls=1, health=[False, False, True])
        assert run.error is None
        logged = " ".join(str(call.args[0]) for call in info.call_args_list)
        assert "退出码 1" in logged
        assert "启动成功" not in logged

    def test_without_an_answer_the_same_exit_fails(self, package_dir: Path) -> None:
        run = _start(package_dir, polls=1, health=[False, False, False])
        assert isinstance(run.error, ServiceUnavailableError)
        assert run.error.code == "process_exited"


class TestALiveProcessIsLeftAlone:
    def test_one_that_never_answers_is_still_the_timeout(
        self, package_dir: Path
    ) -> None:
        run = _start(package_dir, polls=None)
        assert isinstance(run.error, ServiceTimeoutError)
        assert run.error.code == "start_timeout"
        # it is still running, so it is terminated and its port waited for, as before
        assert run.port_wait.call_count == 1

    def test_one_that_answers_late_starts_normally(self, package_dir: Path) -> None:
        run = _start(package_dir, polls=None, health=[False, False, False, True])
        assert run.error is None
        assert run.sleep.call_count == 2


def _free_port() -> int:
    with socket.socket() as probe:
        probe.bind(("127.0.0.1", 0))
        return int(probe.getsockname()[1])


class TestARealProcessThatCrashes:
    def test_it_is_reported_in_seconds_and_its_reason_is_in_the_log(
        self, tmp_path: Path
    ) -> None:
        (tmp_path / "web_ui.py").write_text(CRASHING_WEB_UI, encoding="utf-8")
        log = tmp_path / "logs" / "web_ui.log"

        started = time.monotonic()
        with (
            patch.object(service_manager, "NOTIFICATION_AVAILABLE", False),
            pytest.raises(ServiceUnavailableError) as raised,
        ):
            service_manager.start_web_service(
                WebUIConfig(host="127.0.0.1", port=_free_port()), tmp_path
            )
        elapsed = time.monotonic() - started

        assert raised.value.code == "process_exited"
        assert "3" in str(raised.value)
        assert str(log) in str(raised.value)
        assert "boom: cannot start" in log.read_text(encoding="utf-8")
        assert elapsed < 10
        assert ServiceManager().get_status() == {}

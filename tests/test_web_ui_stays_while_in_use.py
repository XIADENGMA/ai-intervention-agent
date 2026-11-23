"""The MCP process shares the Web UI with other MCP processes.

One MCP process that exits must not stop a Web UI that another process still uses, and the last
one that exits must not leave the Web UI behind. This file covers the MCP side of that: the lease
call in ``ensure_web_ui_running``, the order of ``cleanup_all``, the way the Web UI process is
started, and the SIGTERM exit path.
"""

from __future__ import annotations

import asyncio
import atexit
import os
import signal
import subprocess
import sys
import threading
from collections.abc import Iterator
from pathlib import Path
from typing import Any
from unittest.mock import MagicMock, patch

import pytest

import ai_intervention_agent.server_feedback as server_feedback
import ai_intervention_agent.service_manager as sm
from ai_intervention_agent.exceptions import ServiceUnavailableError
from ai_intervention_agent.server_config import WebUIConfig, get_target_base_url

PORT = 18983
CONFIG = WebUIConfig(host="127.0.0.1", port=PORT)
NAME = f"web_ui_{CONFIG.host}_{CONFIG.port}"


@pytest.fixture(autouse=True)
def shutdown_machinery_of_its_own(monkeypatch: pytest.MonkeyPatch) -> Iterator[None]:
    """No hook, no ``ServiceManager``, no atexit entry and no signal handler outlive a test."""
    handlers = {sig: signal.getsignal(sig) for sig in (signal.SIGINT, signal.SIGTERM)}
    monkeypatch.setattr(sm, "_pre_shutdown_hooks", [])
    monkeypatch.setattr(sm.ServiceManager, "_instance", None)
    monkeypatch.setattr(sm.ServiceManager, "_lock", threading.Lock())
    try:
        yield
    finally:
        built = sm.ServiceManager._instance
        if built is not None:
            atexit.unregister(built.cleanup_all)
        for sig, handler in handlers.items():
            signal.signal(sig, handler)


def _answer(leases: int, *, exiting: bool = False) -> dict[str, Any]:
    return {"status": "ok", "leases": leases, "exiting": exiting}


class TestWhatTheAnswerSays:
    @pytest.mark.parametrize(
        "answer",
        [_answer(1), _answer(3), {"leases": 2}, {"leases": 1, "exiting": True}],
    )
    def test_a_lease_that_is_left_means_others_use_the_web_ui(
        self, answer: dict[str, Any]
    ) -> None:
        assert sm._others_still_use_web_ui(answer) is True

    @pytest.mark.parametrize(
        "answer",
        [
            _answer(0),
            _answer(0, exiting=True),
            {"leases": -1},
            {"leases": True},
            {"leases": False},
            {"leases": "2"},
            {"leases": 2.0},
            {"leases": None},
            {},
            None,
        ],
    )
    def test_anything_else_does_not(self, answer: dict[str, Any] | None) -> None:
        assert sm._others_still_use_web_ui(answer) is False


class TestTheLeaseCalls:
    def test_the_address_is_the_one_an_mcp_process_reaches_the_web_ui_at(
        self, monkeypatch: pytest.MonkeyPatch
    ) -> None:
        keeper = MagicMock()
        monkeypatch.setattr(sm, "_lease_keeper", keeper)

        sm.keep_web_ui_lease(WebUIConfig(host="0.0.0.0", port=PORT))

        keeper.keep.assert_called_once_with(get_target_base_url("0.0.0.0", PORT))
        assert keeper.keep.call_args.args[0] != f"http://0.0.0.0:{PORT}"

    def test_a_keeper_that_fails_does_not_break_the_caller(
        self, monkeypatch: pytest.MonkeyPatch
    ) -> None:
        keeper = MagicMock()
        keeper.keep.side_effect = RuntimeError("no thread today")
        monkeypatch.setattr(sm, "_lease_keeper", keeper)

        sm.keep_web_ui_lease(CONFIG)

    def test_release_returns_what_the_web_ui_answered(
        self, monkeypatch: pytest.MonkeyPatch
    ) -> None:
        keeper = MagicMock()
        keeper.release.return_value = _answer(2)
        monkeypatch.setattr(sm, "_lease_keeper", keeper)

        assert sm.release_web_ui_lease() == _answer(2)

    def test_a_release_that_fails_is_no_answer(
        self, monkeypatch: pytest.MonkeyPatch
    ) -> None:
        keeper = MagicMock()
        keeper.release.side_effect = RuntimeError("boom")
        monkeypatch.setattr(sm, "_lease_keeper", keeper)

        assert sm.release_web_ui_lease() is None

    def test_a_process_that_never_kept_a_lease_has_nothing_to_give_back(self) -> None:
        assert sm.release_web_ui_lease() is None


class TestForgettingAProcess:
    def test_it_closes_the_pipes_and_sends_no_signal(self) -> None:
        manager = sm.ServiceManager()
        process = MagicMock()
        manager.register_process(NAME, process, CONFIG)

        manager.forget_process(NAME)

        process.stdout.close.assert_called_once()
        process.stderr.close.assert_called_once()
        process.terminate.assert_not_called()
        process.kill.assert_not_called()
        process.wait.assert_not_called()
        assert manager.get_process(NAME) is None

    def test_an_unknown_name_does_nothing(self) -> None:
        sm.ServiceManager().forget_process("web_ui_never_started")


class TestCleanupAllWithTheLease:
    @pytest.fixture
    def events(self) -> list[str]:
        return []

    @pytest.fixture
    def process(self) -> MagicMock:
        process = MagicMock()
        process.poll.return_value = None
        return process

    @pytest.fixture
    def manager(
        self, monkeypatch: pytest.MonkeyPatch, events: list[str], process: MagicMock
    ) -> sm.ServiceManager:
        manager = sm.ServiceManager()
        manager.register_process(NAME, process, CONFIG)
        monkeypatch.setattr(
            manager,
            "terminate_process",
            lambda name, *_a, **_k: events.append(f"terminate {name}") or True,
        )
        return manager

    def _release_answers(
        self, monkeypatch: pytest.MonkeyPatch, events: list[str], answer: Any
    ) -> None:
        monkeypatch.setattr(
            sm,
            "release_web_ui_lease",
            lambda: events.append("release") or answer,
        )

    def test_a_web_ui_that_others_use_is_left_running(
        self,
        manager: sm.ServiceManager,
        process: MagicMock,
        monkeypatch: pytest.MonkeyPatch,
        events: list[str],
    ) -> None:
        self._release_answers(monkeypatch, events, _answer(2))

        manager.cleanup_all(shutdown_notification_manager=False)

        assert events == ["release"]
        process.terminate.assert_not_called()
        process.kill.assert_not_called()
        process.stdout.close.assert_called_once()
        assert manager.get_process(NAME) is None

    def test_the_last_user_takes_the_web_ui_down(
        self,
        manager: sm.ServiceManager,
        monkeypatch: pytest.MonkeyPatch,
        events: list[str],
    ) -> None:
        self._release_answers(monkeypatch, events, _answer(0, exiting=True))

        manager.cleanup_all(shutdown_notification_manager=False)

        assert events == ["release", f"terminate {NAME}"]

    def test_no_answer_means_the_old_way(
        self,
        manager: sm.ServiceManager,
        monkeypatch: pytest.MonkeyPatch,
        events: list[str],
    ) -> None:
        # A Web UI from an older release has no leases, and a Web UI that is gone cannot answer.
        self._release_answers(monkeypatch, events, None)

        manager.cleanup_all(shutdown_notification_manager=False)

        assert events == ["release", f"terminate {NAME}"]

    @pytest.mark.parametrize("leases", [True, "2", -1, None, 2.5])
    def test_an_answer_that_makes_no_sense_does_not_keep_the_web_ui(
        self,
        manager: sm.ServiceManager,
        monkeypatch: pytest.MonkeyPatch,
        events: list[str],
        leases: Any,
    ) -> None:
        self._release_answers(monkeypatch, events, {"leases": leases})

        manager.cleanup_all(shutdown_notification_manager=False)

        assert events == ["release", f"terminate {NAME}"]

    def test_the_hooks_run_first_then_the_lease_goes_back_then_the_process_is_dealt_with(
        self,
        manager: sm.ServiceManager,
        monkeypatch: pytest.MonkeyPatch,
        events: list[str],
    ) -> None:
        sm.register_pre_shutdown_hook(lambda: events.append("hook"))
        self._release_answers(monkeypatch, events, _answer(0, exiting=True))

        manager.cleanup_all(shutdown_notification_manager=False)

        assert events == ["hook", "release", f"terminate {NAME}"]

    def test_a_manager_without_a_process_still_gives_the_lease_back(
        self, monkeypatch: pytest.MonkeyPatch, events: list[str]
    ) -> None:
        # This process used a Web UI that another process started.
        self._release_answers(monkeypatch, events, _answer(1))

        sm.ServiceManager().cleanup_all(shutdown_notification_manager=False)

        assert events == ["release"]


class TestWithARealProcess:
    """A process that really runs, so that "left running" is not just a mock that was not called."""

    @pytest.fixture
    def stand_in(self) -> Iterator[subprocess.Popen[bytes]]:
        process = subprocess.Popen(
            [sys.executable, "-c", "import time; time.sleep(60)"],
            stdin=subprocess.DEVNULL,
            stdout=subprocess.DEVNULL,
            stderr=subprocess.DEVNULL,
        )
        try:
            yield process
        finally:
            process.kill()
            process.wait(10)

    def test_a_web_ui_that_others_use_keeps_running(
        self,
        stand_in: subprocess.Popen[bytes],
        monkeypatch: pytest.MonkeyPatch,
    ) -> None:
        manager = sm.ServiceManager()
        manager.register_process(NAME, stand_in, CONFIG)
        monkeypatch.setattr(sm, "release_web_ui_lease", lambda: _answer(1))

        manager.cleanup_all(shutdown_notification_manager=False)

        assert stand_in.poll() is None
        assert manager.get_process(NAME) is None

    def test_the_last_user_stops_it(
        self,
        stand_in: subprocess.Popen[bytes],
        monkeypatch: pytest.MonkeyPatch,
    ) -> None:
        manager = sm.ServiceManager()
        manager.register_process(NAME, stand_in, CONFIG)
        monkeypatch.setattr(
            sm, "release_web_ui_lease", lambda: _answer(0, exiting=True)
        )

        manager.cleanup_all(shutdown_notification_manager=False)

        assert stand_in.poll() is not None
        assert manager.get_process(NAME) is None


class TestStartingTheWebUi:
    @pytest.mark.parametrize("platform", ["linux", "darwin", "freebsd14"])
    def test_on_posix_the_web_ui_gets_a_session_of_its_own(self, platform: str) -> None:
        assert sm._detached_spawn_kwargs(platform) == {"start_new_session": True}

    def test_on_windows_nothing_changes(self) -> None:
        assert sm._detached_spawn_kwargs("win32") == {}

    def test_the_default_is_this_platform(self) -> None:
        assert sm._detached_spawn_kwargs() == sm._detached_spawn_kwargs(sys.platform)

    def _start(self, package_dir: Path) -> MagicMock:
        process = MagicMock()
        process.pid = 4242
        process.poll.return_value = None
        # not running before the start, healthy after it
        health = MagicMock(side_effect=[False, True])
        with (
            patch.object(sm, "_is_port_available", return_value=True),
            patch.object(sm, "NOTIFICATION_AVAILABLE", False),
            patch.object(sm, "_get_web_ui_log_path", return_value=None),
            patch.object(sm, "health_check_service", health),
            patch.object(sm.time, "sleep"),
            patch.object(sm.subprocess, "Popen", return_value=process) as popen,
        ):
            sm.start_web_service(CONFIG, package_dir)
        return popen

    @pytest.fixture
    def package_dir(self, tmp_path: Path) -> Path:
        (tmp_path / "web_ui.py").write_text("", encoding="utf-8")
        return tmp_path

    def test_the_web_ui_is_told_to_exit_when_unused(self, package_dir: Path) -> None:
        popen = self._start(package_dir)

        args = popen.call_args.args[0]

        assert "--exit-when-unused" in args

    def test_the_flag_is_a_switch_that_takes_no_value(self, package_dir: Path) -> None:
        popen = self._start(package_dir)

        args = popen.call_args.args[0]

        assert args[-1] == "--exit-when-unused"
        assert args[args.index("--trusted-hosts") + 1] == ",".join(CONFIG.trusted_hosts)

    @pytest.mark.skipif(sys.platform == "win32", reason="POSIX sessions")
    def test_the_process_is_started_in_its_own_session(self, package_dir: Path) -> None:
        popen = self._start(package_dir)

        assert popen.call_args.kwargs["start_new_session"] is True

    def test_nothing_else_about_the_call_changed(self, package_dir: Path) -> None:
        popen = self._start(package_dir)

        kwargs = popen.call_args.kwargs
        assert kwargs["stdin"] == subprocess.DEVNULL
        assert kwargs["stdout"] == subprocess.DEVNULL
        assert kwargs["close_fds"] is True
        assert kwargs["env"]["PYTHONIOENCODING"] == "utf-8:backslashreplace"


class TestEnsureWebUiRunningTakesTheLease:
    class _Response:
        def __init__(self, status: int, body: Any) -> None:
            self.status_code = status
            self._body = body

        def json(self) -> Any:
            if isinstance(self._body, Exception):
                raise self._body
            return self._body

    class _Client:
        is_closed = False

        def __init__(self, response: Any) -> None:
            self._response = response

        async def get(self, url: str, timeout: float | None = None) -> Any:
            return self._response

    @pytest.fixture
    def keep(self, monkeypatch: pytest.MonkeyPatch) -> MagicMock:
        keep = MagicMock()
        monkeypatch.setattr(sm, "keep_web_ui_lease", keep)
        return keep

    def _run(self, *, running: bool, response: Any, start: MagicMock) -> None:
        with (
            patch.object(sm, "is_web_service_running", return_value=running),
            patch.object(sm, "start_web_service", start),
        ):
            asyncio.run(sm.ensure_web_ui_running(CONFIG, client=self._Client(response)))

    def test_a_web_ui_that_is_up_gets_the_lease_and_is_not_started(
        self, keep: MagicMock
    ) -> None:
        start = MagicMock()

        self._run(
            running=True,
            response=self._Response(200, {"status": "ok"}),
            start=start,
        )

        keep.assert_called_once_with(CONFIG)
        start.assert_not_called()

    def test_a_web_ui_that_was_just_started_gets_it_after_the_start(
        self, keep: MagicMock
    ) -> None:
        events: list[str] = []
        start = MagicMock(side_effect=lambda *_a: events.append("start"))
        keep.side_effect = lambda *_a: events.append("keep")

        self._run(running=False, response=None, start=start)

        assert events == ["start", "keep"]

    def test_a_web_ui_that_does_not_start_gets_no_lease(self, keep: MagicMock) -> None:
        start = MagicMock(
            side_effect=ServiceUnavailableError("it died", code="process_exited")
        )

        with pytest.raises(ServiceUnavailableError):
            self._run(running=False, response=None, start=start)

        keep.assert_not_called()

    @pytest.mark.parametrize(
        "response",
        [
            _Response(200, "<!doctype html>"),
            _Response(200, {"hello": "world"}),
            _Response(200, ValueError("not json")),
            _Response(503, {"status": "ok"}),
        ],
        ids=["html", "other-json", "no-json", "unavailable"],
    )
    def test_another_program_on_the_port_gets_no_lease(
        self, keep: MagicMock, response: Any
    ) -> None:
        start = MagicMock(
            side_effect=ServiceUnavailableError("port in use", code="port_in_use")
        )

        with pytest.raises(ServiceUnavailableError):
            self._run(running=True, response=response, start=start)

        keep.assert_not_called()


class TestTheSigtermExit:
    @pytest.fixture
    def events(self, monkeypatch: pytest.MonkeyPatch) -> Iterator[list[Any]]:
        events: list[Any] = []
        monkeypatch.setattr(
            os, "kill", lambda pid, sig: events.append(("kill", pid, sig))
        )
        before = signal.getsignal(signal.SIGTERM)
        try:
            yield events
        finally:
            signal.signal(signal.SIGTERM, before)

    def test_the_lease_goes_back_after_the_tasks_are_closed_and_before_the_exit(
        self, monkeypatch: pytest.MonkeyPatch, events: list[Any]
    ) -> None:
        monkeypatch.setattr(
            server_feedback,
            "_close_inflight_tasks_sync",
            lambda: events.append("close"),
        )
        monkeypatch.setattr(
            sm, "release_web_ui_lease", lambda: events.append("release")
        )

        server_feedback._close_tasks_then_die(signal.SIGTERM, None)

        assert events == ["close", "release", ("kill", os.getpid(), signal.SIGTERM)]

    def test_the_lease_goes_back_even_if_closing_the_tasks_fails(
        self, monkeypatch: pytest.MonkeyPatch, events: list[Any]
    ) -> None:
        def blow_up() -> None:
            raise RuntimeError("closing blew up")

        monkeypatch.setattr(server_feedback, "_close_inflight_tasks_sync", blow_up)
        monkeypatch.setattr(
            sm, "release_web_ui_lease", lambda: events.append("release")
        )

        with pytest.raises(RuntimeError, match="closing blew up"):
            server_feedback._close_tasks_then_die(signal.SIGTERM, None)

        assert events == ["release", ("kill", os.getpid(), signal.SIGTERM)]

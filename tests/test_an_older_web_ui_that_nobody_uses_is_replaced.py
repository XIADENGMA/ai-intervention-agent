"""A Web UI of an older release that nobody uses is stopped and replaced. Every other one is left alone.

The Web UI outlives the MCP process that started it, and every IDE window reuses it. After an
upgrade the old Web UI kept answering, and nothing of the new release reached the person: the
sign-in page, the lease that ends a Web UI nobody uses, the fixes of the page. The way out was to
find the process and stop it by hand.

Now the MCP process asks for the Web UI on its port, sees an older release, looks at its tasks, and
stops it when there is none. Each rule below is a reason not to touch a program:

1. Only a release that is older than this process: not the same one, not a newer one, not one that
   says nothing, not one whose number cannot be read.
2. Only a Web UI on this computer.
3. Only when ``GET /api/tasks`` says, in the shape of this Web UI, that there is no task at all
   (waiting, shown, or answered and not yet forgotten). Anything else is "busy" and is asked
   again at the next call.
4. Only when ``/api/health`` still says the same release at the last look before the stop.
5. Once per port in a process. A Web UI that refuses, or does not go away, is not asked again with
   every tool call.
6. A failure is never an error for the caller: the Web UI is reused, as before this change.
7. ``web_ui.replace_older_web_ui = false`` turns the whole step off: no look at the tasks, no stop.

The Web UI is played by a small server on a real port, and by the real routes of the Web UI on a
real port. ``start_web_service`` and ``keep_web_ui_lease`` are stand-ins: no process starts.
"""

from __future__ import annotations

import asyncio
import json
import threading
import time
from collections.abc import Callable, Iterator
from dataclasses import dataclass
from http.server import BaseHTTPRequestHandler, ThreadingHTTPServer
from pathlib import Path
from typing import Any
from unittest.mock import MagicMock

import httpx
import pytest
from werkzeug.serving import BaseWSGIServer, make_server

import ai_intervention_agent.service_manager as sm
from ai_intervention_agent.config_manager import ConfigManager
from ai_intervention_agent.server_config import WebUIConfig
from ai_intervention_agent.task_queue import TaskQueue
from ai_intervention_agent.web_ui import WebFeedbackUI, get_project_version
from ai_intervention_agent.web_ui_routes import task as task_module

REPO = Path(__file__).resolve().parent.parent
OWN = "1.10.0"
OLD = "1.9.1"

# conftest's autouse fixture swaps ``httpx.Client.send`` and ``httpx.AsyncClient.send`` for stubs
# that raise (the offline guarantee). These tests speak real HTTP, but only to programs on the
# loopback that they start themselves, so they keep the originals taken here, at import time,
# before that fixture runs.
_REAL_SYNC_SEND = httpx.Client.send
_REAL_ASYNC_SEND = httpx.AsyncClient.send


def task_list(tasks: int = 0, **counts: int) -> bytes:
    """The body of ``GET /api/tasks`` for ``tasks`` waiting tasks; ``counts`` overrides the stats."""
    stats = {
        "total": tasks,
        "pending": tasks,
        "active": 0,
        "completed": 0,
        "max": 10,
        **counts,
    }
    listed = [{"task_id": f"task-{n}", "status": "pending"} for n in range(tasks)]
    body = {"success": True, "tasks": listed, "stats": stats, "server_time": 0}
    return json.dumps(body).encode()


class OldWebUi:
    """A stand-in for a Web UI of an older release, listening on a real port of the loopback.

    ``GET /api/health`` says ``{"status": "ok", "version": ...}``, ``GET /api/tasks`` lists the
    tasks as the real one does, and ``POST /api/close`` ends the program after a moment, as the
    real one does. Every request is written to ``requests``.
    """

    def __init__(
        self,
        *,
        version: object = OLD,
        tasks_answer: tuple[int, bytes] | None = None,
        close_status: int = 200,
        exits_on_close: bool = True,
        port: int = 0,
    ) -> None:
        self.version = version
        #: ``(status, version)`` for the next ``/api/health`` requests, one per request.
        self.health_answers: list[tuple[int, object]] = []
        #: The answer of ``/api/tasks``: ``None`` for an empty list.
        self.tasks_answer = tasks_answer
        self.close_status = close_status
        self.exits_on_close = exits_on_close
        #: Stop listening after this many health requests (``None``: never).
        self.stops_after_health_requests: int | None = None
        self.requests: list[tuple[str, str]] = []
        self.listening = True
        self._stop_lock = threading.Lock()
        outer = self

        class Handler(BaseHTTPRequestHandler):
            def log_message(self, format: str, *args: Any) -> None:
                return

            def _reply(self, status: int, body: bytes) -> None:
                self.send_response(status)
                self.send_header("Content-Type", "application/json")
                self.send_header("Content-Length", str(len(body)))
                self.end_headers()
                self.wfile.write(body)

            def do_GET(self) -> None:
                outer.requests.append(("GET", self.path))
                if self.path == "/api/health":
                    status, version = (
                        outer.health_answers.pop(0)
                        if outer.health_answers
                        else (200, outer.version)
                    )
                    body: dict[str, Any] = {"status": "ok" if status == 200 else "busy"}
                    if version is not None:
                        body["version"] = version
                    if outer.stops_after_health_requests == outer.requests.count(
                        ("GET", "/api/health")
                    ):
                        # Stop listening before this answer goes out, so the next connection
                        # is refused for sure and not just probably.
                        outer.stop()
                    self._reply(status, json.dumps(body).encode())
                elif self.path == "/api/tasks":
                    status, body_bytes = outer.tasks_answer or (200, task_list())
                    self._reply(status, body_bytes)
                else:
                    self._reply(404, b"")

            def do_POST(self) -> None:
                outer.requests.append(("POST", self.path))
                if self.path != "/api/close":
                    self._reply(404, b"")
                    return
                self._reply(outer.close_status, b'{"status": "success"}')
                if outer.close_status == 200 and outer.exits_on_close:
                    outer.stop_soon(0.15)

        class Server(ThreadingHTTPServer):
            daemon_threads = True
            allow_reuse_address = True

        self.server = Server(("127.0.0.1", port), Handler)
        self.port = self.server.server_port
        self.thread = threading.Thread(
            target=self.server.serve_forever,
            kwargs={"poll_interval": 0.02},
            daemon=True,
        )
        self.thread.start()

    def stop_soon(self, delay: float) -> None:
        """Stop listening in a moment, as the real Web UI does after ``/api/close``."""

        def later() -> None:
            time.sleep(delay)
            self.stop()

        threading.Thread(target=later, daemon=True).start()

    def stop(self) -> None:
        with self._stop_lock:
            if not self.listening:
                return
            self.listening = False
        self.server.shutdown()
        self.server.server_close()
        self.thread.join(5)

    def closes_asked(self) -> int:
        return self.requests.count(("POST", "/api/close"))


@dataclass
class Calls:
    """What the stand-ins for ``start_web_service`` and ``keep_web_ui_lease`` were asked."""

    start: MagicMock
    keep: MagicMock


@dataclass
class Said:
    """The lines that ``service_manager`` logged. The real logger drops repeats, so look at calls."""

    logger: MagicMock

    @property
    def warnings(self) -> list[str]:
        return [str(call.args[0]) for call in self.logger.warning.call_args_list]

    @property
    def infos(self) -> list[str]:
        return [str(call.args[0]) for call in self.logger.info.call_args_list]


@pytest.fixture(autouse=True)
def _clean_state(monkeypatch: pytest.MonkeyPatch) -> Iterator[None]:
    """Real HTTP clients, a known local version, and a short wait for a Web UI that stays."""
    monkeypatch.setattr(httpx.Client, "send", _REAL_SYNC_SEND)
    monkeypatch.setattr(httpx.AsyncClient, "send", _REAL_ASYNC_SEND)
    sm.cleanup_http_clients()
    sm.reset_web_ui_check_memory_for_testing()
    monkeypatch.setattr(sm, "_own_version", lambda: OWN)
    yield
    sm.cleanup_http_clients()
    sm.reset_web_ui_check_memory_for_testing()


@pytest.fixture
def calls(monkeypatch: pytest.MonkeyPatch) -> Calls:
    made = Calls(start=MagicMock(), keep=MagicMock())
    monkeypatch.setattr(sm, "start_web_service", made.start)
    monkeypatch.setattr(sm, "keep_web_ui_lease", made.keep)
    return made


@pytest.fixture
def said(monkeypatch: pytest.MonkeyPatch) -> Said:
    recorder = MagicMock()
    monkeypatch.setattr(sm, "logger", recorder)
    return Said(recorder)


@pytest.fixture
def old_web_ui() -> Iterator[Callable[..., OldWebUi]]:
    started: list[OldWebUi] = []

    def start(**kwargs: Any) -> OldWebUi:
        one = OldWebUi(**kwargs)
        started.append(one)
        return one

    yield start
    for one in started:
        one.stop()


def config_for(port: int, host: str = "127.0.0.1") -> WebUIConfig:
    return WebUIConfig(host=host, port=port)


def ensure(config: WebUIConfig) -> None:
    """One ``ensure_web_ui_running`` call, as an MCP tool call makes it."""

    async def main() -> None:
        # a client per event loop: the module-level one stays bound to the first loop
        async with httpx.AsyncClient(trust_env=False) as client:
            await sm.ensure_web_ui_running(config, client=client)

    asyncio.run(main())


def stays(old: OldWebUi, calls: Calls) -> None:
    """The Web UI was reused: it was not asked to stop, it still listens, and no new one starts."""
    assert old.closes_asked() == 0
    assert old.listening
    calls.start.assert_not_called()
    assert calls.keep.call_count >= 1


# ───────────────────────────── version numbers ─────────────────────────────


class TestReleaseNumbers:
    @pytest.mark.parametrize(
        ("text", "numbers"),
        [
            ("1.9.1", (1, 9, 1)),
            ("1.10.0", (1, 10)),
            ("1.10", (1, 10)),
            ("2", (2,)),
            ("2.0.0", (2,)),
            ("v2.1", (2, 1)),
            ("  1.9.1  ", (1, 9, 1)),
            ("1.9.1rc1", (1, 9, 1)),
            ("1.9.1.dev0", (1, 9, 1)),
            ("1.9.1+local", (1, 9, 1)),
            ("1.9.1-beta.2", (1, 9, 1)),
            ("2026.11.23", (2026, 11, 23)),
            ("0.0.0", (0,)),
        ],
    )
    def test_the_release_part_without_trailing_zeros(
        self, text: str, numbers: tuple[int, ...]
    ) -> None:
        assert sm._release_numbers(text) == numbers

    @pytest.mark.parametrize(
        "text",
        [
            None,
            12,
            1.5,
            ["1.9.1"],
            {"version": "1.9.1"},
            "",
            "  ",
            "unknown",
            "main",
            "-1.0",
            ".5",
        ],
        ids=repr,
    )
    def test_what_is_no_release(self, text: object) -> None:
        assert sm._release_numbers(text) is None

    def test_numbers_are_compared_as_numbers_not_as_text(self) -> None:
        nine, ten = sm._release_numbers("1.9.1"), sm._release_numbers("1.10.0")
        assert nine is not None and ten is not None
        assert nine < ten
        assert not ten < nine


class TestWhichReleasesAreOlder:
    @pytest.mark.parametrize(
        ("theirs", "older"),
        [
            ("1.9.1", True),
            ("1.9.99", True),
            ("1.9", True),
            ("0.9.0", True),
            ("1.9.1rc1", True),
            ("1.10.0", False),
            ("1.10", False),
            ("1.10.0rc1", False),
            ("1.10.0.dev3", False),
            ("1.10.1", False),
            ("1.11.0", False),
            ("2.0.0", False),
            ("", False),
            ("unknown", False),
            ("0.0.0+local", False),
            ("main", False),
            (None, False),
            (12, False),
            (["1.9.1"], False),
        ],
        ids=repr,
    )
    def test_against_a_process_that_runs_1_10_0(
        self, theirs: object, older: bool
    ) -> None:
        assert sm._is_older_than_this_process(theirs) is older

    @pytest.mark.parametrize("ours", ["", "unknown", "0.0.0+local", "main"])
    def test_a_process_that_does_not_know_its_release_replaces_nothing(
        self, monkeypatch: pytest.MonkeyPatch, ours: str
    ) -> None:
        monkeypatch.setattr(sm, "_own_version", lambda: ours)

        assert sm._is_older_than_this_process("0.0.1") is False


# ─────────────────────────── the replacement ───────────────────────────


class TestAnIdleOlderWebUiIsReplaced:
    def test_it_is_asked_to_stop_and_a_web_ui_of_this_release_starts(
        self, old_web_ui: Callable[..., OldWebUi], calls: Calls, said: Said
    ) -> None:
        old = old_web_ui()

        ensure(config_for(old.port))

        assert old.requests == [
            ("GET", "/api/health"),  # the identity check
            ("GET", "/api/health"),  # the last look at the release
            ("GET", "/api/tasks"),  # the last look at the tasks
            ("POST", "/api/close"),
        ]
        assert not old.listening
        calls.start.assert_called_once()
        assert calls.start.call_args.args[0].port == old.port
        calls.keep.assert_called_once()
        assert said.warnings == []

    def test_the_log_says_what_happened_and_why(
        self, old_web_ui: Callable[..., OldWebUi], calls: Calls, said: Said
    ) -> None:
        old = old_web_ui()

        ensure(config_for(old.port))

        stopping = [line for line in said.infos if "停掉它" in line]
        assert len(stopping) == 1
        assert OLD in stopping[0] and OWN in stopping[0]
        assert str(old.port) in stopping[0]
        assert any("已退出" in line for line in said.infos)

    def test_the_new_web_ui_takes_the_port_and_is_not_touched_again(
        self, old_web_ui: Callable[..., OldWebUi], calls: Calls
    ) -> None:
        old = old_web_ui()
        new: list[OldWebUi] = []

        def start(config: WebUIConfig, script_dir: Path) -> None:
            new.append(old_web_ui(version=OWN, port=config.port))

        calls.start.side_effect = start

        ensure(config_for(old.port))
        ensure(config_for(old.port))

        (replacement,) = new
        assert replacement.port == old.port
        assert replacement.requests == [("GET", "/api/health")]
        assert replacement.closes_asked() == 0
        assert calls.start.call_count == 1
        assert calls.keep.call_count == 2

    @pytest.mark.parametrize("host", ["127.0.0.1", "localhost", "0.0.0.0"])
    def test_the_host_names_that_reach_a_web_ui_of_this_computer(
        self, old_web_ui: Callable[..., OldWebUi], calls: Calls, host: str
    ) -> None:
        old = old_web_ui()

        ensure(config_for(old.port, host))

        assert old.closes_asked() == 1
        calls.start.assert_called_once()

    def test_any_release_older_than_this_process_counts(
        self, old_web_ui: Callable[..., OldWebUi], calls: Calls
    ) -> None:
        old = old_web_ui(version="0.9.0")

        ensure(config_for(old.port))

        assert old.closes_asked() == 1


# ───────────────────────── what is left alone ─────────────────────────


class TestAWebUiThatIsNotOlderIsNotEvenAskedAboutItsTasks:
    @pytest.mark.parametrize(
        "version",
        [
            OWN,
            "1.10",
            "1.10.0rc1",
            "1.11.0",
            "2.0.0",
            None,
            "",
            "unknown",
            "0.0.0+local",
            "main",
            12,
            ["1.9.1"],
        ],
        ids=repr,
    )
    def test_only_the_identity_check_is_made(
        self,
        old_web_ui: Callable[..., OldWebUi],
        calls: Calls,
        said: Said,
        version: object,
    ) -> None:
        other = old_web_ui(version=version)

        ensure(config_for(other.port))

        assert other.requests == [("GET", "/api/health")]
        stays(other, calls)


class TestAWebUiThatHasATaskIsKeptAndAskedAgainLater:
    ANSWERS = {
        "one-waiting": task_list(1),
        "listed-but-counted-as-nothing": task_list(1, total=0, pending=0),
        "counted-but-not-listed": task_list(0, total=1),
        "pending": task_list(0, pending=1),
        "shown": task_list(0, active=1),
        "answered-not-yet-forgotten": task_list(0, completed=1),
        "three-shown": task_list(3, pending=0, active=3),
    }

    @pytest.mark.parametrize("answer", ANSWERS.values(), ids=ANSWERS.keys())
    def test_it_is_reused_and_replaced_when_the_tasks_are_gone(
        self,
        old_web_ui: Callable[..., OldWebUi],
        calls: Calls,
        said: Said,
        answer: bytes,
    ) -> None:
        old = old_web_ui(tasks_answer=(200, answer))
        config = config_for(old.port)

        ensure(config)

        stays(old, calls)
        (line,) = said.warnings
        assert "还有任务没处理完" in line
        assert OLD in line and OWN in line

        old.tasks_answer = None
        ensure(config)

        assert old.closes_asked() == 1
        calls.start.assert_called_once()
        assert len(said.warnings) == 1

    def test_a_busy_web_ui_is_looked_at_again_with_every_call(
        self, old_web_ui: Callable[..., OldWebUi], calls: Calls, said: Said
    ) -> None:
        old = old_web_ui(tasks_answer=(200, task_list(1)))
        config = config_for(old.port)

        for _ in range(3):
            ensure(config)

        assert old.requests.count(("GET", "/api/tasks")) == 3
        assert len(said.warnings) == 1
        stays(old, calls)


class TestAWebUiThatDoesNotAnswerLikeThisWebUiIsKept:
    UNREADABLE = {
        "no-such-route": (404, b""),
        "server-error": (500, b"boom"),
        "token-wanted": (401, b'{"error": "token_required"}'),
        "empty": (200, b""),
        "html": (200, b"<html><body>hello</body></html>"),
        "a-list": (200, b"[]"),
        "null": (200, b"null"),
        "no-success-flag": (
            200,
            b'{"tasks": [], "stats": {"total": 0, "pending": 0, "active": 0, "completed": 0}}',
        ),
        "success-false": (
            200,
            b'{"success": false, "tasks": [], "stats": {"total": 0, "pending": 0, "active": 0, "completed": 0}}',
        ),
        "success-as-text": (
            200,
            b'{"success": "true", "tasks": [], "stats": {"total": 0, "pending": 0, "active": 0, "completed": 0}}',
        ),
        "no-tasks": (
            200,
            b'{"success": true, "stats": {"total": 0, "pending": 0, "active": 0, "completed": 0}}',
        ),
        "tasks-not-a-list": (
            200,
            b'{"success": true, "tasks": {}, "stats": {"total": 0, "pending": 0, "active": 0, "completed": 0}}',
        ),
        "no-stats": (200, b'{"success": true, "tasks": []}'),
        "stats-not-a-dict": (200, b'{"success": true, "tasks": [], "stats": []}'),
        "a-count-is-missing": (
            200,
            b'{"success": true, "tasks": [], "stats": {"total": 0, "pending": 0, "active": 0}}',
        ),
        "a-count-is-text": (
            200,
            b'{"success": true, "tasks": [], "stats": {"total": "0", "pending": 0, "active": 0, "completed": 0}}',
        ),
        "a-count-is-null": (
            200,
            b'{"success": true, "tasks": [], "stats": {"total": null, "pending": 0, "active": 0, "completed": 0}}',
        ),
        "a-count-is-a-bool": (
            200,
            b'{"success": true, "tasks": [], "stats": {"total": false, "pending": 0, "active": 0, "completed": 0}}',
        ),
        "a-count-is-a-float": (
            200,
            b'{"success": true, "tasks": [], "stats": {"total": 0.0, "pending": 0, "active": 0, "completed": 0}}',
        ),
    }

    @pytest.mark.parametrize("answer", UNREADABLE.values(), ids=UNREADABLE.keys())
    def test_it_is_reused_with_the_usual_warning(
        self,
        old_web_ui: Callable[..., OldWebUi],
        calls: Calls,
        said: Said,
        answer: tuple[int, bytes],
    ) -> None:
        old = old_web_ui(tasks_answer=answer)

        ensure(config_for(old.port))

        stays(old, calls)
        (line,) = said.warnings
        assert "还有任务没处理完" not in line
        assert OLD in line and OWN in line and "lsof" in line


class TestTheLastLookBeforeTheStop:
    def test_a_web_ui_that_says_another_release_then_is_not_stopped(
        self, old_web_ui: Callable[..., OldWebUi], calls: Calls, said: Said
    ) -> None:
        old = old_web_ui()
        old.health_answers = [(200, OLD), (200, OWN)]

        ensure(config_for(old.port))

        assert ("GET", "/api/tasks") not in old.requests
        assert old.closes_asked() == 0
        assert old.listening
        # nothing is left to stop: the caller carries on as with no Web UI (it finds this one)
        calls.start.assert_called_once()
        assert said.warnings == []

    def test_a_web_ui_that_is_gone_is_not_asked_anything_more(
        self, old_web_ui: Callable[..., OldWebUi], calls: Calls, said: Said
    ) -> None:
        old = old_web_ui()
        old.stops_after_health_requests = 1

        ensure(config_for(old.port))

        assert ("GET", "/api/tasks") not in old.requests
        assert old.closes_asked() == 0
        calls.start.assert_called_once()

    @pytest.mark.parametrize("status", [500, 503])
    def test_a_web_ui_that_fails_the_second_look_is_kept(
        self,
        old_web_ui: Callable[..., OldWebUi],
        calls: Calls,
        said: Said,
        status: int,
    ) -> None:
        old = old_web_ui()
        old.health_answers = [(200, OLD), (status, None)]

        ensure(config_for(old.port))

        assert ("GET", "/api/tasks") not in old.requests
        stays(old, calls)
        (line,) = said.warnings
        assert OLD in line


class TestAWebUiThatRefusesOrStaysIsReusedOnceAndNotAskedAgain:
    @pytest.mark.parametrize("status", [403, 404, 500])
    def test_a_refused_stop_is_reported_and_not_repeated(
        self,
        old_web_ui: Callable[..., OldWebUi],
        calls: Calls,
        said: Said,
        status: int,
    ) -> None:
        old = old_web_ui(close_status=status)
        config = config_for(old.port)

        ensure(config)
        ensure(config)
        ensure(config)

        assert old.closes_asked() == 1
        assert old.listening
        calls.start.assert_not_called()
        assert calls.keep.call_count == 3
        refused = [line for line in said.warnings if "拒绝了停止请求" in line]
        assert len(refused) == 1
        assert f"HTTP {status}" in refused[0]
        assert any(OLD in line and "lsof" in line for line in said.warnings)

    def test_a_web_ui_that_does_not_go_away_is_reported_and_not_asked_again(
        self,
        old_web_ui: Callable[..., OldWebUi],
        calls: Calls,
        said: Said,
        monkeypatch: pytest.MonkeyPatch,
    ) -> None:
        monkeypatch.setattr(sm, "_REPLACE_EXIT_WAIT_SECONDS", 0.6)
        old = old_web_ui(exits_on_close=False)
        config = config_for(old.port)

        ensure(config)
        ensure(config)

        assert old.closes_asked() == 1
        assert old.listening
        calls.start.assert_not_called()
        assert calls.keep.call_count == 2
        assert len([line for line in said.warnings if "没有退出" in line]) == 1

    def test_another_port_is_tried_on_its_own(
        self, old_web_ui: Callable[..., OldWebUi], calls: Calls
    ) -> None:
        refuses = old_web_ui(close_status=403)
        listens = old_web_ui()

        ensure(config_for(refuses.port))
        ensure(config_for(listens.port))

        assert refuses.closes_asked() == 1
        assert listens.closes_asked() == 1
        assert not listens.listening

    def test_a_stop_request_that_times_out_keeps_the_web_ui(
        self,
        old_web_ui: Callable[..., OldWebUi],
        monkeypatch: pytest.MonkeyPatch,
        said: Said,
    ) -> None:
        old = old_web_ui()
        real = sm.create_http_session(config_for(old.port))

        class Slow:
            def get(self, *args: Any, **kwargs: Any) -> Any:
                return real.get(*args, **kwargs)

            def post(self, *args: Any, **kwargs: Any) -> Any:
                raise httpx.ReadTimeout("too slow")

        monkeypatch.setattr(sm, "create_http_session", lambda config: Slow())

        outcome = sm._replace_older_web_ui(config_for(old.port), OLD)

        assert outcome == "kept"
        assert old.listening

    def test_nothing_that_goes_wrong_reaches_the_caller(
        self, monkeypatch: pytest.MonkeyPatch
    ) -> None:
        def broken(config: WebUIConfig) -> Any:
            raise RuntimeError("no client")

        monkeypatch.setattr(sm, "create_http_session", broken)

        assert sm._replace_older_web_ui(config_for(18999), OLD) == "kept"


class TestOnlyAWebUiOnThisComputerIsStopped:
    @pytest.mark.parametrize(
        "host",
        [
            "192.0.2.7",
            "10.1.2.3",
            "192.168.10.5",
            "example.com",
            "fe80::1",
            "2001:db8::1",
        ],
    )
    def test_another_address_is_not_ours_to_stop(
        self, monkeypatch: pytest.MonkeyPatch, host: str
    ) -> None:
        asked: list[str] = []

        def session(config: WebUIConfig) -> Any:
            asked.append(config.host)
            raise AssertionError("no request goes to another computer")

        monkeypatch.setattr(sm, "create_http_session", session)

        assert sm._replace_older_web_ui(config_for(18998, host), OLD) == "kept"
        assert asked == []

    @pytest.mark.parametrize(
        "host", ["127.0.0.1", "127.0.0.2", "localhost", "::1", "0.0.0.0", "::"]
    )
    def test_these_hosts_are_this_computer(
        self, monkeypatch: pytest.MonkeyPatch, host: str
    ) -> None:
        asked: list[str] = []

        def session(config: WebUIConfig) -> Any:
            asked.append(config.host)
            raise RuntimeError("stop here")

        monkeypatch.setattr(sm, "create_http_session", session)

        assert sm._replace_older_web_ui(config_for(18997, host), OLD) == "kept"
        assert asked == [host]

    def test_a_release_that_is_not_older_never_reaches_the_network(
        self, monkeypatch: pytest.MonkeyPatch
    ) -> None:
        def session(config: WebUIConfig) -> Any:
            raise AssertionError("no request for a release that is not older")

        monkeypatch.setattr(sm, "create_http_session", session)

        for theirs in (OWN, "1.11.0", "", "unknown", "main"):
            assert sm._replace_older_web_ui(config_for(18996), theirs) == "kept"


class TestCallsThatRunTogether:
    def test_two_calls_at_once_stop_the_web_ui_once(
        self, old_web_ui: Callable[..., OldWebUi]
    ) -> None:
        old = old_web_ui()
        config = config_for(old.port)
        barrier = threading.Barrier(2)
        outcomes: list[str] = []

        def call() -> None:
            barrier.wait(5)
            outcomes.append(sm._replace_older_web_ui(config, OLD))

        threads = [threading.Thread(target=call) for _ in range(2)]
        for thread in threads:
            thread.start()
        for thread in threads:
            thread.join(30)

        assert outcomes == ["replaced", "replaced"]
        assert old.closes_asked() == 1
        assert not old.listening

    def test_a_call_that_comes_after_the_stop_finds_nothing_left_to_stop(
        self, old_web_ui: Callable[..., OldWebUi]
    ) -> None:
        old = old_web_ui()
        config = config_for(old.port)

        first = sm._replace_older_web_ui(config, OLD)
        second = sm._replace_older_web_ui(config, OLD)

        assert (first, second) == ("replaced", "replaced")
        assert old.closes_asked() == 1


# ───────────────────────────── the switch ─────────────────────────────


def switched(port: int, *, on: bool) -> WebUIConfig:
    return WebUIConfig(host="127.0.0.1", port=port, replace_older_web_ui=on)


class TestTheSwitchValue:
    @pytest.mark.parametrize(
        "value",
        [
            False,
            0,
            0.0,
            "false",
            "False",
            "FALSE",
            " false ",
            "0",
            "no",
            "No",
            "n",
            "off",
            "OFF",
            "Disabled",
        ],
        ids=repr,
    )
    def test_what_turns_it_off(self, value: object) -> None:
        assert sm._switch_is_on(value) is False

    @pytest.mark.parametrize(
        "value",
        [
            True,
            1,
            2,
            -1,
            0.5,
            "true",
            "TRUE",
            "1",
            "yes",
            "on",
            "y",
            "",
            "  ",
            "maybe",
            "falsey",
            "nope",
            None,
            [],
            {},
            pytest.param(object(), id="an-object"),
        ],
        ids=repr,
    )
    def test_everything_else_leaves_it_on(self, value: object) -> None:
        assert sm._switch_is_on(value) is True

    def test_it_is_on_in_a_config_that_says_nothing(self) -> None:
        assert WebUIConfig(host="127.0.0.1", port=8080).replace_older_web_ui is True


class TestTheSwitchComesFromTheFile:
    @pytest.fixture(autouse=True)
    def _no_environment_and_no_old_cache(
        self, monkeypatch: pytest.MonkeyPatch
    ) -> Iterator[None]:
        for name in (
            sm._ENV_WEB_UI_HOST,
            sm._ENV_WEB_UI_PORT,
            sm._ENV_WEB_UI_LANGUAGE,
        ):
            monkeypatch.delenv(name, raising=False)
        sm.invalidate_web_ui_config_cache()
        yield
        sm.invalidate_web_ui_config_cache()

    def load(
        self, monkeypatch: pytest.MonkeyPatch, tmp_path: Path, web_ui: str
    ) -> WebUIConfig:
        """``get_web_ui_config()`` for a real ``config.toml`` whose ``[web_ui]`` holds ``web_ui``."""
        path = tmp_path / "config.toml"
        path.write_text(f"[web_ui]\n{web_ui}\n", encoding="utf-8")
        manager = ConfigManager(str(path))
        monkeypatch.setattr(sm, "get_config", lambda: manager)
        sm.invalidate_web_ui_config_cache()
        config, _ = sm.get_web_ui_config()
        return config

    def test_a_file_without_the_key_leaves_it_on(
        self, monkeypatch: pytest.MonkeyPatch, tmp_path: Path
    ) -> None:
        assert self.load(monkeypatch, tmp_path, "port = 8080").replace_older_web_ui

    def test_false_turns_it_off(
        self, monkeypatch: pytest.MonkeyPatch, tmp_path: Path
    ) -> None:
        config = self.load(monkeypatch, tmp_path, "replace_older_web_ui = false")

        assert config.replace_older_web_ui is False

    def test_true_leaves_it_on(
        self, monkeypatch: pytest.MonkeyPatch, tmp_path: Path
    ) -> None:
        config = self.load(monkeypatch, tmp_path, "replace_older_web_ui = true")

        assert config.replace_older_web_ui is True

    @pytest.mark.parametrize("word", ["no", "off", "0", "false", "n"])
    def test_a_word_for_no_turns_it_off(
        self, monkeypatch: pytest.MonkeyPatch, tmp_path: Path, word: str
    ) -> None:
        config = self.load(monkeypatch, tmp_path, f'replace_older_web_ui = "{word}"')

        assert config.replace_older_web_ui is False

    @pytest.mark.parametrize("value", ['"maybe"', '"nonsense"', "[]", "3.5"])
    def test_a_value_that_means_nothing_leaves_it_on_and_breaks_nothing(
        self, monkeypatch: pytest.MonkeyPatch, tmp_path: Path, value: str
    ) -> None:
        config = self.load(monkeypatch, tmp_path, f"replace_older_web_ui = {value}")

        assert config.replace_older_web_ui is True

    def test_the_template_names_the_key_with_the_default_of_the_code(self) -> None:
        template = (REPO / "config.toml.default").read_text(encoding="utf-8")

        assert "\nreplace_older_web_ui = true\n" in template


class TestTheSwitchOff:
    def test_the_old_web_ui_is_reused_and_nothing_is_asked_about_its_tasks(
        self, old_web_ui: Callable[..., OldWebUi], calls: Calls, said: Said
    ) -> None:
        old = old_web_ui()

        ensure(switched(old.port, on=False))

        stays(old, calls)
        assert old.requests == [("GET", "/api/health")]

    def test_the_warning_names_the_key_and_both_releases(
        self, old_web_ui: Callable[..., OldWebUi], calls: Calls, said: Said
    ) -> None:
        old = old_web_ui()

        ensure(switched(old.port, on=False))

        (line,) = said.warnings
        assert "web_ui.replace_older_web_ui" in line
        assert "false" in line and "true" in line
        assert OLD in line and OWN in line

    def test_the_warning_comes_once_however_often_the_tools_are_called(
        self, old_web_ui: Callable[..., OldWebUi], calls: Calls, said: Said
    ) -> None:
        old = old_web_ui()
        config = switched(old.port, on=False)

        for _ in range(4):
            ensure(config)

        assert len(said.warnings) == 1
        assert old.requests == [("GET", "/api/health")] * 4
        assert calls.keep.call_count == 4

    def test_a_busy_web_ui_is_not_asked_about_its_tasks_either(
        self, old_web_ui: Callable[..., OldWebUi], calls: Calls, said: Said
    ) -> None:
        old = old_web_ui(tasks_answer=(200, task_list(2)))

        ensure(switched(old.port, on=False))

        assert ("GET", "/api/tasks") not in old.requests
        (line,) = said.warnings
        assert "web_ui.replace_older_web_ui" in line
        assert "还有任务没处理完" not in line

    def test_the_try_of_the_port_is_not_used_up(
        self, old_web_ui: Callable[..., OldWebUi], calls: Calls
    ) -> None:
        old = old_web_ui()

        ensure(switched(old.port, on=False))
        ensure(switched(old.port, on=False))
        assert old.closes_asked() == 0

        ensure(switched(old.port, on=True))

        assert old.closes_asked() == 1
        calls.start.assert_called_once()

    @pytest.mark.parametrize(
        "version", [OWN, "1.11.0", None, "unknown", "main", ""], ids=repr
    )
    def test_a_web_ui_that_is_not_older_gets_the_warning_it_always_got(
        self,
        old_web_ui: Callable[..., OldWebUi],
        calls: Calls,
        said: Said,
        version: object,
    ) -> None:
        old = old_web_ui(version=version)

        ensure(switched(old.port, on=False))

        stays(old, calls)
        assert old.requests == [("GET", "/api/health")]
        assert all("replace_older_web_ui" not in line for line in said.warnings)


class TestTheSwitchOnIsTheDefault:
    def test_an_idle_older_web_ui_is_replaced_without_any_setting(
        self, old_web_ui: Callable[..., OldWebUi], calls: Calls
    ) -> None:
        old = old_web_ui()

        ensure(config_for(old.port))

        assert old.closes_asked() == 1
        calls.start.assert_called_once()


# ───────────────────── the real routes of the Web UI ─────────────────────


@dataclass
class RealWebUi:
    port: int
    queue: TaskQueue
    server: BaseWSGIServer
    closed: threading.Event

    def listening(self) -> bool:
        return not self.closed.is_set()


@pytest.fixture
def real_web_ui(monkeypatch: pytest.MonkeyPatch) -> Iterator[RealWebUi]:
    """The real Flask app on a real port, with an empty queue of its own.

    ``/api/close`` of the real Web UI sends SIGINT to its own process. Here that process is the
    test run, so ``shutdown_server`` is replaced by one that stops this server only.
    """
    queue = TaskQueue(max_tasks=10)
    monkeypatch.setattr(task_module, "get_task_queue", lambda: queue)
    ui = WebFeedbackUI(prompt="", task_id=None, host="127.0.0.1", port=0)
    ui.app.config["TESTING"] = True
    ui.limiter.enabled = False
    server: BaseWSGIServer = make_server("127.0.0.1", 0, ui.app, threaded=True)
    ui.port = server.server_port
    thread = threading.Thread(target=server.serve_forever, daemon=True)
    thread.start()
    closed = threading.Event()

    def stop_this_server(self: WebFeedbackUI) -> None:
        if closed.is_set():
            return
        closed.set()
        server.shutdown()
        server.server_close()

    monkeypatch.setattr(WebFeedbackUI, "shutdown_server", stop_this_server)
    try:
        yield RealWebUi(
            port=server.server_port, queue=queue, server=server, closed=closed
        )
    finally:
        stop_this_server(ui)
        thread.join(10)


class TestTheRealWebUiAnswersInTheShapeThatIsRelied:
    """The rules lean on three routes. If one of them changes its shape, this class fails."""

    def test_an_idle_real_web_ui_of_an_older_release_is_replaced(
        self,
        real_web_ui: RealWebUi,
        calls: Calls,
        said: Said,
        monkeypatch: pytest.MonkeyPatch,
    ) -> None:
        monkeypatch.setattr(sm, "_own_version", lambda: "99.0.0")

        ensure(config_for(real_web_ui.port))

        assert not real_web_ui.listening()
        calls.start.assert_called_once()
        assert said.warnings == []

    def test_a_real_web_ui_with_a_waiting_task_is_kept(
        self,
        real_web_ui: RealWebUi,
        calls: Calls,
        said: Said,
        monkeypatch: pytest.MonkeyPatch,
    ) -> None:
        monkeypatch.setattr(sm, "_own_version", lambda: "99.0.0")
        assert real_web_ui.queue.add_task("waiting", "a question")

        ensure(config_for(real_web_ui.port))

        assert real_web_ui.listening()
        calls.start.assert_not_called()
        (line,) = said.warnings
        assert "还有任务没处理完" in line

    def test_a_real_web_ui_that_was_just_answered_is_kept_until_it_forgets(
        self,
        real_web_ui: RealWebUi,
        calls: Calls,
        said: Said,
        monkeypatch: pytest.MonkeyPatch,
    ) -> None:
        monkeypatch.setattr(sm, "_own_version", lambda: "99.0.0")
        assert real_web_ui.queue.add_task("answered", "a question")
        assert real_web_ui.queue.complete_task("answered", {"user_input": "yes"})

        ensure(config_for(real_web_ui.port))

        assert real_web_ui.listening()
        calls.start.assert_not_called()

    def test_a_real_web_ui_of_this_release_is_left_alone(
        self,
        real_web_ui: RealWebUi,
        calls: Calls,
        said: Said,
        monkeypatch: pytest.MonkeyPatch,
    ) -> None:
        monkeypatch.setattr(sm, "_own_version", get_project_version)

        ensure(config_for(real_web_ui.port))

        assert real_web_ui.listening()
        calls.start.assert_not_called()
        assert said.warnings == []


# ──────────────────────── the troubleshooting guide ────────────────────────


class TestTheGuidesSayWhatTheCodeDoes:
    SENTENCES = {
        "docs/troubleshooting.md": (
            "the MCP server stops it and starts one of its own release",
            "holds no task",
            "A Web UI that you started by hand counts too",
            "Each MCP process does this at most once per port",
            "Set `web_ui.replace_older_web_ui = false` to turn this off",
        ),
        "docs/troubleshooting.zh-CN.md": (
            "MCP 服务会停掉它，再起一个自己这个版本的",
            "没有任何任务",
            "你手动启动的 Web UI 也算",
            "每个 MCP 进程对同一个端口最多这样换一次",
            "要关掉这个行为，设置 `web_ui.replace_older_web_ui = false`",
        ),
    }

    @pytest.mark.parametrize("path", SENTENCES.keys())
    def test_the_guide_names_the_rule(self, path: str) -> None:
        # Without any white space: the guides wrap their lines in the middle of a sentence.
        text = "".join((REPO / path).read_text(encoding="utf-8").split())

        for sentence in self.SENTENCES[path]:
            assert "".join(sentence.split()) in text, f"{path} does not say: {sentence}"

    @pytest.mark.parametrize(
        "path", ["docs/configuration.md", "docs/configuration.zh-CN.md"]
    )
    def test_the_configuration_guide_lists_the_key_twice(self, path: str) -> None:
        """Once for when an edit takes effect, once in the table of the ``web_ui`` keys."""
        text = (REPO / path).read_text(encoding="utf-8")

        assert text.count("replace_older_web_ui") == 2

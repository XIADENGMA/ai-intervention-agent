"""A real Web UI process that the MCP server starts leaves when its last lease is gone.

The other lease tests use fakes. These start the Web UI script as a process, talk to it over
loopback HTTP, and look at whether the process is still there.
"""

from __future__ import annotations

import json
import signal
import socket
import subprocess
import sys
import time
import urllib.error
import urllib.request
from collections.abc import Callable, Iterator
from dataclasses import dataclass
from pathlib import Path
from typing import Any

import httpx
import pytest

import ai_intervention_agent.service_manager as sm
from ai_intervention_agent.web_ui_lease_keeper import LeaseKeeper

# tests/conftest.py makes every ``httpx.Client.send`` raise, so that no test reaches a network.
# The keeper really talks to a loopback Web UI here, so keep the real one from import time.
_REAL_CLIENT_SEND = httpx.Client.send

WEB_UI_SCRIPT = Path(sm.__file__).resolve().parent / "web_ui.py"
HOLDER_A = "process-a-0001"
HOLDER_B = "process-b-0002"
START_TIMEOUT = 60.0

# A background job of a script that is not interactive starts with SIGINT ignored, and a process
# keeps that setting for the programs that it starts. This launcher sets it, then runs the Web UI.
IGNORE_SIGINT_THEN_RUN = (
    "import os, signal, sys; "
    "signal.signal(signal.SIGINT, signal.SIG_IGN); "
    "os.execv(sys.executable, [sys.executable, *sys.argv[1:]])"
)

# A program that only uses a Web UI that another one started. It holds a lease until its input
# closes, then ends the normal way. It never makes a ``ServiceManager``.
HOLDS_A_LEASE_UNTIL_INPUT_CLOSES = """
import sys
from ai_intervention_agent import service_manager
from ai_intervention_agent.server_config import WebUIConfig

service_manager.keep_web_ui_lease(WebUIConfig(host="127.0.0.1", port=int(sys.argv[1])))
print("ready", flush=True)
sys.stdin.read()
"""


def _free_port() -> int:
    with socket.socket(socket.AF_INET, socket.SOCK_STREAM) as probe:
        probe.bind(("127.0.0.1", 0))
        return int(probe.getsockname()[1])


@dataclass
class WebUiProcess:
    process: subprocess.Popen[bytes]
    port: int
    log: Path

    @property
    def url(self) -> str:
        return f"http://127.0.0.1:{self.port}"

    def alive(self) -> bool:
        return self.process.poll() is None

    def post(self, path: str, holder: str) -> dict[str, Any]:
        request = urllib.request.Request(
            f"{self.url}{path}",
            data=json.dumps({"holder": holder}).encode(),
            headers={"Content-Type": "application/json"},
            method="POST",
        )
        with urllib.request.urlopen(request, timeout=5) as response:
            return json.loads(response.read())

    def healthy(self) -> bool:
        try:
            with urllib.request.urlopen(
                f"{self.url}/api/health", timeout=2
            ) as response:
                return response.status == 200
        except (urllib.error.URLError, OSError):
            return False

    def exited_within(self, seconds: float) -> bool:
        try:
            self.process.wait(timeout=seconds)
        except subprocess.TimeoutExpired:
            return False
        return True

    def port_is_free(self) -> bool:
        with socket.socket(socket.AF_INET, socket.SOCK_STREAM) as probe:
            probe.settimeout(1)
            return probe.connect_ex(("127.0.0.1", self.port)) != 0


@pytest.fixture
def start_web_ui(tmp_path: Path) -> Iterator[Callable[..., WebUiProcess]]:
    started: list[WebUiProcess] = []

    def start(*, exit_when_unused: bool, ignore_sigint: bool = False) -> WebUiProcess:
        port = _free_port()
        launcher = (
            [sys.executable, "-c", IGNORE_SIGINT_THEN_RUN] if ignore_sigint else []
        )
        args = [
            *(launcher or [sys.executable]),
            "-u",
            str(WEB_UI_SCRIPT),
            "--prompt",
            "",
            "--predefined-options",
            "",
            "--host",
            "127.0.0.1",
            "--port",
            str(port),
        ]
        if exit_when_unused:
            args.append("--exit-when-unused")
        log = tmp_path / f"web_ui_{port}.log"
        with log.open("wb") as log_file:
            process = subprocess.Popen(
                args,
                stdin=subprocess.DEVNULL,
                stdout=subprocess.DEVNULL,
                stderr=log_file,
                env=sm._web_ui_child_env(),
                cwd=tmp_path,
            )
        web_ui = WebUiProcess(process, port, log)
        started.append(web_ui)
        deadline = time.monotonic() + START_TIMEOUT
        while not web_ui.healthy():
            if not web_ui.alive() or time.monotonic() > deadline:
                pytest.fail(
                    f"the Web UI did not start (exit code {process.poll()}):\n"
                    + log.read_text(encoding="utf-8", errors="replace")[-2000:]
                )
            time.sleep(0.1)
        return web_ui

    yield start

    for web_ui in started:
        if web_ui.alive():
            web_ui.process.kill()
        web_ui.process.wait(10)


class TestAWebUiThatTheMcpServerStarts:
    def test_it_stays_while_a_lease_is_left_and_leaves_with_the_last_one(
        self, start_web_ui: Callable[..., WebUiProcess]
    ) -> None:
        web_ui = start_web_ui(exit_when_unused=True)
        assert web_ui.post("/api/lease", HOLDER_A) == {
            "status": "ok",
            "leases": 1,
            "exits_when_unused": True,
        }
        assert web_ui.post("/api/lease", HOLDER_B)["leases"] == 2

        first = web_ui.post("/api/lease/release", HOLDER_A)

        assert first == {"status": "ok", "leases": 1, "exiting": False}
        # the exit that a last release causes would have come by now
        assert not web_ui.exited_within(2.0)
        assert web_ui.healthy()

        last = web_ui.post("/api/lease/release", HOLDER_B)

        assert last == {"status": "ok", "leases": 0, "exiting": True}
        assert web_ui.exited_within(30), web_ui.log.read_text(errors="replace")[-2000:]
        assert web_ui.port_is_free()

    @pytest.mark.skipif(sys.platform == "win32", reason="Windows has no ignored SIGINT")
    def test_it_leaves_although_the_process_that_started_it_ignores_sigint(
        self, start_web_ui: Callable[..., WebUiProcess]
    ) -> None:
        web_ui = start_web_ui(exit_when_unused=True, ignore_sigint=True)
        # the test means nothing unless SIGINT really does nothing to this process
        web_ui.process.send_signal(signal.SIGINT)
        assert not web_ui.exited_within(1.5)
        assert web_ui.healthy()
        web_ui.post("/api/lease", HOLDER_A)

        last = web_ui.post("/api/lease/release", HOLDER_A)

        assert last == {"status": "ok", "leases": 0, "exiting": True}
        assert web_ui.exited_within(30), web_ui.log.read_text(errors="replace")[-2000:]
        assert web_ui.port_is_free()

    def test_a_lease_that_comes_back_in_time_keeps_it(
        self, start_web_ui: Callable[..., WebUiProcess]
    ) -> None:
        web_ui = start_web_ui(exit_when_unused=True)
        web_ui.post("/api/lease", HOLDER_A)

        web_ui.post("/api/lease/release", HOLDER_A)
        # the exit check comes half a second later; a new MCP process takes a lease first
        web_ui.post("/api/lease", HOLDER_B)

        assert not web_ui.exited_within(2.5)
        assert web_ui.healthy()


class TestAProcessThatOnlyUsesTheWebUi:
    def test_it_gives_its_lease_back_when_it_ends(
        self, start_web_ui: Callable[..., WebUiProcess], tmp_path: Path
    ) -> None:
        web_ui = start_web_ui(exit_when_unused=True)
        web_ui.post("/api/lease", HOLDER_A)  # keeps the Web UI up
        with (tmp_path / "user.log").open("wb") as log_file:
            user = subprocess.Popen(
                [
                    sys.executable,
                    "-c",
                    HOLDS_A_LEASE_UNTIL_INPUT_CLOSES,
                    str(web_ui.port),
                ],
                stdin=subprocess.PIPE,
                stdout=subprocess.DEVNULL,
                stderr=log_file,
            )
        try:
            deadline = time.monotonic() + 30
            leases = web_ui.post("/api/lease", HOLDER_A)["leases"]
            while leases < 2 and time.monotonic() < deadline:
                time.sleep(0.1)
                leases = web_ui.post("/api/lease", HOLDER_A)["leases"]
            assert leases == 2, (tmp_path / "user.log").read_text(errors="replace")[
                -2000:
            ]

            assert user.stdin is not None
            user.stdin.close()
            assert user.wait(timeout=30) == 0

            # its lease is gone now, not 30 seconds from now
            assert web_ui.post("/api/lease", HOLDER_A)["leases"] == 1
        finally:
            if user.poll() is None:
                user.kill()
                user.wait(10)


class TestAWebUiThatAPersonStarted:
    def test_it_stays_after_the_last_release(
        self, start_web_ui: Callable[..., WebUiProcess]
    ) -> None:
        web_ui = start_web_ui(exit_when_unused=False)
        assert web_ui.post("/api/lease", HOLDER_A)["exits_when_unused"] is False

        released = web_ui.post("/api/lease/release", HOLDER_A)

        assert released == {"status": "ok", "leases": 0, "exiting": False}
        assert not web_ui.exited_within(3.0)
        assert web_ui.healthy()


class TestTheKeeperAgainstARealWebUi:
    @pytest.fixture(autouse=True)
    def real_http(self, monkeypatch: pytest.MonkeyPatch) -> None:
        monkeypatch.setattr(httpx.Client, "send", _REAL_CLIENT_SEND)

    def test_the_keeper_takes_a_lease_renews_it_and_gives_it_back(
        self, start_web_ui: Callable[..., WebUiProcess]
    ) -> None:
        web_ui = start_web_ui(exit_when_unused=True)
        keeper = LeaseKeeper(renew_seconds=0.2)
        try:
            keeper.keep(web_ui.url)
            # another process holds a lease too, and sees both
            deadline = time.monotonic() + 10
            seen = 0
            while seen < 2 and time.monotonic() < deadline:
                seen = web_ui.post("/api/lease", HOLDER_B)["leases"]
                time.sleep(0.05)
            assert seen == 2

            answer = keeper.release()

            assert answer == {"status": "ok", "leases": 1, "exiting": False}
            assert not web_ui.exited_within(2.0)

            last = web_ui.post("/api/lease/release", HOLDER_B)

            assert last["exiting"] is True
            assert web_ui.exited_within(30)
        finally:
            keeper.abandon()

    def test_the_last_keeper_to_release_ends_the_web_ui(
        self, start_web_ui: Callable[..., WebUiProcess]
    ) -> None:
        web_ui = start_web_ui(exit_when_unused=True)
        keeper = LeaseKeeper(renew_seconds=0.2)
        try:
            keeper.keep(web_ui.url)
            deadline = time.monotonic() + 10
            while keeper._leased_url is None and time.monotonic() < deadline:
                time.sleep(0.05)
            assert keeper._leased_url == web_ui.url

            answer = keeper.release()

            assert answer == {"status": "ok", "leases": 0, "exiting": True}
            assert web_ui.exited_within(30)
        finally:
            keeper.abandon()

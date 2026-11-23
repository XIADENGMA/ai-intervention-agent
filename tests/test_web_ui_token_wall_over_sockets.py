"""The token wall on real sockets: the address that the kernel reports decides who is this computer.

The Web UI listens on ``0.0.0.0``. A request to ``127.0.0.1`` arrives from ``127.0.0.1``. A request
to an address of this computer's network card arrives from that address: the kernel uses the address
that the browser connected to as the source. The Web UI counts both as this computer, so a person who
opens ``http://ai.local:8081`` or ``http://<LAN address>:8081`` on the computer needs no token.

One computer cannot play a phone on the LAN: every address that it can send from is its own. The
tests use the other way to be "from outside" that the wall knows: a request that comes by a card
address and carries ``X-Forwarded-For`` is a visitor of a reverse proxy that connects by that
address. The test skips when the computer has no address outside loopback.
"""

from __future__ import annotations

import http.client
import json
import socket
import threading
from collections.abc import Iterator
from dataclasses import dataclass
from typing import Any

import pytest
from werkzeug.serving import BaseWSGIServer, make_server

from ai_intervention_agent import web_ui_validators as validators
from ai_intervention_agent.web_ui import WebFeedbackUI
from ai_intervention_agent.web_ui_auth import (
    MAX_FAILURES,
    TOKEN_HEADER,
    session_cookie_name,
    session_cookie_value,
)
from ai_intervention_agent.web_ui_routes import task as task_module

TOKEN = "socket-token-0123456789-abcdefg"
OTHER_TOKEN = "other-token-0123456789-abcdefg"
# A visitor of a reverse proxy that connects to the Web UI by a card address of this computer.
PROXIED = {"X-Forwarded-For": "203.0.113.9"}


def address_of_this_computer() -> str | None:
    """An IPv4 address of this computer that is not loopback; ``None`` if there is none.

    A UDP socket that connects sends no packet. The kernel only picks the source address.
    """
    probe = socket.socket(socket.AF_INET, socket.SOCK_DGRAM)
    try:
        probe.connect(("192.0.2.1", 9))
        address: str = probe.getsockname()[0]
    except OSError:
        return None
    finally:
        probe.close()
    if address.startswith("127.") or address == "0.0.0.0":
        return None
    return address


@dataclass
class Reply:
    status: int
    headers: http.client.HTTPMessage
    body: bytes

    def json(self) -> Any:
        return json.loads(self.body)


@dataclass
class Running:
    lan: str
    port: int
    ui: WebFeedbackUI

    def ask(
        self,
        path: str,
        *,
        via: str,
        method: str = "GET",
        headers: dict[str, str] | None = None,
        body: Any = None,
    ) -> Reply:
        connection = http.client.HTTPConnection(via, self.port, timeout=10)
        sent = {"Host": f"ai.local:{self.port}", **(headers or {})}
        data = None
        if body is not None:
            data = json.dumps(body).encode()
            sent["Content-Type"] = "application/json"
        try:
            connection.request(method, path, body=data, headers=sent)
            response = connection.getresponse()
            return Reply(response.status, response.msg, response.read())
        finally:
            connection.close()


@pytest.fixture
def running(monkeypatch: pytest.MonkeyPatch) -> Iterator[Running]:
    lan = address_of_this_computer()
    if lan is None:
        pytest.skip("this computer has no address outside loopback")
    ui = WebFeedbackUI(prompt="sockets", task_id="sockets", host="0.0.0.0", port=0)
    ui.app.config["TESTING"] = True
    ui.limiter.enabled = False
    ui.network_security_config = validators.validate_network_security_config(
        {"allowed_networks": ["127.0.0.0/8", f"{lan}/32"]}
    )
    monkeypatch.setattr(ui, "_configured_api_token", lambda: TOKEN)
    server: BaseWSGIServer = make_server("0.0.0.0", 0, ui.app, threaded=True)
    ui.port = server.server_port
    thread = threading.Thread(target=server.serve_forever, daemon=True)
    thread.start()
    try:
        yield Running(lan=lan, port=server.server_port, ui=ui)
    finally:
        server.shutdown()
        thread.join(timeout=10)
        server.server_close()


def test_this_computer_is_let_in_without_a_token(running: Running) -> None:
    reply = running.ask("/api/tasks", via="127.0.0.1")

    assert reply.status == 200


def test_the_same_computer_through_its_network_address_needs_no_token(
    running: Running,
) -> None:
    reply = running.ask("/api/tasks", via=running.lan)

    assert reply.status == 200


def test_the_page_opens_through_the_network_address_without_a_sign_in(
    running: Running,
) -> None:
    reply = running.ask("/", via=running.lan)

    assert reply.status == 200
    assert b'id="sign-in-form"' not in reply.body


def test_a_visitor_of_a_proxy_that_connects_by_the_network_address_needs_the_token(
    running: Running,
) -> None:
    reply = running.ask("/api/tasks", via=running.lan, headers=PROXIED)

    assert reply.status == 401
    assert reply.json()["error"] == "token_required"


def test_the_token_in_a_header_lets_that_client_in(running: Running) -> None:
    reply = running.ask(
        "/api/tasks", via=running.lan, headers={**PROXIED, TOKEN_HEADER: TOKEN}
    )

    assert reply.status == 200


def test_the_routes_that_start_programs_stay_closed_to_the_network_address(
    running: Running,
) -> None:
    rotate = running.ask(
        "/api/system/rotate-api-token", via=running.lan, method="POST", body={}
    )
    info = running.ask("/api/system/api-token-info", via=running.lan)
    on_loopback = running.ask("/api/system/api-token-info", via="127.0.0.1")

    assert rotate.status == 403
    assert info.status == 403
    assert on_loopback.status == 200


def test_a_header_that_says_127_0_0_1_does_not_make_the_client_local(
    running: Running,
) -> None:
    reply = running.ask(
        "/api/tasks", via=running.lan, headers={"X-Forwarded-For": "127.0.0.1"}
    )

    assert reply.status == 401


def test_a_browser_signs_in_and_the_cookie_lets_it_in(running: Running) -> None:
    page = running.ask("/", via=running.lan, headers=PROXIED)
    assert page.status == 401
    assert b'id="sign-in-form"' in page.body

    signed_in = running.ask(
        "/api/session",
        via=running.lan,
        method="POST",
        headers=PROXIED,
        body={"token": TOKEN},
    )
    assert signed_in.status == 200
    set_cookie = signed_in.headers["Set-Cookie"]
    assert set_cookie.startswith(
        f"{session_cookie_name(running.port)}={session_cookie_value(TOKEN)};"
    )
    assert "HttpOnly" in set_cookie
    assert TOKEN not in set_cookie
    cookie = {**PROXIED, "Cookie": set_cookie.split(";", 1)[0]}

    assert running.ask("/api/tasks", via=running.lan, headers=cookie).status == 200
    after = running.ask("/", via=running.lan, headers=cookie)
    assert after.status == 200
    assert b'id="sign-in-form"' not in after.body


def test_the_event_stream_needs_the_token_and_then_streams(running: Running) -> None:
    refused = running.ask("/api/events", via=running.lan, headers=PROXIED)
    assert refused.status == 401
    assert refused.headers["Content-Type"].startswith("application/json")

    connection = http.client.HTTPConnection(running.lan, running.port, timeout=10)
    try:
        connection.request(
            "GET",
            "/api/events",
            headers={
                "Host": f"ai.local:{running.port}",
                TOKEN_HEADER: TOKEN,
                **PROXIED,
            },
        )
        response = connection.getresponse()
        assert response.status == 200
        assert response.headers["Content-Type"].startswith("text/event-stream")
        assert b"connected" in response.readline()
    finally:
        connection.close()


def test_too_many_wrong_tokens_stop_that_address_and_not_this_computer(
    running: Running,
) -> None:
    for _ in range(MAX_FAILURES):
        reply = running.ask(
            "/api/tasks",
            via=running.lan,
            headers={**PROXIED, TOKEN_HEADER: OTHER_TOKEN},
        )
        assert reply.status == 401

    blocked = running.ask(
        "/api/tasks", via=running.lan, headers={**PROXIED, TOKEN_HEADER: TOKEN}
    )
    assert blocked.status == 429
    assert int(blocked.headers["Retry-After"]) > 0
    assert running.ask("/api/tasks", via="127.0.0.1").status == 200
    assert running.ask("/api/tasks", via=running.lan).status == 200


def read_frame(response: http.client.HTTPResponse) -> list[bytes]:
    """The lines of the next frame of the event stream, up to and excluding its blank line."""
    lines: list[bytes] = []
    while True:
        line = response.readline()
        assert line, "the stream ended in the middle of a frame"
        if line == b"\n":
            return lines
        lines.append(line)


def test_a_stream_that_is_open_ends_when_the_token_changes(
    running: Running, monkeypatch: pytest.MonkeyPatch
) -> None:
    bus = task_module._SSEBus()
    monkeypatch.setattr(task_module, "_sse_bus", bus)
    token = {"now": TOKEN}
    monkeypatch.setattr(running.ui, "_configured_api_token", lambda: token["now"])
    payload = {"task_id": "t", "old_status": None, "new_status": "pending"}

    connection = http.client.HTTPConnection(running.lan, running.port, timeout=10)
    try:
        connection.request(
            "GET",
            "/api/events",
            headers={
                "Host": f"ai.local:{running.port}",
                TOKEN_HEADER: TOKEN,
                **PROXIED,
            },
        )
        response = connection.getresponse()
        assert response.status == 200
        assert read_frame(response) == [b": connected\n"]

        bus.emit("task_changed", payload)
        assert b"event: task_changed\n" in read_frame(response)

        token["now"] = OTHER_TOKEN
        bus.emit("task_changed", payload)

        # The stream ends. It does not send the event, and it does not wait for more.
        assert response.read() == b""
    finally:
        connection.close()

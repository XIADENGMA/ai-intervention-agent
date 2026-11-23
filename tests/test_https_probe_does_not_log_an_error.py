"""A browser that tries ``https://`` first must not fill the log with ERROR lines.

Found in the real logs of a Web UI that had run for a week. On every day, and each time a person
opened the page in Chrome, the log got three to eight lines like this at the same second::

    werkzeug - ERROR - ... code 400, message Bad request version ('...\\x13\\x02\\x13\\x03\\x13\\x01...')

That is Chrome's TLS handshake. Chrome opens it first (the setting "Always use secure connections"),
the Web UI speaks plain HTTP and cannot answer, and Chrome falls back to ``http://``. The page
opened every time. The ERROR lines were noise that looked like a fault.

``TlsAwareRequestHandler`` closes such a connection at once, writes no ERROR, and says at most
once in ten minutes, at INFO, what happened.
"""

from __future__ import annotations

import http.client
import logging
import socket
import threading
import time
from collections.abc import Callable, Iterator
from typing import Any

import pytest
from werkzeug.serving import BaseWSGIServer, make_server

from ai_intervention_agent import web_ui, web_ui_http
from ai_intervention_agent.web_ui_http import TLS_HANDSHAKE, TlsAwareRequestHandler

# The first bytes of a real Chrome ClientHello (record header, handshake header, TLS 1.2 version).
CLIENT_HELLO = (
    b"\x16\x03\x01\x05\xf6\x01\x00\x05\xf2\x03\x03"
    + bytes(range(32))
    + b"\x20"
    + bytes(32)
    + b"\x00\x20\x9a\x9a\x13\x01\x13\x02\x13\x03\xc0\x2b\xc0\x2f\xcc\xa9\xcc\xa8"
)


def hello_app(
    environ: dict[str, Any], start_response: Callable[..., Any]
) -> list[bytes]:
    start_response("200 OK", [("Content-Type", "text/plain")])
    return [b"hello"]


class Records(logging.Handler):
    def __init__(self) -> None:
        super().__init__(level=logging.DEBUG)
        self.records: list[logging.LogRecord] = []

    def emit(self, record: logging.LogRecord) -> None:
        self.records.append(record)


@pytest.fixture
def server() -> Iterator[BaseWSGIServer]:
    srv = make_server(
        "127.0.0.1",
        0,
        hello_app,
        threaded=True,
        request_handler=TlsAwareRequestHandler,
    )
    thread = threading.Thread(target=srv.serve_forever, daemon=True)
    thread.start()
    try:
        yield srv
    finally:
        srv.shutdown()
        thread.join(timeout=10)
        srv.server_close()


@pytest.fixture
def seen() -> Iterator[Records]:
    """Everything that werkzeug and the handler's own logger write while a test runs.

    ``EnhancedLogger`` does not propagate to its parent logger, so the handler is put on the
    handler module's own logger, next to werkzeug's.
    """
    handler = Records()
    loggers = [logging.getLogger("werkzeug"), web_ui_http.logger.logger]
    old = [(lg, lg.level) for lg in loggers]
    for lg in loggers:
        lg.setLevel(logging.DEBUG)
        lg.addHandler(handler)
    try:
        yield handler
    finally:
        for lg, level in old:
            lg.removeHandler(handler)
            lg.setLevel(level)


@pytest.fixture(autouse=True)
def fresh_say_timer(monkeypatch: pytest.MonkeyPatch) -> None:
    """Each test starts as the first probe of a new process."""
    monkeypatch.setattr(web_ui_http, "_said_at", None)


def probe(port: int, payload: bytes = CLIENT_HELLO) -> bytes:
    """Open a connection, send ``payload``, return what the server sends back before it closes."""
    with socket.create_connection(("127.0.0.1", port), timeout=5) as sock:
        sock.sendall(payload)
        received = b""
        while True:
            try:
                chunk = sock.recv(4096)
            except ConnectionResetError:
                break
            if not chunk:
                break
            received += chunk
        return received


def get(port: int, path: str = "/") -> tuple[int, bytes]:
    connection = http.client.HTTPConnection("127.0.0.1", port, timeout=5)
    try:
        connection.request("GET", path)
        response = connection.getresponse()
        return response.status, response.read()
    finally:
        connection.close()


def errors(seen: Records) -> list[str]:
    return [r.getMessage() for r in seen.records if r.levelno >= logging.WARNING]


def wait_for(condition: Callable[[], bool], seconds: float = 3.0) -> bool:
    end = time.monotonic() + seconds
    while time.monotonic() < end:
        if condition():
            return True
        time.sleep(0.02)
    return condition()


class TestATlsHandshakeIsClosedQuietly:
    def test_the_connection_is_closed_with_no_answer(
        self, server: BaseWSGIServer
    ) -> None:
        assert probe(server.server_port) == b""

    def test_nothing_is_logged_at_warning_or_error(
        self, server: BaseWSGIServer, seen: Records
    ) -> None:
        for _ in range(5):
            probe(server.server_port)

        assert wait_for(lambda: any("https://" in r.getMessage() for r in seen.records))
        assert errors(seen) == []

    def test_the_server_still_answers_after_a_probe(
        self, server: BaseWSGIServer
    ) -> None:
        probe(server.server_port)

        assert get(server.server_port) == (200, b"hello")

    def test_only_the_first_byte_decides(
        self, server: BaseWSGIServer, seen: Records
    ) -> None:
        assert probe(server.server_port, TLS_HANDSHAKE) == b""
        assert errors(seen) == []

    def test_a_probe_in_pieces_is_still_a_probe(
        self, server: BaseWSGIServer, seen: Records
    ) -> None:
        with socket.create_connection(
            ("127.0.0.1", server.server_port), timeout=5
        ) as sock:
            sock.sendall(CLIENT_HELLO[:1])
            time.sleep(0.1)
            try:
                # The server has closed the connection after the first byte, so this may fail.
                sock.sendall(CLIENT_HELLO[1:])
                assert sock.recv(4096) == b""
            except (BrokenPipeError, ConnectionResetError):
                pass

        time.sleep(0.2)
        assert errors(seen) == []


class TestItSaysSoOnceInAWhile:
    def test_the_first_probe_is_explained_at_info(
        self, server: BaseWSGIServer, seen: Records
    ) -> None:
        probe(server.server_port)

        assert wait_for(lambda: any("https://" in r.getMessage() for r in seen.records))
        said = [r for r in seen.records if "https://" in r.getMessage()]
        assert [r.levelno for r in said] == [logging.INFO]
        assert str(server.server_port) in said[0].getMessage()
        assert "http://" in said[0].getMessage()

    def test_a_second_probe_within_ten_minutes_is_not_explained_again(
        self, server: BaseWSGIServer, seen: Records
    ) -> None:
        probe(server.server_port)
        assert wait_for(lambda: any("https://" in r.getMessage() for r in seen.records))
        probe(server.server_port)
        probe(server.server_port)
        time.sleep(0.2)

        assert sum("https://" in r.getMessage() for r in seen.records) == 1

    def test_after_ten_minutes_it_is_explained_again(self) -> None:
        assert web_ui_http._time_to_say(1_000.0) is True
        assert web_ui_http._time_to_say(1_000.0 + 599.0) is False
        assert web_ui_http._time_to_say(1_000.0 + 601.0) is True
        assert web_ui_http._time_to_say(1_000.0 + 602.0) is False


class TestPlainHttpIsNotTouched:
    def test_a_normal_request_is_answered(self, server: BaseWSGIServer) -> None:
        assert get(server.server_port) == (200, b"hello")

    def test_bytes_that_are_not_http_and_not_tls_still_get_the_normal_400(
        self, server: BaseWSGIServer, seen: Records
    ) -> None:
        answer = probe(server.server_port, b"HELLO THERE\r\n\r\n")

        assert b"Error code explanation: 400" in answer
        assert wait_for(lambda: any("Bad HTTP/0.9" in m for m in errors(seen)))

    def test_a_connection_that_sends_nothing_does_not_block_the_others(
        self, server: BaseWSGIServer
    ) -> None:
        idle = socket.create_connection(("127.0.0.1", server.server_port), timeout=5)
        try:
            assert get(server.server_port) == (200, b"hello")
        finally:
            idle.close()

    def test_a_connection_that_closes_at_once_is_not_an_error(
        self, server: BaseWSGIServer, seen: Records
    ) -> None:
        socket.create_connection(("127.0.0.1", server.server_port), timeout=5).close()
        time.sleep(0.2)

        assert get(server.server_port) == (200, b"hello")
        assert errors(seen) == []


class TestTheWebUiUsesIt:
    def test_run_hands_the_handler_to_the_server(
        self, monkeypatch: pytest.MonkeyPatch
    ) -> None:
        ui = web_ui.WebFeedbackUI("hello", host="127.0.0.1", port=19873)
        given: dict[str, Any] = {}
        monkeypatch.setattr(web_ui.signal, "signal", lambda *a, **k: None)
        monkeypatch.setattr(ui.app, "run", lambda **kwargs: given.update(kwargs))
        monkeypatch.setattr(ui, "_start_mdns_if_needed", lambda: None)

        ui.run()

        assert given["request_handler"] is TlsAwareRequestHandler

    def test_the_real_app_answers_health_behind_the_handler(self) -> None:
        ui = web_ui.WebFeedbackUI("hello", host="127.0.0.1", port=0)
        ui.app.config["TESTING"] = True
        srv = make_server(
            "127.0.0.1",
            0,
            ui.app,
            threaded=True,
            request_handler=TlsAwareRequestHandler,
        )
        thread = threading.Thread(target=srv.serve_forever, daemon=True)
        thread.start()
        try:
            probe(srv.server_port)
            connection = http.client.HTTPConnection(
                "127.0.0.1", srv.server_port, timeout=5
            )
            connection.request("GET", "/api/health", headers={"Host": "localhost"})
            response = connection.getresponse()
            body = response.read()
            connection.close()
        finally:
            srv.shutdown()
            thread.join(timeout=10)
            srv.server_close()

        assert response.status == 200
        assert b'"status"' in body

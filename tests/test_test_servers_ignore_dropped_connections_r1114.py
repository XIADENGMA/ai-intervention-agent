"""A test HTTP server stays quiet when its client drops the connection.

``tests/conftest.py`` replaces ``socketserver.BaseServer.handle_error`` for the whole session. The
standard library version prints a traceback to ``sys.stderr`` from the handler thread. Such a
thread often runs after the test has ended. In one run of the CI gate that print failed with
``Bad file descriptor``, and pytest reported the dead thread as an error of the test that was
ending. The replacement ignores a ``ConnectionError`` and hands every other exception to the
standard library version.
"""

from __future__ import annotations

import http.client
import socketserver
import threading
from http.server import BaseHTTPRequestHandler, ThreadingHTTPServer
from typing import Any

import pytest

PRINTED = "Exception occurred during processing of request"


def _get_once_from_a_handler_that_raises(error: BaseException) -> None:
    """One request to a server whose handler raises ``error``; returns once the handler thread is done."""

    class Handler(BaseHTTPRequestHandler):
        def do_GET(self) -> None:
            raise error

        def log_message(self, format: str, *args: Any) -> None:
            return

    class Server(ThreadingHTTPServer):
        # ``server_close`` waits for the handler threads of a server that has none of the daemon kind.
        daemon_threads = False

    server = Server(("127.0.0.1", 0), Handler)
    serving = threading.Thread(
        target=server.serve_forever, kwargs={"poll_interval": 0.01}, daemon=True
    )
    serving.start()
    try:
        connection = http.client.HTTPConnection(
            "127.0.0.1", server.server_port, timeout=5
        )
        try:
            connection.request("GET", "/")
            connection.getresponse()
        except (OSError, http.client.HTTPException):
            pass  # the server closes the connection without an answer
        finally:
            connection.close()
    finally:
        server.shutdown()
        server.server_close()
        serving.join(5)


@pytest.mark.parametrize(
    "error",
    [
        ConnectionResetError("reset"),
        BrokenPipeError("pipe"),
        ConnectionAbortedError("aborted"),
    ],
    ids=lambda error: type(error).__name__,
)
def test_a_dropped_connection_prints_nothing(
    error: BaseException, capsys: pytest.CaptureFixture[str]
) -> None:
    _get_once_from_a_handler_that_raises(error)

    assert capsys.readouterr().err == ""


@pytest.mark.parametrize(
    "error",
    [ValueError("a bug in the handler"), PermissionError("not a dropped connection")],
    ids=lambda error: type(error).__name__,
)
def test_any_other_error_is_still_printed(
    error: BaseException, capsys: pytest.CaptureFixture[str]
) -> None:
    _get_once_from_a_handler_that_raises(error)

    printed = capsys.readouterr().err
    assert PRINTED in printed
    assert type(error).__name__ in printed


def test_the_replacement_keeps_the_original_reachable() -> None:
    replacement = socketserver.BaseServer.handle_error

    original = replacement.__wrapped__  # ty: ignore[unresolved-attribute]

    assert original.__qualname__ == "BaseServer.handle_error"
    assert original.__module__ == "socketserver"

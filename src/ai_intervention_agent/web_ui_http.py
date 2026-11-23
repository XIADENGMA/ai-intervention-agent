"""The request handler of the Web UI's own HTTP server.

A browser that is set to try ``https://`` first (Chrome's "Always use secure connections", Safari's
upgrade of a link) opens a TLS connection to the Web UI port before it falls back to plain HTTP.
The Web UI speaks plain HTTP only. Werkzeug reads the TLS handshake as a bad HTTP request, and
for each connection it writes up to three ERROR lines of unreadable bytes, such as
``Bad request version ('...\\x13\\x02\\x13\\x03\\x13\\x01...')``. In a real log this happened on every
day and each time a person opened the page. Nothing is wrong: the browser falls back and the page
opens. The handler here answers that probe the only way a plain HTTP server can, it closes the
connection, and it writes one INFO line now and then instead of the ERROR lines.
"""

from __future__ import annotations

__all__ = ["TLS_HANDSHAKE", "TlsAwareRequestHandler"]

import socket
import threading
import time
from typing import Final

from werkzeug.serving import WSGIRequestHandler

from ai_intervention_agent.enhanced_logging import EnhancedLogger

logger = EnhancedLogger(__name__)

TLS_HANDSHAKE: Final = b"\x16"
"""The first byte of a TLS record that starts a handshake. No HTTP request starts with it: a request
line starts with a letter. (An old SSLv2 hello starts with ``0x80``; no browser sends it any more.)"""

_SAY_AGAIN_AFTER_SECONDS: Final = 600.0
"""A browser that upgrades to ``https://`` does it for each page load. One line per ten minutes is
enough to explain it."""

_said_at: float | None = None
_said_lock = threading.Lock()


def _time_to_say(now: float) -> bool:
    """Is it the first TLS probe, or the first one since ``_SAY_AGAIN_AFTER_SECONDS``?"""
    global _said_at
    with _said_lock:
        if _said_at is not None and now - _said_at < _SAY_AGAIN_AFTER_SECONDS:
            return False
        _said_at = now
        return True


class TlsAwareRequestHandler(WSGIRequestHandler):
    """Werkzeug's handler, with one change: a TLS handshake is closed quietly, not parsed as HTTP."""

    def handle(self) -> None:
        if self._client_starts_a_tls_handshake():
            self._turn_the_tls_client_away()
            return
        super().handle()

    def _client_starts_a_tls_handshake(self) -> bool:
        """Does the first byte of the connection say TLS? The byte stays in the buffer.

        A server that wraps its own socket in TLS (``ssl_context``) never sees the first byte as
        text, and its socket does not allow a peek: it is left alone.
        """
        if getattr(self.server, "ssl_context", None) is not None:
            return False
        try:
            return self.connection.recv(1, socket.MSG_PEEK) == TLS_HANDSHAKE
        except (OSError, ValueError):
            # A connection that was already dropped: the normal path finds that out and says what
            # it says for every dropped connection.
            return False

    def _turn_the_tls_client_away(self) -> None:
        if _time_to_say(time.monotonic()):
            port = getattr(self.server, "server_port", "")
            logger.info(
                f"有客户端用 https:// 连了 Web UI 的端口 {port}，它只提供 http://。"
                "浏览器设成“总是使用安全连接”时会先这样试一次，再退回 http://，页面照常打开；"
                "如果页面打不开，请把地址改成 http:// 开头。这条提示最多每 10 分钟出现一次"
            )
        self.close_connection = True

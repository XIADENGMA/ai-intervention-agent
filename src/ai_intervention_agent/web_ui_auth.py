"""Rules for the token wall: who must show a token, and how.

A Web UI that listens only on this computer needs no token. A Web UI that listens beyond
it (``0.0.0.0``, a LAN address) answers every client that is not on this computer with ``401``
until the client shows ``network_security.api_token``. A client is on this computer when it
comes from a loopback address. A Web UI that listens on every address (``0.0.0.0``, ``::``) also
counts the addresses of this computer's network cards, so a browser that opens
``http://ai.local:8081`` on this computer needs no token. The client shows the token in one of two
ways:

* the header ``Authorization: Bearer <token>`` or ``X-API-Token: <token>`` (scripts, the MCP
  server, a reverse proxy that adds the header),
* the cookie that ``POST /api/session`` sets after the visitor typed the token on the sign-in
  page (browsers).

This module holds the rules without Flask: address checks, the list of public paths, the token
and cookie comparison, and the count of wrong tokens. It also holds the ``httpx`` hooks with
which the MCP server shows the token to a Web UI that is not on this computer. The wall (the hook
and the route) is in ``web_ui_routes.auth``.
"""

from __future__ import annotations

import hmac
import threading
import time
from collections import deque
from collections.abc import Callable, Iterable
from functools import lru_cache
from ipaddress import ip_address
from typing import TYPE_CHECKING, Any, Final, Protocol

if TYPE_CHECKING:
    import httpx

TOKEN_HEADER: Final = "X-API-Token"
"""The header that carries the token. ``Authorization: Bearer`` works too."""

SIGN_IN_PATH: Final = "/api/session"
"""The route that turns a token into a session cookie."""

SESSION_COOKIE_PREFIX: Final = "aiia_session"
SESSION_SECONDS: Final = 30 * 24 * 60 * 60
"""How long a browser keeps the session cookie."""

MIN_TOKEN_LENGTH: Final = 16
"""A shorter token counts as not set. The configuration check applies the same limit."""

MAX_FAILURES: Final = 10
FAILURE_WINDOW_SECONDS: Final = 60.0
"""A client that shows a wrong token ``MAX_FAILURES`` times within this time must wait."""

MAX_TRACKED_CLIENTS: Final = 1024

PUBLIC_PATH_PREFIXES: Final[tuple[str, ...]] = (
    "/static/css/",
    "/static/js/",
    "/static/locales/",
    "/static/lottie/",
    "/fonts/",
    "/icons/",
    "/sounds/",
)
PUBLIC_PATHS: Final[frozenset[str]] = frozenset(
    {
        # Files that every installation serves in the same way.
        "/favicon.ico",
        "/manifest.webmanifest",
        "/offline.html",
        "/notification-service-worker.js",
        # The MCP server and monitors ask these two before they have any token.
        "/api/health",
        "/api/system/health",
        # The route that checks a token cannot ask for one.
        SIGN_IN_PATH,
    }
)

_SESSION_MESSAGE: Final = b"ai-intervention-agent web session v1"


def session_cookie_name(port: int) -> str:
    """The name of the session cookie of the Web UI that listens on ``port``.

    A browser keeps cookies by host name and not by port. Two Web UIs on one host that have
    different tokens would overwrite each other's cookie if both used one name.
    """
    return f"{SESSION_COOKIE_PREFIX}_{port}"


def is_loopback_address(value: str) -> bool:
    """Is ``value`` an address of this computer: ``127.0.0.0/8``, ``::1`` or ``localhost``?

    An IPv4 address inside an IPv6 one (``::ffff:127.0.0.1``) counts as the IPv4 address.
    Anything that is not an address gives ``False``, so a client address that is missing is a
    client from outside.
    """
    text = value.strip().lower()
    if text == "localhost":
        return True
    try:
        address = ip_address(text)
    except ValueError:
        return False
    mapped = getattr(address, "ipv4_mapped", None)
    if mapped is not None:
        address = mapped
    return address.is_loopback


@lru_cache(maxsize=32)
def bind_host_is_loopback(host: str) -> bool:
    """Does a Web UI that listens on ``host`` accept clients from this computer only?

    ``0.0.0.0``, ``::`` and every host name except ``localhost`` listen beyond this computer.
    """
    return is_loopback_address(host.strip().strip("[]"))


def bind_host_is_wildcard(host: str) -> bool:
    """Does a Web UI that listens on ``host`` listen on every address (``0.0.0.0``, ``::``)?

    A program on this computer reaches such a Web UI through ``127.0.0.1``. A Web UI that
    listens on one LAN address does not answer there, so the program must use that address.
    """
    text = host.strip().strip("[]")
    if not text:
        return True
    try:
        return ip_address(text).is_unspecified
    except ValueError:
        return False


def is_public_path(path: str) -> bool:
    """Does the token wall let this path through without a token?"""
    return path in PUBLIC_PATHS or path.startswith(PUBLIC_PATH_PREFIXES)


FORWARDING_HEADERS: Final[frozenset[str]] = frozenset({"forwarded", "x-real-ip"})
FORWARDING_HEADER_PREFIX: Final = "x-forwarded-"
"""The headers that a reverse proxy adds to a request that it passes on (lower case)."""


def carries_forwarding_headers(names: Iterable[str]) -> bool:
    """Does one of the header ``names`` show that a reverse proxy passed this request on?

    A browser on this computer sends none of these headers. A proxy adds ``X-Forwarded-For``,
    ``Forwarded`` or ``X-Real-IP`` to say who the visitor is. The wall uses this for a request
    that comes from an address of this computer's own network card: with such a header, the
    visitor of a proxy is not a person on this computer.
    """
    for name in names:
        lowered = name.strip().lower()
        if lowered in FORWARDING_HEADERS or lowered.startswith(
            FORWARDING_HEADER_PREFIX
        ):
            return True
    return False


class HeaderSource(Protocol):
    """What the request headers of Flask (and a plain ``dict``) offer."""

    def get(self, key: str, /) -> str | None: ...


def extract_presented_token(headers: HeaderSource) -> str:
    """The token in the request headers, or ``""``.

    ``Authorization: Bearer <token>`` comes first, then ``X-API-Token``.
    """
    auth = (headers.get("Authorization") or "").strip()
    if auth.lower().startswith("bearer "):
        return auth[7:].strip()
    return (headers.get(TOKEN_HEADER) or "").strip()


def configured_api_token(get_config: Callable[[], Any]) -> str:
    """``network_security.api_token`` from the configuration; ``""`` when it is not set.

    ``get_config`` gives the configuration manager. A configuration that cannot be read counts
    as "not set": the caller then refuses the client, and no failure turns into a ``500``.
    """
    try:
        section = get_config().get_network_security_config()
    except Exception:
        return ""
    if not isinstance(section, dict):
        return ""
    token = section.get("api_token", "")
    return token if isinstance(token, str) else ""


def token_header_for(host: str, get_config: Callable[[], Any]) -> dict[str, str]:
    """The header that a program on this computer sends to the Web UI at ``host``.

    A Web UI on a loopback address never asks for the token, so nothing goes there: a program
    that listens on that port by chance does not learn the token. A Web UI on any other
    address may ask for it, so the header carries ``network_security.api_token`` when one is set.
    """
    text = host.strip().strip("[]")
    if is_loopback_address(text) or bind_host_is_wildcard(text):
        return {}
    token = configured_api_token(get_config)
    return {TOKEN_HEADER: token} if token else {}


def token_header_for_host(host: str) -> dict[str, str]:
    """``token_header_for`` with the configuration of this process.

    For a call that has no client with hooks, such as a plain ``httpx.get(..., headers=...)``.
    """
    from ai_intervention_agent.config_manager import get_config

    return token_header_for(host, get_config)


def add_token_to_request(request: httpx.Request) -> None:
    """``httpx`` request hook: add the token header when the Web UI is not on this computer.

    A hook reads the token for each request, so a token that was rotated reaches the next
    request without a new client.
    """
    for name, value in token_header_for_host(request.url.host).items():
        request.headers[name] = value


async def add_token_to_request_async(request: httpx.Request) -> None:
    """The hook for ``httpx.AsyncClient``, which needs a coroutine function."""
    add_token_to_request(request)


def _same_bytes(configured: str, presented: bytes) -> bool:
    """Compare in constant time. A token that is not set (or is too short) matches nothing."""
    if not configured or len(configured) < MIN_TOKEN_LENGTH or not presented:
        return False
    return hmac.compare_digest(configured.encode("utf-8", "surrogatepass"), presented)


def token_matches(configured: str, presented: str) -> bool:
    """Is ``presented``, a header value, the configured token? The time does not depend on input.

    The comparison uses bytes: ``hmac.compare_digest`` raises ``TypeError`` for a ``str`` with a
    non-ASCII character, and a client could use that to turn a refusal into a ``500``. WSGI
    hands a header value over as latin-1, so ``encode("latin-1")`` gives back the bytes that
    the client sent. A value outside latin-1 cannot come from a real server and matches nothing.
    """
    try:
        return _same_bytes(configured, presented.encode("latin-1"))
    except UnicodeEncodeError:
        return False


def typed_token_matches(configured: str, typed: str) -> bool:
    """Is ``typed``, text from a JSON body, the configured token?

    A header reaches the program as latin-1 text of the bytes that the client sent. A JSON string
    is real text, so its bytes are its UTF-8 encoding, as for the configured token.
    """
    return _same_bytes(configured, typed.strip().encode("utf-8", "surrogatepass"))


@lru_cache(maxsize=4)
def session_cookie_value(token: str) -> str:
    """The cookie value for ``token``: a keyed hash of a fixed text, not the token itself.

    The same token always gives the same value, so a sign-in survives a restart of the Web
    UI. A new token gives a new value, so rotating the token signs every browser out.
    """
    key = token.encode("utf-8", errors="surrogatepass")
    return hmac.new(key, _SESSION_MESSAGE, "sha256").hexdigest()


def session_cookie_matches(token: str, cookie: str) -> bool:
    """Is ``cookie`` the session cookie that ``token`` gives?"""
    if not token or len(token) < MIN_TOKEN_LENGTH or not cookie:
        return False
    return hmac.compare_digest(
        session_cookie_value(token).encode("ascii"), cookie.encode("utf-8", "replace")
    )


def credentials_match(configured: str, header_token: str, cookie: str) -> bool:
    """Does the token header or the session cookie of a request match the configured token?

    ``header_token`` is what ``extract_presented_token`` found (``""`` for none) and ``cookie``
    is the value of the session cookie (``""`` for none). One of the two must match.
    """
    if header_token and token_matches(configured, header_token):
        return True
    return session_cookie_matches(configured, cookie)


class SignInFailures:
    """Counts the wrong tokens of each client address and says who must wait.

    A client address that shows ``max_failures`` wrong tokens within ``window_seconds`` gets a
    wait until its oldest wrong token is ``window_seconds`` old. A right token clears the
    count. The table keeps at most ``MAX_TRACKED_CLIENTS`` addresses.
    """

    def __init__(
        self,
        *,
        max_failures: int = MAX_FAILURES,
        window_seconds: float = FAILURE_WINDOW_SECONDS,
        clock: Callable[[], float] = time.monotonic,
    ) -> None:
        self._max_failures = max_failures
        self._window = window_seconds
        self._clock = clock
        self._lock = threading.Lock()
        self._failures: dict[str, deque[float]] = {}

    def wait_seconds(self, client: str) -> float:
        """Seconds that ``client`` must wait before it may try again; ``0.0`` if it may try now."""
        with self._lock:
            recent = self._recent(client)
            if recent is None or len(recent) < self._max_failures:
                return 0.0
            return max(recent[0] + self._window - self._clock(), 0.0)

    def record_failure(self, client: str) -> None:
        """Count one wrong token for ``client``."""
        with self._lock:
            recent = self._recent(client)
            if recent is None:
                self._make_room()
                recent = self._failures[client] = deque()
            recent.append(self._clock())

    def clear(self, client: str) -> None:
        """Forget the wrong tokens of ``client`` (it showed a right one)."""
        with self._lock:
            self._failures.pop(client, None)

    def _recent(self, client: str) -> deque[float] | None:
        """The wrong tokens of ``client`` that are still inside the window. Hold the lock."""
        recent = self._failures.get(client)
        if recent is None:
            return None
        oldest_kept = self._clock() - self._window
        while recent and recent[0] <= oldest_kept:
            recent.popleft()
        if not recent:
            del self._failures[client]
            return None
        return recent

    def _make_room(self) -> None:
        """Keep the table small: drop clients whose wrong tokens all expired, then the oldest."""
        if len(self._failures) < MAX_TRACKED_CLIENTS:
            return
        for client in list(self._failures):
            self._recent(client)
        while len(self._failures) >= MAX_TRACKED_CLIENTS:
            del self._failures[next(iter(self._failures))]

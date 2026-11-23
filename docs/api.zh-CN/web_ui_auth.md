# web_ui_auth

> 英文 signature-only 版本（仅函数 / 类签名速查）：[`docs/api/web_ui_auth.md`](../api/web_ui_auth.md)

Rules for the token wall: who must show a token, and how.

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

## 函数

### `session_cookie_name(port: int) -> str`

The name of the session cookie of the Web UI that listens on ``port``.

A browser keeps cookies by host name and not by port. Two Web UIs on one host that have
different tokens would overwrite each other's cookie if both used one name.

### `is_loopback_address(value: str) -> bool`

Is ``value`` an address of this computer: ``127.0.0.0/8``, ``::1`` or ``localhost``?

An IPv4 address inside an IPv6 one (``::ffff:127.0.0.1``) counts as the IPv4 address.
Anything that is not an address gives ``False``, so a client address that is missing is a
client from outside.

### `bind_host_is_loopback(host: str) -> bool`

Does a Web UI that listens on ``host`` accept clients from this computer only?

``0.0.0.0``, ``::`` and every host name except ``localhost`` listen beyond this computer.

### `bind_host_is_wildcard(host: str) -> bool`

Does a Web UI that listens on ``host`` listen on every address (``0.0.0.0``, ``::``)?

A program on this computer reaches such a Web UI through ``127.0.0.1``. A Web UI that
listens on one LAN address does not answer there, so the program must use that address.

### `is_public_path(path: str) -> bool`

Does the token wall let this path through without a token?

### `carries_forwarding_headers(names: Iterable[str]) -> bool`

Does one of the header ``names`` show that a reverse proxy passed this request on?

A browser on this computer sends none of these headers. A proxy adds ``X-Forwarded-For``,
``Forwarded`` or ``X-Real-IP`` to say who the visitor is. The wall uses this for a request
that comes from an address of this computer's own network card: with such a header, the
visitor of a proxy is not a person on this computer.

### `extract_presented_token(headers: HeaderSource) -> str`

The token in the request headers, or ``""``.

``Authorization: Bearer <token>`` comes first, then ``X-API-Token``.

### `configured_api_token(get_config: Callable[[], Any]) -> str`

``network_security.api_token`` from the configuration; ``""`` when it is not set.

``get_config`` gives the configuration manager. A configuration that cannot be read counts
as "not set": the caller then refuses the client, and no failure turns into a ``500``.

### `token_header_for(host: str, get_config: Callable[[], Any]) -> dict[str, str]`

The header that a program on this computer sends to the Web UI at ``host``.

A Web UI on a loopback address never asks for the token, so nothing goes there: a program
that listens on that port by chance does not learn the token. A Web UI on any other
address may ask for it, so the header carries ``network_security.api_token`` when one is set.

### `token_header_for_host(host: str) -> dict[str, str]`

``token_header_for`` with the configuration of this process.

For a call that has no client with hooks, such as a plain ``httpx.get(..., headers=...)``.

### `add_token_to_request(request: httpx.Request) -> None`

``httpx`` request hook: add the token header when the Web UI is not on this computer.

A hook reads the token for each request, so a token that was rotated reaches the next
request without a new client.

### `async add_token_to_request_async(request: httpx.Request) -> None`

The hook for ``httpx.AsyncClient``, which needs a coroutine function.

### `_same_bytes(configured: str, presented: bytes) -> bool`

Compare in constant time. A token that is not set (or is too short) matches nothing.

### `token_matches(configured: str, presented: str) -> bool`

Is ``presented``, a header value, the configured token? The time does not depend on input.

The comparison uses bytes: ``hmac.compare_digest`` raises ``TypeError`` for a ``str`` with a
non-ASCII character, and a client could use that to turn a refusal into a ``500``. WSGI
hands a header value over as latin-1, so ``encode("latin-1")`` gives back the bytes that
the client sent. A value outside latin-1 cannot come from a real server and matches nothing.

### `typed_token_matches(configured: str, typed: str) -> bool`

Is ``typed``, text from a JSON body, the configured token?

A header reaches the program as latin-1 text of the bytes that the client sent. A JSON string
is real text, so its bytes are its UTF-8 encoding, as for the configured token.

### `session_cookie_value(token: str) -> str`

The cookie value for ``token``: a keyed hash of a fixed text, not the token itself.

The same token always gives the same value, so a sign-in survives a restart of the Web
UI. A new token gives a new value, so rotating the token signs every browser out.

### `session_cookie_matches(token: str, cookie: str) -> bool`

Is ``cookie`` the session cookie that ``token`` gives?

### `credentials_match(configured: str, header_token: str, cookie: str) -> bool`

Does the token header or the session cookie of a request match the configured token?

``header_token`` is what ``extract_presented_token`` found (``""`` for none) and ``cookie``
is the value of the session cookie (``""`` for none). One of the two must match.

## 类

### `class HeaderSource`

What the request headers of Flask (and a plain ``dict``) offer.

#### 方法

##### `get() -> str | None`

### `class SignInFailures`

Counts the wrong tokens of each client address and says who must wait.

A client address that shows ``max_failures`` wrong tokens within ``window_seconds`` gets a
wait until its oldest wrong token is ``window_seconds`` old. A right token clears the
count. The table keeps at most ``MAX_TRACKED_CLIENTS`` addresses.

#### 方法

##### `__init__(self) -> None`

##### `wait_seconds(self, client: str) -> float`

Seconds that ``client`` must wait before it may try again; ``0.0`` if it may try now.

##### `record_failure(self, client: str) -> None`

Count one wrong token for ``client``.

##### `clear(self, client: str) -> None`

Forget the wrong tokens of ``client`` (it showed a right one).

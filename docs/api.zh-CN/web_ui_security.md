# web_ui_security

> 英文 signature-only 版本（仅函数 / 类签名速查）：[`docs/api/web_ui_security.md`](../api/web_ui_security.md)

安全策略 Mixin，从 WebFeedbackUI 提取。

提供 IP 访问控制、CSP 安全头注入、网络安全配置加载等方法，
由 WebFeedbackUI 通过 MRO 继承。

## 函数

### `_normalize_trusted_host_candidate(value: object) -> str | None`

Return a Flask ``TRUSTED_HOSTS`` exact host value, or ``None``.

The input may be a hostname, IP literal, host:port, bracketed IPv6 literal,
or an absolute URL such as ``https://ai.example.com:8443``. Wildcard bind
addresses are excluded because they are listen addresses, not request
authority values.

### `_address_as_host(text: str) -> str | None`

A network card address, spelled as an entry of ``TRUSTED_HOSTS``; ``None`` if no client can use it.

The zone of a link-local IPv6 address (``fe80::1%en0``) is cut off: a ``Host`` header has none.
Loopback is left out because it is always trusted, and so are the unspecified and multicast
addresses, which name no computer.

### `this_computer_hosts() -> list[str]`

The IP addresses that this computer's network cards have now, spelled as ``Host`` values.

The operating system answers on each call, and nobody may keep the answer: the list is another
one after a Wi-Fi switch or a cable plugged in or out. A card list that cannot be read gives an
empty list, so nothing extra is trusted.

### `is_network_card_address(value: str) -> bool`

Is ``value`` an IP address that one of this computer's network cards has now?

A program on this computer that connects to one of these addresses (a browser that opens
``http://<LAN address>:8081``) arrives from that same address: the kernel uses the address
that the program connected to as the source. A computer on the network cannot send from an
address that this computer has. So a client with such an address is on this computer.

A zone (``fe80::1%en0``) is cut off, and an IPv4 address inside an IPv6 one
(``::ffff:192.168.1.5``) counts as the IPv4 address. A loopback address answers ``False``
here (``is_loopback_address`` answers for it), and so does anything that is not an address.
``this_computer_hosts`` reads the cards for each call, so an address that the computer gave up
does not count any more. A card list that cannot be read gives ``False``.

### `build_trusted_hosts() -> TrustedHosts`

Build the allowlist of ``Host`` values for Flask ``TRUSTED_HOSTS``.

The fixed names are the loopback names, the bind address, the mDNS name, the host of
``external_base_url`` and the configured entries. A Web UI that listens on every address
(``0.0.0.0``, ``::``) also trusts the IP addresses of this computer; ``TrustedHosts`` says why.

### `_may_change_state(method: str, path: str) -> bool`

Does a request with this method and path run a handler that changes state?

``OPTIONS`` is answered by Flask / CORS itself and never reaches a view; every
other method except GET / HEAD is a write; GET / HEAD count only for the paths
in ``_STATE_CONSUMING_GET_PATHS``.

### `_origin_parts(value: str) -> tuple[str, str] | None`

``(scheme, host[:port])`` of an origin or base URL; ``None`` if it is not an http(s) origin.

The host is lower-cased and the scheme's default port dropped, so
``http://Example.com:80`` and ``http://example.com`` compare equal. ``null``
(a sandboxed frame, a cross-origin redirect chain) and non-http schemes such
as ``vscode-webview://`` give ``None``.

### `_origin_is_allowed(origin: str, host: str, allowed_origins: Collection[str | re.Pattern[str]]) -> bool`

Is ``origin`` the Web UI's own origin (same ``Host``) or in ``allowed_origins``?

### `is_cross_origin_write() -> bool`

Should this request be refused because a page of another origin caused it?

A page on any web site can make the visitor's browser send a ``POST`` to
``http://127.0.0.1:<port>``: a form with ``enctype="multipart/form-data"`` or
``application/x-www-form-urlencoded`` needs no CORS preflight, and CORS only
decides whether the page may *read* the answer, not whether the server acts on
the request. ``/api/submit`` takes exactly those two body types, so such a
page could answer the agent's question in the user's name.

Requests that cannot change state (``GET`` / ``HEAD`` / ``OPTIONS``, except the
read-and-clear ``GET /api/feedback``) are never refused. For the others, in
this order:

* ``Sec-Fetch-Site: same-origin`` / ``none`` is the browser's own statement
  (a page cannot set it) that the request came from this very origin: allowed,
  whatever a proxy did to ``Host``.
* Neither ``Origin`` nor ``Sec-Fetch-Site``: not a browser (the MCP server's
  httpx, ``curl``, Node ``fetch`` in the VS Code extension host): allowed.
* ``Sec-Fetch-Site`` without ``Origin``: a browser calling a request
  cross-site, with nothing to identify it by: refused.
* Otherwise the ``Origin`` must be this server's own (same authority as
  ``Host``) or one of ``allowed_origins`` (the CORS allow-list: the page's own
  ``localhost`` / ``127.0.0.1`` origins and the VS Code webview). ``null`` is
  refused.

### `_bracketed_address(value: str) -> IPv4Address | IPv6Address | None`

The address inside a leading ``[...]``; anything after ``]`` is ignored.

### `_host_is_trusted_with_ipv6(original: Callable[..., bool]) -> Callable[..., bool]`

Wrap Werkzeug's ``host_is_trusted`` so a bracketed IPv6 entry can match.

Werkzeug 3.1.9 keeps a ``Host`` header such as ``[::1]:8080`` in one piece
but still cuts every allowlist entry at its first colon, so a ``[::1]`` entry
turns into ``[`` and nothing matches it (pallets/werkzeug#3312: fixed on
main, not released yet). The wrapper only adds a way to be trusted: it
returns what Werkzeug returns, and when that is a refusal it accepts a
``Host`` value that Werkzeug itself validates, that is a bracketed IPv6
literal, and that names the same address as a bracketed entry of the list.

### `ensure_ipv6_trusted_hosts_support() -> bool`

Make ``TRUSTED_HOSTS`` usable for bracketed IPv6 literals; ``True`` if patched.

Probes Werkzeug with the loopback entry this module always trusts and wraps
``werkzeug.sansio.utils.host_is_trusted`` only when the probe is refused, so
a release that matches (or that fixed pallets/werkzeug#3312) is left alone,
and so is our own wrapper: calling this again is a no-op. A helper that is
missing or fails the probe is left alone too.

### `get_config() -> Any`

Lazy proxy kept patchable for tests and security helpers.

## 类

### `class TrustedHosts`

The ``Host`` values that the Web UI answers to: what Flask reads as ``TRUSTED_HOSTS``.

``names`` are fixed when the app is built. When ``this_computer`` is true, the IP addresses
of this computer's network cards count as well. They are read each time something walks the
collection, so an address that the computer gets after a Wi-Fi switch is trusted at once and
an address that it gave up is not trusted any more. Werkzeug walks the collection for each
request and stops at the first match: a request for a fixed name (``localhost``,
``ai.local``) never reads the addresses.

Why trust them: a Web UI that listens on ``0.0.0.0`` has one way left when ``ai.local`` does
not resolve, a browser that opens ``http://<IP address of this computer>:<port>``. The check
of ``Host`` is the defence against DNS rebinding: a page of another site gets a domain name
to point at this computer, and then reads the answers as if it were the Web UI. That attack
sends its own domain name in ``Host``, and no domain name comes from the network cards. A
page of another site can send a request to the address itself, with this very ``Host``, but
the browser does not let it read the answer, and ``reject_cross_origin_writes`` refuses a
request that writes.

The collection is never empty (an empty ``TRUSTED_HOSTS`` trusts every ``Host``), and it is
true without reading the network cards.

#### 方法

##### `__init__(self, names: Iterable[str]) -> None`

##### `names(self) -> tuple[str, ...]`

The fixed names, in the order they were given.

##### `this_computer(self) -> bool`

Do the addresses of this computer's network cards count too?

### `class SecurityMixin`

IP 访问控制 + HTTP 安全头 + CSP nonce 管理。

#### 方法

##### `setup_security_headers(self) -> None`

注册 before_request / after_request 钩子：IP 访问控制 + 安全头注入。

同时注册 ``context_processor``，让所有 ``render_template()`` 自动带上
``csp_nonce``。``offline.html`` 若漏传 nonce，CSP 会挡住其脚本，
Retry 按钮无法工作。

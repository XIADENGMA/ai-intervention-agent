# web_ui_http

> 英文 signature-only 版本（仅函数 / 类签名速查）：[`docs/api/web_ui_http.md`](../api/web_ui_http.md)

The request handler of the Web UI's own HTTP server.

A browser that is set to try ``https://`` first (Chrome's "Always use secure connections", Safari's
upgrade of a link) opens a TLS connection to the Web UI port before it falls back to plain HTTP.
The Web UI speaks plain HTTP only. Werkzeug reads the TLS handshake as a bad HTTP request, and
for each connection it writes up to three ERROR lines of unreadable bytes, such as
``Bad request version ('...\x13\x02\x13\x03\x13\x01...')``. In a real log this happened on every
day and each time a person opened the page. Nothing is wrong: the browser falls back and the page
opens. The handler here answers that probe the only way a plain HTTP server can, it closes the
connection, and it writes one INFO line now and then instead of the ERROR lines.

## 函数

### `_time_to_say(now: float) -> bool`

Is it the first TLS probe, or the first one since ``_SAY_AGAIN_AFTER_SECONDS``?

## 类

### `class TlsAwareRequestHandler`

Werkzeug's handler, with one change: a TLS handshake is closed quietly, not parsed as HTTP.

#### 方法

##### `handle(self) -> None`

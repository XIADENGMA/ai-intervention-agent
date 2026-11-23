# Deployment Profiles

How to run the Web UI: default desktop process, or WSGI behind a reverse proxy.

## Local Desktop Profile

This is the default. `WebFeedbackUI.run()` uses Flask's built-in server with
`debug=False` and `use_reloader=False`. It starts fast, binds to the configured
local or LAN address, serves one user and exits cleanly. A bind outside loopback turns on the
[token wall](#token-wall).

The MCP server starts the Web UI with `--exit-when-unused`: it exits by itself when no MCP
process holds a lease on it (see [`architecture.md`](architecture.md)). A Web UI that you
start by hand does not take that flag and keeps running until you stop it.

Use it for the local CLI, `uvx`, VS Code, Cursor, Claude Desktop and SSH tunnels.

## WSGI / Reverse Proxy Profile

Use when the Web UI stays up, is remote, runs under systemd, or sits behind
nginx / Apache / a corporate proxy. Do not treat ordinary HTTP success as SSE
health; verify with `curl -N /api/events`.

```bash
python -m pip install ai-intervention-agent waitress
waitress-serve --listen=127.0.0.1:8080 --threads=8 --call 'ai_intervention_agent.web_ui_wsgi:create_app'
```

On POSIX, with long-lived SSE connections, prefer Gunicorn with gevent. Use one
worker, because the task queue and the SSE bus live in the memory of the process.

```bash
python -m pip install ai-intervention-agent gunicorn gevent
gunicorn 'ai_intervention_agent.web_ui_wsgi:create_app()' \
  --bind 127.0.0.1:8080 \
  --workers 1 \
  --worker-class gevent \
  --worker-connections 100 \
  --timeout 0
```

Multiple workers would each hold a separate queue and SSE bus unless a future
release adds an external backend.

`create_app` reads the same settings as the MCP-started Web UI:
`network_security.bind_interface`, `web_ui.port`, `web_ui.external_base_url`,
`mdns.hostname`, `network_security.trusted_hosts`, plus
`AI_INTERVENTION_AGENT_WEB_UI_HOST` and `AI_INTERVENTION_AGENT_WEB_UI_PORT`.
The bind host, `mdns.hostname`, `external_base_url` and `trusted_hosts` set the
accepted `Host` names. A `bind_interface` of `0.0.0.0` or `::` also accepts the IP
addresses of this computer's network cards, which the app reads for each request.
The port and `external_base_url` set the origins that may
write (see `cross_origin_write_blocked` in [troubleshooting.md](troubleshooting.md)).
Restart the WSGI server after a change. If the config cannot be read, the app falls
back to loopback and `ai.local`.
The listen address and port come from `--listen` / `--bind`, not from
`bind_interface` and `web_ui.port`.

## SSE Proxy Requirements

`/api/events` is Server-Sent Events. The route sends `Content-Type:
text/event-stream`, `Cache-Control: no-cache`, and `X-Accel-Buffering: no`.
nginx still needs:

```nginx
location /api/events {
    proxy_pass http://127.0.0.1:8080;
    proxy_http_version 1.1;
    proxy_set_header Connection "";
    proxy_set_header X-Forwarded-For $remote_addr;
    proxy_buffering off;
    proxy_cache off;
    proxy_read_timeout 1h;
}
```

Keep `proxy_set_header X-Forwarded-For` in this block. Without it, the stream
looks like `127.0.0.1` to access control (see
[Client Address Behind a Reverse Proxy](#client-address-behind-a-reverse-proxy)).

State-changing browser requests (`POST` / `PUT` / `PATCH` / `DELETE`, plus
`GET /api/feedback`) return `403 cross_origin_write_blocked` unless the request
comes from the Web UI page. Over plain HTTP with a proxy that rewrites `Host`,
set `web_ui.external_base_url` or pass the original `Host` and list it in
`network_security.trusted_hosts` (see
[Troubleshooting §19](troubleshooting.md#19-a-button-in-the-web-ui-does-nothing-and-the-browser-shows-403-cross_origin_write_blocked)).

Outside loopback, set `network_security.api_token`, narrow `network_security.allowed_networks`
and prefer SSH tunnels when you can ([Token Wall](#token-wall)).

## Client Address Behind a Reverse Proxy

Access control and rate limits use one client IP. Remote connections use their
socket address; connections from the same host through a local proxy use
`X-Forwarded-For`.

The client is the entry `network_security.trusted_proxy_hops` counts from the
right:

- `1` (default): one proxy next to the Web UI (nginx). Client is the last entry.
- `2`: CDN → nginx → Web UI. nginx must use `$proxy_add_x_forwarded_for`.
- `0`: ignore `X-Forwarded-For`; every proxied request is `127.0.0.1`.

If the header has fewer entries than the number, the Web UI uses the first entry.
Valid range 0–8; an invalid value reads as `1` with a log warning. Changes apply
in about 2 seconds. If you set the number above the real count of proxies, an entry
that the visitor wrote counts as the client.

The proxy must append an address it saw. Safe:

```nginx
location / {
    proxy_pass http://127.0.0.1:8080;
    proxy_set_header X-Forwarded-For $remote_addr;
    # proxy_set_header X-Forwarded-For $proxy_add_x_forwarded_for;
}
```

Passing `$http_x_forwarded_for` through unchanged is not safe. If the header is
missing, every visitor looks like `127.0.0.1`.

Waitress 3.0+ strips forwarded headers unless you name the proxy:

```bash
waitress-serve --listen=127.0.0.1:8080 --threads=8 \
  --trusted-proxy=127.0.0.1 --trusted-proxy-headers=x-forwarded-for --trusted-proxy-count=1 \
  --call 'ai_intervention_agent.web_ui_wsgi:create_app'
```

Gunicorn and Flask's built-in server leave `X-Forwarded-For` unchanged.

Local-only routes use the same IP:
`POST /api/system/rotate-api-token`, `GET /api/system/api-token-info`, and
(without a valid API token)
`POST /api/system/log-level`, `POST /api/system/open-config-file`,
`GET /api/system/open-config-file/info`. Run on the server, for example
`curl http://127.0.0.1:8080/api/system/api-token-info`. The last three routes also
accept the API token. With `trusted_proxy_hops = 0`, traffic through the proxy counts
as this machine.

A request from `127.0.0.1` that carries `X-Forwarded-Proto`, `Forwarded` or `X-Real-IP` but no
usable `X-Forwarded-For` comes from a proxy that does not say who the visitor is. While
`trusted_proxy_hops` is 1 or more, the token wall and the routes above treat that visitor as
another computer: a wall that is on asks for the token, the routes answer `403` (the three that
take the API token accept it; `rotate-api-token` and `api-token-info` never do), and the log has
one `WARNING`. Add `proxy_set_header X-Forwarded-For $remote_addr;` to the proxy. A request with no
proxy header at all is a program or a browser on this machine.

## Token Wall

While `network_security.bind_interface` (or `AI_INTERVENTION_AGENT_WEB_UI_HOST`) is not a loopback
address, the Web UI answers every client that is not on this computer with `401` until the client
shows `network_security.api_token`. A loopback bind has no wall. The check of `allowed_networks` and
`blocked_ips` comes first: a client outside `allowed_networks` (by default this computer and the
private ranges `192.168.0.0/16`, `10.0.0.0/8` and `172.16.0.0/12`) or on `blocked_ips` gets `403`,
not `401`. The rules, the sign-in steps and the open paths are in
[`configuration.md`](configuration.md#token-wall). For a deployment:

- **WSGI**: the wall follows `bind_interface`, not `--listen` or `--bind`. A server that listens on
  every address while `bind_interface` is `127.0.0.1` runs with no wall. Keep the server on
  `127.0.0.1`, or set `bind_interface` to the address that the server listens on.
- **A proxy on this computer**, with the Web UI on `127.0.0.1`: no wall. Sign-in and TLS are the
  job of the proxy. Let the proxy connect to `127.0.0.1`. A Web UI on `0.0.0.0` counts the
  addresses of this computer's network cards as this computer, so a proxy that connects by one
  of them and sends no `X-Forwarded-For`, `Forwarded` or `X-Real-IP` looks like a browser on this
  computer, and its visitors pass without a token.
- **A proxy on another computer**, with the Web UI on a LAN address: the proxy is the client, so it
  must show the token with every request: `proxy_set_header X-API-Token "<token>";`. Every visitor
  of the proxy then passes, so the proxy must sign its visitors in itself.
- **TLS and the cookie**: the session cookie gets the `Secure` flag when the WSGI server tells the
  Web UI that the connection is HTTPS, and when a proxy on this computer ends TLS and sends
  `X-Forwarded-Proto: https` (while `trusted_proxy_hops` is 1 or more, the default). A header from
  any other address is not believed. A proxy on another computer, or one that sends no such header
  and speaks plain HTTP to the Web UI, leaves the flag off. Behind such a proxy, keep the Web UI on
  `127.0.0.1` and let the proxy handle sign-in.
- **Monitoring**: `/api/health` and `/api/system/health` stay open. A scraper on another computer
  shows the token for `/api/system/metrics`.

## Validation Checklist

```bash
curl -i http://127.0.0.1:8080/api/system/health
curl -N http://127.0.0.1:8080/api/events
uv run pytest -q tests/test_web_ui_wsgi_profile_r452.py tests/test_sse_last_event_id_r41.py
```

From another machine (not the server):

```bash
curl -i http://<proxy address>/api/system/api-token-info
```

Expect `403`, or `401` while the [token wall](#token-wall) is on, because the wall answers first.
A `200` means every visitor looks like `127.0.0.1`: fix the proxy
headers and `trusted_proxy_hops` first, because `blocked_ips` cannot tell visitors apart
until the app sees their real addresses. After a `403`, block that machine in
`network_security.blocked_ips` and confirm the stream refuses it:

```bash
curl -i -m 3 http://<proxy address>/api/events
```

A healthy stream prints `: connected` at once, then `event: heartbeat` every 25
seconds while it is idle. No early comment means something is buffering SSE.

Same-origin tabs share one `EventSource` when `BroadcastChannel` exists, to stay
under the HTTP/1.x per-browser SSE connection limit; otherwise each tab connects
directly.

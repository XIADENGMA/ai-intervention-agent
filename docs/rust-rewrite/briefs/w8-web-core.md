# Brief W8: web core (security, auth, request handling)

Slice name: `webcore`. Branch: `rust-rewrite-webcore`.

## Goal

Port everything that sits around the routes of the Web UI: which clients and hosts may connect, the token wall, cross-origin protection, client IP detection behind proxies, request body rules, error pages, the TLS hint, and the order in which these checks run. After your slice, every route that other workers add later is protected exactly as in Python, without writing any protection code of its own.

## Python files to port (read every one in full)

- `web_ui_security.py` (trusted hosts, `Host` checks including IPv6, cross-origin write checks, CSP and security headers, access list `_is_ip_allowed`, `X-Forwarded-For` and proxy hops, proxy HTTPS detection)
- `web_ui_auth.py` and `web_ui_routes/auth.py` (the token wall rules, `POST /api/session`, session cookie, wrong-token throttling, public paths, the 401 and 429 answers)
- `web_ui_routes/_request_body.py` (bounded JSON, nesting limit, `require_json_object`, `InvalidRequestBody` answers)
- `web_ui_http.py` (a plain-HTTP port that receives a TLS handshake answers with a hint instead of garbage)
- `web_ui_wsgi.py`: drop it, it serves Waitress and Gunicorn deployments. Log the decision.
- From `web_ui.py`: the application setup, the order of `before_request` and `after_request` hooks, error handlers (404, 405, 413, 500, JSON versus HTML choice), the max request size settings (`MAX_CONTENT_LENGTH`, `MAX_FORM_MEMORY_SIZE`), `shutdown_server`. Read the whole file, but port only the parts above. The page template context and `GET /` belong to the pages worker. The routes belong to later workers.
- `templates/sign_in.html` and `templates/not_found.html`: render them with `minijinja` inside your own module. The pages worker renders the other two templates with its own environment. The lead merges the two later.
- `text_safety.py`: lone surrogates are replaced by U+FFFD before JSON parsing. Build `web/json.rs` with a body parser that does this (decision D1 in `docs/rust-rewrite/decisions.tsv`: `NaN`, `Infinity` and 64-bit-overflow integers are rejected as invalid JSON). Python's `scrub_lone_surrogates` also cleans form fields, so the helper must be usable for query and form text too.
- Read the tests under `tests/` that name these modules.

Already done, use them: `web/` (router and `AppState`, `limiter.rs` with `Policy`, `headers.rs` with CSP nonce, CORS and rate-limit headers, `events.rs`), `config/model.rs` (`NetworkSecurityConfig` and `WebUiConfig`; the config worker is extending them in parallel and also ports `web_ui_validators.py`; read settings through `ConfigHandle::snapshot()` and do not copy the types), `pycompat.rs`, `clock.rs`.

## Rust modules you own

`crates/ai-intervention-agent/src/web/` except `routes/` (you may add `routes/auth.rs` for `POST /api/session`). That includes `mod.rs` (the router and the layer order), `headers.rs`, `limiter.rs`, `state.rs`, `events.rs`, plus new files for the access list, trusted hosts, the wall, bodies, errors and the TLS hint.

## Details that need care

- The order of checks decides which status code a client sees. Read the Python hooks and the tests, then reproduce the order in tower layers, with the same status, body and headers for every refusal.
- A client counts as "on this computer" by its connection address. The harness always connects from `127.0.0.1`. To test other clients, use `X-Forwarded-For` with `trusted_proxy_hops` set in the scenario `config`, `blocked_ips`, and an `allowed_networks` list that excludes loopback. To test the wall, bind to `0.0.0.0` (a scenario `server_args` entry) and send forwarding headers. Read the code for exactly when a client counts as local.
- The Flask-CORS rules are already in `headers.rs`. Check them against the Python tests and fix differences.
- Rate limits: the `Policy` type exists. Verify the default and per-route limits against `limiter.py`-equivalent code in `web_ui_rate_limiter.py` and its tests.
- The pending-scenario ratchet (`contract/pending.txt`) lets you list scenarios that need routes from other workers. Prefer scenarios against routes that exist (`/api/health`, `/api/capabilities`, `/api/time`) and against unknown paths.

## Tests you must write

1. Vectors for pure functions: host normalization and matching, origin checks, forwarded-for parsing, token comparison, session cookie value, public path matching, JSON nesting limit, lone-surrogate scrubbing (all code points around the surrogate range), bounded JSON loader errors.
2. Golden scenarios (prefix `webcore_`): every refusal of every layer, with config overlays; the wall with header token, `Authorization: Bearer`, cookie, wrong token, throttling after repeated wrong tokens; sign-in route; `Host` header variants; cross-origin writes with and without `Origin`; oversize bodies; invalid JSON; deep nesting; 404 and 405 as HTML and as JSON; HEAD and OPTIONS; the TLS hint (a raw TCP client sends a TLS ClientHello, needs a harness step kind for raw bytes: add it).

## Out of scope

Static files and the `/` page (pages worker), all `/api/...` routes except `/api/session`, mDNS, the lease routes.

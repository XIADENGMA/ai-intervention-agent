## Verdict
I would sign off on the HTTP surface (area B, first half). The token wall, Host and Origin checks, rate limits, SSE (ordering, `Last-Event-ID` replay, 25 s heartbeat, bounded backpressure), static files (gzip/br negotiation, Range, ETag/304) and task-file persistence matched the Python oracle in every live probe I ran — including malformed input, oversized bodies, multipart forms, SIGKILL and non-reading SSE clients — and three mutation tests proved the locks hold. Two P3 wire-level divergences remain (missing `Server` header; hyper's bare 400 for out-of-spec request targets). Neither blocks sign-off, but both should be recorded in `decisions.tsv` or the audit.

## Findings
| ID | Severity | Confidence | Where | What is wrong | How I know | Suggested fix |
|---|---|---|---|---|---|---|
| B1 | P3 | 95% | whole HTTP surface | Every Rust response lacks the `Server` header; the oracle sends `Server: Werkzeug/3.1.9 Python/3.13.15`. Wire-visible; no decision row found (`rg -ni "server header\|werkzeug" docs/rust-rewrite/decisions*` → no match). | `curl -s -D - -o /dev/null http://127.0.0.1:8199/api/health` → no `server:`; oracle 8299 → the Werkzeug line. Header-name diff across 28 compared routes: `oracle-only=['server']`. | Send a fixed `Server:` value and record it, or record the absence as intended divergence. |
| B2 | P3 | 90% | HTTP request-line layer (hyper) | Out-of-spec request targets get a bare `400 Bad Request` (empty body, no JSON/CSP/security headers, connection close/reset). Werkzeug parsed the same lines and answered app-level: raw `<`/`>` and raw `0x01` → JSON 404 with full security headers; raw space → Werkzeug HTML 400. Only malformed requests hit this; `{`, `\`, `%3C…%3D`, absolute-form behave identically on both. | python socket probe: `GET /api/tasks/<task_id> HTTP/1.1` → rust `b'HTTP/1.1 400 Bad Request\r\nconnection: close\r\ncontent-length: 0\r\ndate:…'`; oracle `HTTP/1.1 404 NOT FOUND` + `Content-Type: application/json` + CSP. Same split for `\x01` (400+RESET vs 404 JSON) and `GET /api/ta sks` (bare 400 vs HTML 400). | If parity to malformed requests matters, answer Werkzeug's shape for targets the app would route; otherwise record the divergence (hyper rejects before the app). |

## Verified fine
- Token wall: query-string token ignored (401); header/`Bearer`/session-cookie pass; 10 wrong tokens → 429 + `Retry-After`; tokenless sweep of all 60 routes on the non-loopback bind → 401 everywhere protected, public paths pass; check order matches oracle (untrusted Host without token → 401 first on both; with token → identical 400 page).
- Cross-origin: foreign Origin on all 23 state-changing route+method pairs → identical statuses (0 mismatches); `Sec-Fetch-Site: cross-site` → 403 both; CORS echoes only listed origins; absolute-form targets → 400/200 parity.
- Traversal: 8 raw/percent-encoded traversal targets → 404/308 only; static tree embedded.
- Bodies: 200MB `Content-Length` → instant 413; 110MB chunked → 413; 200k-deep JSON → 400, no crash. Big-integer/NaN 400-vs-200 is recorded decision D1 — not a finding.
- Multipart: normal submit 200 identical; wrong field 400; >500KB field 413; 11MB file 400; 1100 parts 413 — all identical.
- Rate limiter: identical 200×10→429 sequence, headers and body on both servers.
- Task data: SIGKILL during 30 parallel creates → file parses, no temp files; restart restores all 10 tasks.
- SSE: `: connected`, ordered ids; `Last-Event-ID` replay correct (1→id 2 onward; 99→nothing); heartbeat 25 s on both (90 s capture: 25.0/50.0/75.0 vs 25.0/50.2/75.3); 3 non-reading clients + 120 events → RSS 18448→18608 KB (queue 64, cut at 48).
- Static files: gzip/br/identity negotiation, `Cache-Control`, `ETag` rule, `If-None-Match` 304, and six Range probes all identical.
- Differential probes: 28 odd-input cases and a 21-step task lifecycle — identical except volatile time fields; remaining GET/system routes identical after normalizing environment (config path, bind address, log level). Log language (English vs Chinese) and `/apidocs` wording are recorded decisions.
- Header injection: CRLF/quoting in multipart filename → no injected headers (404 both); CRLF in `task_id` → 400 `task_id 不能含控制字符` both. No token in logs or GET answers.
- Panic scan over `src/web` clean (compile-time constants only); test suites in the area pass: `web_pipeline` 16, `static_routes` 5, `tasks_gap_persist` 5, `submit_routes` 18, `sse_events` 15.
- Mutations (all caught, all restored, `git status` clean): trust `evil.test` → host test fails (200 vs 400); `MAX_FAILURES` 10→100 → lockout test fails (401 vs 429); flipped query/header replay priority → SSE test fails (1 vs 3 events).

## Guesses
- B2 probably extends to other bytes hyper rejects in the request line (proved `<`, `>`, `0x01`, space; not exhaustive).
- `X-RateLimit-Reset` equality at window rollover was not compared to the second; spot values matched.
- Per-client limiter scoping could not be exercised live (no second routable local address); unit tests cover it.

## Not reviewed
- Notifications, config editor, local images, SSRF in image fetch (other reviewers). TLS, lease/start-lock, replace-older-Web-UI (service area). Upload validator content checks (sizes only exercised). Browser-level page behavior, `cargo xtask e2e`, full workspace tests, fmt/clippy (time budget).

Report also saved to `/private/tmp/review-out/aw-job.eNG8Gc/findings.md`.

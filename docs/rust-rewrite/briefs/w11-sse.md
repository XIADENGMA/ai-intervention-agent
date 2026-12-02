# Brief W11: server-sent events

Slice name: `sse`. Branch: `rust-rewrite-sse`. Read `routes-common.md` too.

## Goal

Port the event stream of the Web UI: the bus, `GET /api/events`, and `GET /api/system/sse-stats`. The page keeps one stream open to learn about changes without polling. A Rust client must see the same event names, ids, payload keys, replay behavior, heartbeats and gap warnings.

## Python to port (read every line)

- `web_ui_routes/task.py:1-60` and `:150-880`: the schema-validation mode (`AIIA_SSE_SCHEMA_VALIDATE`), the snapshot types, `_format_sse_*` payload builders, `_serialize_sse_payload`, the size check, `_SSEBus` (history ring with ids, subscribe with replay from an id, emit, heartbeat bump, latency recording, stats snapshot), `_on_task_status_change`, `_ensure_sse_callback_registered`.
- `web_ui_routes/task.py:882-1020`: the `/api/events` view (the `Last-Event-ID` header and the query form, the response headers, the generator loop, the disconnect handling).
- `web_ui_routes/system.py:2008-2123`: `/api/system/sse-stats`.
- `sse_event_schemas.py` (the tasks worker ported the schemas to `tasks/schemas.rs`; reuse them) and every `emit(` call of the Python tree (`rg "emit\(" src/ai_intervention_agent`): other events such as `config_changed` come from the config sync and the notification code. List all of them in your API map.
- The tests under `tests/` that name these.

## Rust modules you own

`crates/ai-intervention-agent/src/web/sse/` (the bus), `web/routes/events.rs`, `web/routes/sse_stats.rs`. You replace `web/events.rs`, which is a placeholder that webcore left. Keep `AppState.events` as the field name and change its type. Callers that publish events use a small `emit(event_type, data)` method with the Python semantics. The task queue broadcasts `TaskEvent` through `TaskQueue::subscribe()`: start a task in the bus that maps each one to the `task_changed` event of Python (read `_on_task_status_change` for the payload), owned by the bus and stopped with it.

## Details that need care

- Event ids, the history ring size, the heartbeat period, the gap warning rule (the id the client sent is older than the oldest id in the ring), the oversize drop (a payload over the byte limit is replaced by a small notice), the order of replayed events before live ones, and what happens to a slow client.
- The response is a stream. The pipeline adds headers after the view: check that it does not buffer the body or add a content length.
- Time comes from the clock in the state, so tests drive it. A test that needs a heartbeat must not wait 30 real seconds.
- The latency statistics (`record_emit_to_deliver_latency_ns`, quantiles) feed `/api/system/sse-stats` and the Prometheus output (the metrics slice reads `stats_snapshot`). Port the snapshot struct with the same field names.

## Tests you must write

1. Vectors for the payload builders and the stats math (recorder under `tools/golden/vectors/`, with a fresh `_SSEBus` and injected time and ids).
2. Unit tests of the bus with a fake clock: replay from each id, gap, ring wrap, oversize, unsubscribe.
3. Scenarios (`sse_*`): connect and read the first events, `Last-Event-ID` replay, the stats route, a client that sends a bad id, the 405 and 404 shapes. A scenario that needs `POST /api/tasks` to produce an event is pending until `tasks-write` lands.

## Out of scope

Task routes, the config sync that emits `config_changed` (the `service` slice calls your `emit`), notifications.

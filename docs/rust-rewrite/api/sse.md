# SSE slice: API map

This page maps the event bus, `GET /api/events` and `GET /api/system/sse-stats` of the Python server to their Rust port. Callers in other slices port from it.

- Python: the SSE parts of `web_ui_routes/task.py` (lines 1-60, 150-880 and the `sse_events` view at 882-1015), `sse_stats` of `web_ui_routes/system.py` (2008-2118), and `sse_event_schemas.py` (the tasks slice ported it to `tasks/schemas.rs`, and the bus reuses it).
- Rust: `ai_intervention_agent::web::sse` in `crates/ai-intervention-agent/src/web/sse/`, and the two routes `web/routes/events.rs` and `web/routes/sse_stats.rs`. `web/events.rs`, the placeholder of webcore, is gone.
- Out of scope: the task routes, the config sync that emits `config_changed`, the notification code, the Prometheus renderer and the health route.

## Wiring

```rust
use serde_json::json;

// The state builds the bus from its clock. There is nothing to start and nothing to stop.
let bus = state.events.clone();            // EventBus is one Arc, so a clone is cheap

// A publisher (the config sync, the log level route):
state.events.emit(
    "log_level_changed",
    &json!({ "old_level": "INFO", "new_level": "DEBUG", "logger": "root", "changed_by": "127.0.0.1" }),
);

// A reader of the counters (the metrics renderer, the health route):
state.events.settle().await;               // item 4 below
let stats = state.events.stats_snapshot();
```

`AppState::with_parts` makes the bus with `EventBus::new(clock)`. `routes::router()` merges `events::routes()` and `sse_stats::routes()`. The first `GET /api/events` that is not a `HEAD` starts the task that turns the changes of the task queue into `task_changed` events. When the last clone of the bus is dropped, that task stops.

## What changes for a caller

1. There is no global. `from ...web_ui_routes.task import _sse_bus` becomes `state.events`.
2. A payload is a `&serde_json::Value`, and `Value::Null` stands for `None`. Every falsy payload goes out as `{}`, as `data or {}` has it. The text uses the separators of `json.dumps` (`", "` and `": "`) and keeps non-ASCII characters.
3. A subscription is a value. `subscribe` returns a `Subscription`, and dropping it takes the queue off the bus. `unsubscribe(q)` has no counterpart. A reader calls `next(wait).await` and gets a `Next`.
4. Task events travel on a channel, not in a callback. The channel is one step slower than a call, so a route that reads the bus right after a change of a task must call `settle().await` first. `settle` waits until every change that the queue announced before the call is on the bus, and returns at once when no stream was ever opened. `GET /api/events` and `GET /api/system/sse-stats` already do this.
5. Time comes from the clock of the state. The heartbeat's `ts_unix` and the latency readings read it. A test drives both with `ManualClock`. The wait of 25 seconds uses the Tokio timer, so `#[tokio::test(start_paused = true)]` reaches a heartbeat without waiting.
6. The schema mode (`AIIA_SSE_SCHEMA_VALIDATE`) is read once, when the bus is made, as Python reads it at import. A test that needs a mode builds the bus with `EventBus::with_mode(clock, mode)`. No test sets an environment variable.
7. The test hooks of Python are gone. A test makes a new bus where Python made `_SSEBus()` or patched the module global.

## `task.py`

### Module level

| Python | Rust | Notes |
| --- | --- | --- |
| `logger` | `tracing` macros | Messages are English. |
| `_SSE_SCHEMA_VALIDATE_ENV_VAR` | `mode::ENV_VAR` | `"AIIA_SSE_SCHEMA_VALIDATE"`. |
| `_SSE_SCHEMA_VALIDATE_DEFAULT_MODE` | `SchemaMode::Off` | |
| `_SSE_SCHEMA_VALIDATE_VALID_MODES` | `SchemaMode::{Off, Warn, Strict}` | `as_str()` gives `"off"`, `"warn"`, `"strict"`. |
| `_read_sse_schema_validate_mode()` | `SchemaMode::from_env()`, `SchemaMode::parse(&str)` | Strip and lower-case. Empty or unknown text is `Off`. `from_env` logs the one-time warning for unknown text. |
| `SSELatencySnapshot` | `latency::Latency` | `{ p50_ms: Option<f64>, p95_ms: Option<f64>, count: usize }`. Both quantiles are `None` when `count` is 0. |
| `SSEBusStatsSnapshot` | `stats::StatsSnapshot` | The same field names. `to_json()` gives the dict with the keys in the order of Python. |
| `_SSE_DISCONNECT_SENTINEL` | private `Item::Disconnect`, seen by a reader as `Next::Disconnected` | |
| `_SSE_EMPTY_JSON` | `format::EMPTY_JSON` | |
| `_format_sse_heartbeat_payload(now_unix=None)` | `format::heartbeat_payload(now_unix: f64) -> String` | The caller passes `bus.unix_seconds()`, which is the `None` default. The whole seconds are cut toward zero. A number that is not finite gives `{}`, as the `except` has it. |
| `_format_sse_gap_warning_payload(after_id)` | `format::gap_warning_payload(i64)` | |
| `_format_sse_oversize_drop_payload(name, size, limit) -> str \| None` | `format::oversize_drop_payload(&str, usize, usize) -> String` | The `None` came from a JSON encoder that failed. A Rust string always encodes. |
| `_serialize_sse_payload(data) -> (data, str \| None)` | `format::serialize_payload(&Value) -> String` | The `None` branch is for a value that the encoder refuses. A `Value` cannot be one. |
| `_sse_serialized_utf8_exceeds_limit(serialized, limit)` | `format::utf8_exceeds_limit(&str, usize) -> (bool, usize)` | The same short cuts. The count is of characters below a quarter of the limit, and of bytes above it. |
| the frames written inside `generate()` | `format::{CONNECTED_FRAME, heartbeat_frame, event_frame}` | An empty event name becomes `message`. The gap warning has id -1 and no `id:` line. |
| `_sse_bus` | `AppState.events: EventBus` | |
| `_on_task_status_change(task_id, old_status, new_status)` | private `forward::publish`, with `TaskEvent::payload()` | Keys `task_id`, `old_status`, `new_status`, `stats`. Python left `stats` out when it could not read the queue. The Rust event always carries the counts of the whole operation. |
| `_sse_callback_registered`, `_sse_callback_lock` | a slot inside the bus, behind a mutex | |
| `_ensure_sse_callback_registered()` | `EventBus::ensure_task_forwarding(&TaskQueue)` | The events route calls it at the first request that is not a `HEAD`. Calling it again does nothing. The "fall back to polling" branch has no counterpart, because starting the task cannot fail. |
| `_TRUTHY_QUERY`, `_FALSY_QUERY`, `_parse_bool_query`, `_parse_since_iso`, `_task_modified_since`, `_strip_images_from_result` | not here | Helpers of the task routes that sit inside the line range of the brief. `tasks-read` (brief W12) owns them. |
| `COUNTDOWN_*`, `TASK_ID_MAX_LENGTH`, `_task_id_unusable_reason`, `_BACKTICK_RUN`, `_longest_backtick_run`, `_markdown_fence`, `_markdown_code_span`, `_LINE_BREAK`, `_markdown_list_item` | not here | Lines 60-150. `tasks-read` and `tasks-write` own them. |

### `_SSEBus`

| Python | Rust | Notes |
| --- | --- | --- |
| `_SSEBus()` | `EventBus::new(Arc<dyn Clock>)`, `EventBus::with_mode(clock, SchemaMode)` | `new` reads the mode from the environment. |
| `_QUEUE_MAXSIZE` (64) | `bus::QUEUE_MAXSIZE` | |
| `_BACKPRESSURE_THRESHOLD` (48) | `bus::BACKPRESSURE_THRESHOLD` | |
| `_HISTORY_MAXLEN` (128) | `bus::HISTORY_MAXLEN` | |
| `_OVERSIZE_LIMIT_BYTES` (262144) | `bus::OVERSIZE_LIMIT_BYTES` | |
| `_LATENCY_SAMPLES_MAXLEN` (512) | `latency::SAMPLES_MAXLEN` | |
| `_EMIT_BY_TYPE_MAX_CARDINALITY` (100) | `bus::EMIT_BY_TYPE_MAX_CARDINALITY` | |
| `_EMIT_BY_TYPE_OVERFLOW_BUCKET` | `bus::EMIT_BY_TYPE_OVERFLOW_BUCKET` | `"__other__"`. |
| the names `"gap_warning"`, `"oversize_drop"`, `"task_changed"` | `bus::GAP_WARNING`, `bus::OVERSIZE_DROP`, `forward::TASK_CHANGED` | |
| `_subscribers`, `_lock`, `_next_id`, `_history`, the counters, `_emit_by_type`, `_emit_by_type_cap_hit_warned`, `_schema_validate_mode`, `_schema_violation_total`, `_latency_samples_ns` | private fields of the bus | One mutex covers the counters, the ring and the subscribers. |
| `subscribe(after_id=None) -> queue.Queue` | `subscribe(&self, after_id: Option<i64>) -> Subscription` | The replay and gap rules are in the doc comment. |
| `unsubscribe(q)` | `Drop for Subscription` | |
| `emit(event_type, data=None)` | `emit(&self, event_type: &str, data: &Value)` | `Value::Null` is `None`. |
| `subscriber_count` (property) | `subscriber_count() -> usize` | |
| `latest_event_id` (property) | `latest_event_id() -> i64` | |
| `history_snapshot() -> list[tuple[int, dict]]` | `history_snapshot() -> Vec<Arc<Event>>`, oldest first | `Event { id, event_type, serialized, emit_ns }`. The `data` dict of the Python payload has no field, because only a failed serialization read it. |
| `bump_heartbeat()` | `bump_heartbeat()` | |
| `record_emit_to_deliver_latency_ns(ns)` | `record_latency_ns(i64)` | A negative reading is dropped. |
| `_compute_latency_snapshot()` | `LatencyRing::snapshot() -> Latency` | The general rule gives what the hand-written branches for 1 to 4 readings give. |
| `stats_snapshot()` | `stats_snapshot() -> StatsSnapshot` | |

Rust only: `EventBus::{now_ns, unix_seconds, settle}`, `Subscription::{next, try_next, queued}`, `Next::{Event, Disconnected, TimedOut}`, `LatencyRing::record`, `latency::round_ms`, and `stream::{frames, frames_checked, Frames, HEARTBEAT_AFTER}`.

### The `sse_events` view

| Python | Rust | Notes |
| --- | --- | --- |
| `@self.app.route("/api/events")` with `@self.limiter.limit("300 per minute")` | `routes/events.rs`, `routes()`, `Policy::Per("300 per minute")` | `GET`, `HEAD` and `OPTIONS` are allowed. Other methods get the 405 JSON of the API. |
| the headers dict | `answer()` | `Content-Type: text/event-stream; charset=utf-8`, `Cache-Control: no-cache`, `X-Accel-Buffering: no`. No `Connection` and no `Content-Length`. |
| the `HEAD` short cut | `events()` | Status and headers with an empty body. It never subscribes and never starts the forwarder. |
| `_ensure_sse_callback_registered()` | `ensure_task_forwarding(&state.tasks)` then `settle().await` | |
| the `last_event_id` query and the `Last-Event-ID` header | `requested_after_id()` | The first non-empty value of the query, else the header. Python `int()` rules after a strip (`+5`, `1_000` and Arabic-Indic digits count). Zero, negative and unparsable text mean no id. A huge id is `i64::MAX`. |
| `self._open_stream_guard()` | `web::guard::open_stream_guard` and `StreamGuard::may_continue()` | Webcore owns the wall. The stream asks again before each frame and before each heartbeat. |
| `generate()` | `stream::frames(bus, subscription, guard)` | The comment frame first. A body stream that is dropped drops the subscription, as the `finally` does. |
| `q.get(timeout=25)` | `Subscription::next(HEARTBEAT_AFTER)` | |

## `system.py`

| Python | Rust | Notes |
| --- | --- | --- |
| `sse_stats` with `@self.limiter.limit("60 per minute")` | `routes/sse_stats.rs`, `Policy::Per("60 per minute")` | The body is `{"success": true, ...snapshot}`, written like Flask writes it (sorted keys, compact). The 500 answer `Failed to read SSE stats snapshot` has no counterpart: the counters cannot fail to read. |
| the Prometheus renderer (`system.py:1072-1160`) | `state.events.stats_snapshot()` | `system-obs` calls `settle().await` first. The SSE counters and gauges come from the fields of `StatsSnapshot`. `schema_violation_total` is exported only when the mode is not `off`. |
| the health check, block `sse_bus` (`system.py:2226`) | `state.events.stats_snapshot()` | Reads `subscriber_count`, `backpressure_discards` and `gap_warnings_emitted`. |
| `server.py` `_fetch_sse_stats_cached` (MCP `aiia://server/info`) | the HTTP route | The MCP server reads the route, not the bus. Nothing to change. |

## Every `emit(` call site

`rg "emit\("` over `src/ai_intervention_agent` finds three callers of the bus and one unrelated `emit` (the log handler in `enhanced_logging.py`). The notification code does not publish events.

| Python site | Event | Payload keys | Rust |
| --- | --- | --- | --- |
| `task.py:842`, `_on_task_status_change` | `task_changed` | `task_id`, `old_status`, `new_status`, `stats` | The forwarder in `web/sse/forward.rs`, fed by `TaskQueue::subscribe()`. Done. |
| `web_ui_config_sync.py:182`, `_emit_config_changed_to_sse_bus` | `config_changed` | `reason` (`"config_file_modified"`), `hint` (`"The config file changed. Refresh the page to see the latest content."`) | Not ported here. The `service` slice calls `state.events.emit`. It owns the leading-edge debounce of 0.25 s, and can read `ConfigHandle::subscribe()`. |
| `system.py:2630`, `POST /api/system/log-level` | `log_level_changed` | `old_level`, `new_level`, `logger`, `changed_by` | Not ported here. The slice that ports the route calls `state.events.emit` after the level changed. |
| `task.py:570-581`, inside `emit` | `oversize_drop` | `original_event_type`, `size_bytes`, `limit_bytes` | `EventBus::emit`. It takes an id and counts in `emit_total`, `emit_by_type` and `oversize_drops`. |
| `task.py:512-523`, inside `subscribe` | `gap_warning`, id -1, no `id:` line | `reason` (`"history_evicted"`), `after_id` | `EventBus::subscribe`. |
| `task.py:975`, inside `generate()` | `heartbeat`, no id | `ts_unix` | `stream::frames`. It is not on the bus, so it does not count in `emit_total`. |

The frames of a stream start with the comment `: connected`. A client that reads lines sees `: connected`, an empty line, then the frames. `WebClient::events` of the mcp slice reads them without change.

## Tests and scenarios

| What | Where |
| --- | --- |
| Vectors of the payload builders and the byte limit | `tools/golden/vectors/sse_format.py`, `contract/vectors/sse_format.json`, `tests/vectors_sse_format.rs` |
| Vectors of 30 scripts on a real `_SSEBus` and the real view (replay from each id, gap, ring wrap, backpressure, oversize, the type cap, latency math, the schema modes, heartbeats, the token wall, HEAD, stats route) | `tools/golden/vectors/sse_bus.py`, `contract/vectors/sse_bus.json`, `tests/vectors_sse_bus.rs` |
| Bus tests with a fake clock | `src/web/sse/tests.rs` |
| The routes through the whole pipeline, and two real sockets | `tests/sse_events.rs` |
| Scenarios that run on both servers | `contract/scenarios/sse_connect`, `sse_head`, `sse_heartbeat`, `sse_last_event_id_forms`, `sse_methods`, `sse_stats_idle`, `sse_stats_schema_{strict,warn,bogus}` |
| Scenarios that wait for `tasks-write` | `sse_task_changed`, `sse_replay`, `sse_lazy_registration`, listed in `contract/pending.txt` |
| Stand-ins for those three | `tests/sse_task_scenarios.rs` |

The stand-ins play the pending scenarios with `TaskQueue::add_task` in place of `POST /api/tasks` and compare every event and every stats body with the golden files of the oracle. When `tasks-write` lands, remove the three lines from `contract/pending.txt`, check that `cargo xtask contract verify sse_` passes, and delete `tests/sse_task_scenarios.rs`.

## Quirks that were copied

1. The link to the task queue starts at the first `GET /api/events` that is not a `HEAD`. A change before that never reaches the bus. It takes no id and does not count.
2. A query value that is not empty and not a positive integer hides the header. `?last_event_id=abc` with `Last-Event-ID: 1` replays nothing.
3. A gap warning is followed by the oldest 63 events of the ring, not the newest. The queue holds 64 frames.
4. A replay that does not fit the queue loses its tail without a notice.
5. An id at or past the latest id replays nothing and gives no gap warning. A server that restarted counts from 1 again.
6. A subscriber is cut off when its queue holds 48 frames after an `emit`, and the stream ends after the frames it still holds.
7. A replayed event is timed against its original emit time, so the latency of a replay includes the time in the ring. The gap warning is not timed.
8. The token wall is checked before each frame and before each heartbeat, so a stream with a changed token ends at the next event, or at the next heartbeat when the bus is quiet.
9. An `oversize_drop` takes an id like any event. `emit_total` counts it once.
10. A HEAD answer of the Rust server carries `Content-Length: 0`, which axum adds. Python sends none. The harness ignores that header.

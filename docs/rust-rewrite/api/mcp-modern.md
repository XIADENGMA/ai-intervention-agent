# 2026-07-28 era slice: API map

This page maps the Python code that serves the 2026-07-28 protocol era to its Rust port. The stdio loop in `rpc.rs` calls it. No other slice calls it, because the era shows on the wire only.

- Python: the `mcp` SDK 2.3.0 and FastMCP 4.2.6 in the oracle environment. The files are `mcp/server/runner.py`, `mcp/shared/inbound.py`, `mcp/shared/dispatcher.py`, `mcp/shared/jsonrpc_dispatcher.py`, `mcp/server/lowlevel/server.py`, `mcp/server/subscriptions.py`, `mcp/server/connection.py`, `mcp/server/request_state.py` and `mcp_types/_v2026_07_28/`. The repository code does not change: `server.py` builds one server and the SDK serves it in both eras.
- Rust: `ai_intervention_agent::mcp::modern` in `crates/ai-intervention-agent/src/mcp/modern/` (`era`, `envelope`, `params`, `schema`, `shape`), the request path in `mcp/rpc/era.rs`, and the loop in `mcp/rpc.rs`. The scenarios are `contract/mcp/mcp_modern_*.json`. The vector `contract/vectors/mcp_modern_params.json.gz` holds the recorded checks of the params.
- Out of scope: the tool and the resources (`api/mcp.md`), the handshake era, and the HTTP transports of the SDK, which this server does not use.

## Wiring

`Server::serve` reads one line at a time and asks `Opening` what the line means. `Opening` keeps the frames that come before the first request. When the first request arrives it names the era, and the kept frames and the request go to `dispatch` in order. Every later frame goes straight to `dispatch` with the era that was decided.

```rust
let mut opening = Opening::default();
loop {
    let frame = parse_line(&line);
    if let Some((era, frames)) = opening.take(frame) {  // None while the era is open
        for frame in frames {
            self.dispatch(era, frame, &out, &mut tasks);  // Era::Handshake or Era::Modern
        }
    }
}
for frame in opening.end() {                            // the input ended before any request
    self.dispatch(Era::Handshake, frame, &out, &mut tasks);
}
```

`dispatch` sends a request of the handshake era to `Server::request` and a request of the new era to `Server::modern_request`. A notification goes to `Server::notification(era, ..)`. An answer of the client goes to the `BackChannel`.

### The era of a connection

1. The first request decides, once. A notification, an answer, a blank line and a line that is no JSON-RPC message come before it and decide nothing.
2. The era is the new one when the method is not `initialize` and `params._meta` is an object that holds the key `io.modelcontextprotocol/protocolVersion`. The key alone is the signal. A null or a number as its value still opens the new era, and the check of the envelope then refuses the request. `initialize` opens the handshake era even when it carries the envelope.
3. Up to eight frames before the first request are kept and replayed in order, ahead of the request. The ninth and every later one is dropped. A dropped frame never decides the era. The request is always kept.
4. When the input ends before any request, the kept frames go to the handshake loop and the server exits without a word.
5. A claim of the other era is refused for the rest of the connection. `initialize` in the new era gets `-32022` with `data` `{"supported": ["2026-07-28"], "requested": <the version, when it is a string>}`. A request with the envelope in the handshake era gets `-32600` and a message that names the era. Neither refusal costs a token of the rate limit or shows in the error statistics.

### A request of the new era

`Server::modern_request` runs the steps in this order. The order is part of the contract, because it decides which failure a client sees and which failures cost a token.

1. `initialize` is refused with `-32022`. Outside the middleware.
2. `envelope::ladder` checks the envelope: `_meta` is an object, it holds the version and the client capabilities, the version is a string, and the version is `2026-07-28`. The failures are `-32602` for the shape and `-32022` for the version. Outside the middleware.
3. The rate limit takes a token. The bucket is the one of the handshake era: 10 a second, burst 20, code `-32000`. Every failure below costs a token too.
4. `params::check` runs the checks of FastMCP: the whole `DiscoverRequest` for `server/discover`; the refusal of a `requestState` that is not null on `tools/call`, `resources/read` and `prompts/get` (`-32602`, data `{"reason": "invalid_request_state"}`); the wire model of the method, with the text of pydantic; a method without a handler (`-32601`); and the second look of the monolith model.
5. The handler runs. `server/discover`, the four lists and `prompts/get` answer at once. `tools/call`, `resources/read` and `subscriptions/listen` wait on something and run as tasks.
6. `shape` writes the answer in the key order of the Python model, with `resultType`, `ttlMs`, `cacheScope` and the server description under `_meta`.

A failure from step 3 on is counted in the error statistics under `{ErrorType}:{method}`, in the order of first occurrence, as in the handshake era.

### Notifications, calls and streams

- A notification gets no answer. `notifications/cancelled` cancels the request that its `requestId` names, in both eras. `notifications/initialized`, `notifications/progress` and `notifications/roots/list_changed` do nothing in the new era. The gate of the handshake does not exist there.
- A call of `interactive_feedback` runs the same wait for the Web UI as in the handshake era. `ModernPeer` is its `CallPeer`. It sends progress when the request has a token. It sends the `info` logs only when `_meta` holds `io.modelcontextprotocol/logLevel` and the level is `info` or `debug`. It asks nobody for roots, because the era forbids a request from the server, so a prompt is read against the other allowed folders.
- `subscriptions/listen` opens a stream. The first frame is `notifications/subscriptions/acknowledged` with the id of the request under `_meta` and the honored filter. A flag that is not true and an empty list of URIs are left out. The request gets no answer. A cancel ends the stream. The end of the input answers it with `-32000 "Connection closed"`, as it does a call. At most 1024 streams are open. The 1025th gets `-32603 "Subscription limit reached"` before an acknowledgement.
- The server publishes nothing, so a stream never carries more than its acknowledgement.

## What changes for a caller

1. `Server::serve` keeps its signature. A connection that opens with `initialize` runs as before. The 87 scenarios that existed before this slice and are not `mcp_modern_*` pass with their old goldens.
2. `Server::call_tool` and `Server::read_resource` take a `shape` function. The handshake era passes the plain result (`call_result`, `read_result`) and the new era passes `shape::call` and `shape::read`.
3. A cancel finds its request by `same_request`, in both eras. A string that spells an integer names that integer, as `coerce_request_id` does in the SDK. A boolean, a float and null name nothing.
4. A call is in the table of requests in flight before the next line is read, in both eras. A cancel right behind a call finds it.
5. A cancel takes the request out of the table at once. The end of the input then sends no `Connection closed` for it.

## `mcp/server/runner.py`

| Python | Rust | Notes |
| --- | --- | --- |
| `serve_dual_era_loop` | `rpc::Server::serve`, `modern::era::{Era, Opening}` | One loop, one `dispatch`. The era is a value that `dispatch` receives. |
| `_PRE_REQUEST_REPLAY_LIMIT` | `era::KEPT_FRAMES` | 8. |
| `_replay_from_opening_request` | `era::Opening::{take, end}` | Rust holds the frames in a vector and hands them over when the era is known. |
| `_has_modern_envelope` | `envelope::has_envelope`, `era::Era::opened_by` | The key alone decides. `initialize` never opens the new era. |
| `_initialize_after_modern_data` | `envelope::initialize_refusal_data` | `requested` only when the version is a string. |
| `_serve_legacy_stream`, its `on_request` | `rpc::Server::request` (the first lines) | `-32600` before the rate limit and the statistics. |
| `_serve_modern_stream`, its `on_request` and `on_notify` | `rpc/era.rs`: `Server::modern_request`, and `Server::notification(Era::Modern, ..)` | |
| `_NoServerRequestsDispatchContext` | `ModernPeer::client_roots` | Empty. The era has no request from the server. |
| `serve_one`, `Connection.from_envelope` | `Server::modern_request`, `ModernPeer` | No connection object. The log level and the token come from the parsed params. |
| `modern_error_data`, `raise_exceptions` | dropped | See Not ported. |
| `serve_loop`, `serve_connection`, `modern_on_request` | no counterpart | The loop of the handshake era alone, and the in-process and HTTP entries. This server uses none of them. |

## `mcp/shared/inbound.py` and `mcp/shared/dispatcher.py`

| Python | Rust | Notes |
| --- | --- | --- |
| `classify_inbound_request`, `InboundLadderRejection` | `envelope::{ladder, Rejection}` | `Rejection::{code, message, data}` give the error. |
| `PROTOCOL_VERSION_META_KEY`, `CLIENT_INFO_META_KEY`, `CLIENT_CAPABILITIES_META_KEY` | `envelope::{PROTOCOL_VERSION_KEY, CLIENT_INFO_KEY, CAPABILITIES_KEY}` | |
| the log level and server info keys, `SUBSCRIPTION_ID_META_KEY` | `envelope::{LOG_LEVEL_KEY, SERVER_INFO_KEY, SUBSCRIPTION_ID_KEY}` | |
| `UNSUPPORTED_PROTOCOL_VERSION`, `INVALID_REQUEST`, `INVALID_PARAMS` | `envelope::{CODE_UNSUPPORTED_VERSION, CODE_INVALID_REQUEST, CODE_INVALID_PARAMS}` | |
| `coerce_request_id`, `as_request_id` | `rpc::same_request`, `rpc::python_int` | Plain digits only. See Not ported. |
| `cancelled_request_id_from_params`, the intercept of `notifications/cancelled` | `Server::notification`, `Server::cancel` | |
| `_in_flight` | `Server::inflight`, `track`, `untrack`, `cancel` | A list of ids and cancel handles. See Not ported. |

## `mcp/server/lowlevel/server.py`, `request_state.py` and the types of 2026-07-28

| Python | Rust | Notes |
| --- | --- | --- |
| `Server._handle_discover` and the result of `server/discover` | `shape::discover` | `supportedVersions`, `capabilities` with `extensions`, `instructions`, `ttlMs`, `cacheScope`, `resultType`. The icons and the instructions are the data of `initialize`. |
| the handlers of `tools/list`, `resources/list`, `resources/templates/list`, `prompts/list` | `shape::{tools_list, resources_list, templates_list, prompts_list}` | `ttlMs` 0 and `cacheScope` `private`. |
| the entry of the tool in `tools/list` | `shape::tool_entry` | The handshake entry with the keys of `inputSchema` in the other order of Python's second build. |
| the result of `resources/read` | `shape::read` | |
| the result of `tools/call` | `shape::call` | |
| the server info under `_meta` | `shape::stamp` | |
| `SubscriptionsAcknowledgedNotification` | `shape::acknowledgement` | |
| the wire models of the methods, the monolith models, the pydantic errors | `params::{check, Checked, Parsed}`, `schema::{Schema, Model, Field, validate}`, `pyerror` | The vector replays the checks. `Checked::Ok` is boxed. |
| the refusal in `request_state.py` | `Checked::State`, `RpcError::stale_state` | Any `requestState` that is not null. The server mints none. |
| `_honored_subset` | `params::Filter::honored` | |
| `ListenHandler.__call__` | `Server::listen`, `era::Streams` | The limit of 1024 and the acknowledgement. |
| `NotifyOnlyOutbound`, the info logs of a call | `ModernPeer::{log_info, progress}` | The stream of notifications of a call. |

## Not ported

Each branch is a place where the Python era logic does something that the Rust server does not.

| Python branch | Why |
| --- | --- |
| The bus of `subscriptions/listen`: `SubscriptionBus`, `InMemorySubscriptionBus`, `deliver`, `event_matches`, `event_to_notification`, `max_buffered_events`, `ListenHandler.close` | Nothing in this server publishes an event. A stream carries its acknowledgement and ends with a cancel or the end of the input. The bounds of the backlog have nothing to bound. |
| `modern_error_data` and `raise_exceptions`: an exception that no code maps becomes `-32603 "Internal server error"`, or is raised | A handler of this server cannot raise. A tool failure is a typed value. A panic of a task is a bug, not a case. |
| `coerce_request_id` for digits of other scripts and for ids beyond 64 bits | `python_int` reads ASCII digits, a sign, white space and single underscores. Python's `int` also reads every Unicode decimal digit, so `"٧"` names the request `7`, and it has no size limit. No client sends such an id. |
| `_in_flight[coerce_request_id(id)] = ...` replaces an entry with the same coerced id | Rust keeps both entries, and a cancel ends both. A client that reuses an id is wrong in both servers. |
| The cancel of `resources/read` | The read of `aiia://server/info` is not in the table of requests in flight, in both eras. It ends by itself. |
| Surface validation for versions after 2026-07-28 | The SDK serves one version of the new era. `supportedVersions` holds one entry. |
| `Connection.from_envelope` keeps the client info and the client capabilities for the handler | The tool reads neither. The models check them, and `params::check` reports the same errors. |

## Behavior worth knowing

The scenarios record each one.

- A first request with a bad envelope still opens the new era. A client that sends `"io.modelcontextprotocol/protocolVersion": "2025-11-25"` gets `-32022` and stays on a connection of the new era.
- `ping`, `logging/setLevel`, resource subscriptions and completion do not exist in the new era. They answer `-32601` after the checks of their params.
- The envelope failures and the `initialize` refusal come before the middleware. A client can send them without limit, and they leave no trace in the statistics.
- A validation failure, an unknown method, a bad `requestState` and an unknown tool cost a token and show in the statistics. Twenty such requests in one burst starve the next ones.
- The log level belongs to one request. `info` and `debug` let the info logs of a call through. A level of `notice` or above, and no level, stop them.
- Notifications before the first request are not lost. Eight of them are replayed to the era that the request picks. A `notifications/initialized` among them opens the gate of the handshake.

## Open

- A call that the client cancels in the line right behind it still sends the log "Created interactive feedback task" in Rust. Python cancels the handler at its first await and never sends it. `FeedbackService::run` in `mcp/feedback.rs` sends that log before it first looks at the cancel. The difference is the same in both eras, and on a multi-thread runtime it is a race. The scenarios `mcp_call_cancel_at_once` and `mcp_modern_call_cancel_at_once` run with the logs off, so they pin the cancel and not this log.
- The scenario `mcp_modern_call_cancel_at_once` passed against a mutant that put the call in the table inside its own task. It sees a call that the cancel missed only when the task of the call runs before the next line is read. The two tests `a_cancel_in_the_next_line_finds_the_call_of_the_*_era` in `tests/mcp_server.rs` fix that order, and both failed with the mutant.

## Tests and vectors

| What | Where | What it holds |
| --- | --- | --- |
| Scenarios | `contract/mcp/mcp_modern_*.json` and `contract/mcp/golden/` | 30 scripts that the Python server ran: discover, lists, resources, prompts, log level, six call paths, a cancel in the next line and a cancel by a text id, subscriptions, notifications, removed methods, meta and tool errors, dotted keys, error statistics, rate limit, unsupported version, five first-frames cases and two mixed-era cases. `mcp_modern_call_progress` is slow and needs `--slow`. The handshake era has the same two cancel cases as `mcp_call_cancel_at_once` and `mcp_call_cancel_text_id`. |
| Vector | `contract/vectors/mcp_modern_params.json.gz`, `tests/vectors_mcp_modern_params.rs` | the checks of the params of each method |
| Unit tests | `modern/era.rs`, `modern/envelope.rs`, `modern/shape.rs`, `rpc/era.rs`, `rpc.rs`, `tests/mcp_server.rs` | the table of openings, the ladder, the shapes, the log gate of the peer, the limit of streams, the refusals, the correlation of ids, and a call that a cancel in the next line must find in both eras |
| Real clients | `tests/mcp_real_client.rs`, `tools/golden/mcp_client_check.py` | the `rmcp` client and the official Python client in auto mode discover the era and finish a tool call. See `api/mcp.md`. |

The scenarios `mcp_modern_meta_errors` and `mcp_modern_tool_errors` hold `sleep` steps that the goldens do not show. Both send more than twenty requests that take a token. At the speed of the Python server and the harness the bucket of the rate limit never ran dry while the goldens were recorded. The Rust server answers faster and drained it, and the later answers became `-32000`. The Python server does the same when it is fed at that speed. A sleep of 2 s refills the bucket and the goldens stay as recorded.

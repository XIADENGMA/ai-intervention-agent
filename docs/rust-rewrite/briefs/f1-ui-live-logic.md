# Brief F1: page logic for live updates, countdown and task lists

Slice name: `ui-live`. Branch: `rust-rewrite-ui-live`. Read `docs/rust-rewrite/frontend/worker-guide-ui.md` first.

## Goal

Port the pure logic of the live-update, countdown and task-list parts of `multi_task.js` into `aiia-ui-core`, with vectors recorded from the old JavaScript. No DOM, no browser API, no timer: time and events come in as arguments and decisions come out as values. Another worker later wraps these modules in browser services.

## Modules you own (all in `crates/aiia-ui-core/src/`)

| Module | Logic | JavaScript source |
| --- | --- | --- |
| `countdown` | Remaining time from the server offset, the hold at zero, the catch-up after a hidden tab, the typing-hold and extend rules (the gate, the 6 s spacing, the limits), the auto-resubmit decision | `multi_task.js:3284-3507`, constants at `:146-149` |
| `backoff` | Poll and reconnect delays with jitter, the health-check rule | `multi_task.js:839-870`, `:1584-1588`, `:1952-1966` |
| `leader` | The election state machine for the tab that owns the SSE connection (messages, heartbeat, watchdog, takeover) | `multi_task.js:1223-1580` |
| `task_diff` | Which tasks were added, removed or changed between two reads, the tab labels, the new-task summary, the "seen task ids" rule | `multi_task.js:2085-2165`, `:2316-2400`, `:3930-3960` |
| `sse_events` | Parsing the four SSE event types (`task_changed`, `gap_warning`, `config_changed`, `heartbeat`), the reconnect and gap handling decisions, `Last-Event-ID` use | `multi_task.js:1000-1300` |

Check `slices.md` S2, S3 and S4 for the exact ranges and `features.md` F-004, F-008, F-011 to F-013, F-040 to F-042. If a rule you need sits outside these ranges (for example in `app.js`), port it too and say so.

## Types

Use the types of `aiia-types` for tasks and events. Add the missing ones there (`Task`, `TaskStatus`, `TasksResponse`, `TaskDetail`, `ExtendRequest`, `ExtendResult`, `SseEvent`, `ApiError`) following `docs/rust-rewrite/frontend/api-usage.md` and the Rust server's own types in `crates/ai-intervention-agent/src/tasks/`. Keep `aiia-types` free of server-only code. If the same type exists on the server side under another name, do not change the server.

## Tests you must write

1. Recorders for each module under `tools/golden/js/` that load `multi_task.js` (and what it needs) with `loadPageScripts`, with a fake clock, a fake `BroadcastChannel`, a fake `EventSource` and a fake `fetch`. Scripts of events with times in, observable decisions out. Cover the odd cases: a clock that jumps, a tab hidden for a long time, an extend at the limit, two tabs that start at the same time, a message from an older tab, a gap warning, a reconnect storm.
2. Replay tests in `crates/aiia-ui-core/tests/`.
3. Mutation checks, logged in `decisions/ui-live.tsv`.

## Out of scope

Anything that touches the DOM, `fetch`, `EventSource` or `BroadcastChannel` for real (the foundation worker wraps them), the settings dialog, the composer.

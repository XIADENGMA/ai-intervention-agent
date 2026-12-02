# Brief F6: page slice S2, live updates

Slice name: `ui-s2-live`. Branch: `rust-rewrite-ui-s2-live`. Read `docs/rust-rewrite/frontend/slice-guide.md` first. It tells you where you start, how to port, how to test in a browser and what to hand back.

## Goal

Port slice S2 of `docs/rust-rewrite/frontend/slices.md` to Rust, with the same behavior as the old page.

## JavaScript to port

`multi_task.js:337-387`, `:529-614`, `:808-2315`. `app.js:2195-2219`.

## Features

F-040 SSE, F-041 leader election, F-042 polling and health check, the list diff of F-008, the sign-in reload gate, the offline recovery mark, the prompts fetch.

## Rust modules you own

`aiia-ui-web::{sse, channel}` (raw wrappers exist), `aiia-ui::tasks_sync` (the driver that connects `aiia-ui-core::{backoff, leader, task_diff, sse_events}` to the browser and to `AppCtx`).

## Parity sections to pass

B (tasks and tabs, the live parts) and H (offline, install, connection). Rows are in `docs/rust-rewrite/frontend/parity-checklist.md`.

## Notes for this slice

A second tab must elect one leader. Kill the oracle server and bring it back: the page must show the offline states and recover. Check the heartbeat, a gap warning (restart the oracle after many events), `Last-Event-ID` replay, and the polling fallback when `EventSource` is blocked. Merge order: S2 first, then S3, then S4.

## Out of scope

Everything that another slice owns. Use its seam and its test double.

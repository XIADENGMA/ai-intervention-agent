# Brief W16: notification routes, sending

Slice name: `notify-send`. Branch: `rust-rewrite-notify-send`. Read `routes-common.md` too.

## Goal

Port the routes that send notifications: the Bark test, the new-task notification that the MCP process triggers, and the system notification test.

## Routes and Python

`web_ui_routes/notification.py` (read the whole file once; the other half goes to `notify-settings`):

- Helpers `:1-163`.
- `POST /api/test-bark` (`:164-459`).
- `POST /api/notify-new-tasks` (`:459-637`).
- `POST /api/system/notifications/test` (`:1808-2017`).
- Read `api/notify.md` (the notification manager in Rust: `NotificationManager`, providers, the retract ledger, stats) and `api/config.md`. These routes call the manager, so they are thin in Rust if the manager's API fits. When it does not fit, say so in your report. Do not change the notify module yourself.

## Rust modules you own

`crates/ai-intervention-agent/src/web/routes/notify/{bark_test,new_tasks,system_test}.rs` and the helpers that go with them. Name your router function `sending_router`. The `notify-settings` worker adds other modules to `routes/notify/mod.rs`: keep your lines to the module list and your router function.

## Details that need care

- Bark requests go out over HTTP. Tests must not reach the internet: the harness gives you a fake Bark server (write a tiny one in the test crate, or in `aiia-contract` as a scenario helper: a local HTTP listener that records requests and answers by script). Compare the request that Python sends (URL, JSON body, headers) with what Rust sends, for every option combination: record the Python requests with the fake server.
- Timeouts and retry numbers, the error texts for each failure (connection refused, DNS failure, 4xx, 5xx, invalid JSON), what the route returns when notifications are disabled.
- `notify-new-tasks` is called by the MCP process, authenticated by the token wall. Check the body fields and limits.
- The system notification (OS toast) goes through `notify-rust`: put it behind the provider trait of the notify module. Never raise a real toast in a test.

## Tests you must write

Scenarios (`notify_send_*`) with the fake Bark server and with the system provider disabled by config; vectors for any pure helper in `:1-163`; unit tests for request building.

## Out of scope

The settings routes of `notify-settings`, the provider code (done), the MCP side.

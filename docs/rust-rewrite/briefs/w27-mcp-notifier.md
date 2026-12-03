# Brief W27: the notifier of the MCP process

Slice name: `mcp-notifier`. Branch: `rust-rewrite-mcp-notifier`. Read `docs/rust-rewrite/worker-guide.md` first.

## Goal

When the MCP tool creates a task, the MCP process itself pushes a notification: a desktop notification, a sound and a Bark push. When the task ends, it takes the Bark push back. The Rust MCP server has a hook for this, `NewTaskNotifier` (`mcp/notifier.rs`), and a stand-in, `NoNotifier`, that sends nothing. Your slice is the real implementation and its wiring.

## Python to port (read every line)

- `server_feedback.py`: `_new_request_title` (413), `_dispatch_new_task_notification` (420-480), `_retract_bark_push` (482-498), `_wait_for_bark_retractions` (500-516), and each place in `interactive_feedback` and the exit path that calls them (`rg "_dispatch_new_task_notification|_retract_bark_push|_wait_for_bark_retractions|_retract_pushes_at_exit" src/ai_intervention_agent/server_feedback.py`).
- `notification_manager.py`: `refresh_config_from_file`, `send_notification`, `retract_task`, `wait_for_retractions`, and how the module-level `notification_manager` is made and initialized in the MCP process.
- `server_config.py`: `resolve_external_base_url` is ported already in `web/system_host/base_url.rs`. Move it to a neutral place (`crate::urls` or next to `mcp/urls.rs`) only if the MCP code cannot import from `web/` without a cycle; leave a re-export. Do not write a third copy.
- The tests under `tests/` that name these functions. Count them in your report.

## What exists

- `crate::notify`: `NotificationManager` (`notify/manager.rs`: `new`, `with_parts`, `send_notification`, `retract_task`, `wait_for_retractions`, `shutdown`), `SettingsHandle` (`notify/settings.rs`), the providers, `bark_retract`. The application owns the manager. It is not a singleton.
- `mcp/notifier.rs`: the trait `NewTaskNotifier` with `new_task`, `retract` and `wait_for_retractions`, and `NoNotifier`. The doc of the trait says what tests pin (`api/mcp.md`, section on seams, and `tests/mcp_exit_path.rs`: the order and the budgets of the exit path).
- `mcp/server.rs` and `main.rs`: where the stdio server is built with its seams.
- `crates/aiia-contract/src/fake_bark.rs`: a fake Bark server for scenarios. The MCP scenario driver is in `crates/aiia-contract/src/mcp/`.

## Rust modules you own

- `crates/ai-intervention-agent/src/mcp/notifier.rs`: add `ManagerNotifier` (name it as you like) that implements the trait on a `NotificationManager`. Keep `NoNotifier` for tests.
- The construction of the manager in the MCP process: settings from the live configuration (the config manager of the process), the in-flight directory, the clock. Python reads the file again before each send (`refresh_config_from_file`). Find out how `SettingsHandle` follows the config in the Web UI process and do the same here. Do not read the file in a second way.
- The wiring in `main.rs` or `mcp/server.rs`: `serve_stdio` uses `ManagerNotifier` in place of `NoNotifier`. Another worker (`service-client`) changes the line for the Web UI provider in the same place. Keep your change small so that the two merge.
- Scenarios and tests (below).

## Details that need care

- The title is the locale text `notify.newRequestTitle` in the language of `web_ui.language`, with `auto` following the system and a failure giving English. The message is the first 100 characters of the prompt, plus `...` when it is longer. Count characters, not bytes.
- The metadata: `task_id`, `source`, `base_url` (only when it resolves and is not a loopback address, `for_external_use`), and the full prompt under `BARK_FULL_MESSAGE_KEY` when `bark_markdown` is on, cut at `BARK_FULL_MESSAGE_MAX`. Compare the metadata that reaches the fake Bark server, key by key.
- The trigger is `IMMEDIATE`, the types are system, sound and Bark, `skip_unavailable` is true. An immediate send waits for the channels, so the tool calls the notifier off the event loop (see how `feedback.rs` calls the trait).
- `retract(id, None)` hands the work to the Bark channel and returns at once. `retract(id, Some(t))` waits up to `t`. Neither may fail the call. `wait_for_retractions` returns whether all ended.
- The desktop and sound channels must not make noise in a test. The test setting that turns them off is in the manager settings. Use the fake providers of `notify` tests where they exist.

## Tests you must write

1. Unit and vector tests for the pure parts: the title, the cut message, the metadata, with the languages of the catalog and with a prompt of multi-byte characters near the cut. Record from Python where the output is pure (`tools/golden/vectors/`).
2. A test with the real manager and a fake Bark server (`fake_bark.rs`): `new_task` sends one push with the expected fields. `retract` takes it back. The exit path retracts every open task and waits.
3. MCP scenarios in `contract/mcp/` against the Python server and the Rust server: a call with Bark configured to the fake server and `bark_retract` on. Compare the pushes that the fake server saw, and the retractions. If the MCP driver cannot host the fake server, extend it. Name each scenario `mcp_notify_<case>`.
4. `tests/mcp_exit_path.rs` still passes without changes.

## Out of scope

The Web UI side of notifications (`notify-send`, `notify-settings`, done). The Web UI provider (`service-client`). Local images (`local-images`).

## Report

List the Python tests you found and which Rust test covers each. Name every difference between Python and Rust that you could not remove. Write `docs/rust-rewrite/api/mcp-notifier.md` in the form of the other maps.

# Brief W18: the Web UI process, leases and config sync

Slice name: `service-web`. Branch: `rust-rewrite-service-web`. Read `routes-common.md` too.

## Goal

Port the life cycle of the Web UI process: how it starts, which tasks run beside the server, how it learns that no MCP process needs it any more, and how config changes reach the running parts.

## Python to port (read every line)

- `web_ui_lease.py` (`LeaseBook`, `TooManyLeases`, `watch_until_unused`) and `web_ui_routes/lease.py` (`POST /api/lease`, `POST /api/lease/release`).
- `web_ui_config_sync.py` (the callbacks that sync the task timeout, the network security settings, and emit `config_changed` to the event bus).
- From `web_ui.py`: `WebFeedbackUI.__init__` (what it reads from config and from arguments), `_ensure_base_config_runtime_hooks_registered`, `_ensure_task_queue_runtime_hooks_registered`, `run()` (`:1487-1727`: startup, mDNS start and stop, signal handling, the exit-when-unused watcher, the final result), `web_ui.py`'s module-level `web_ui_app`/`main` entry (the CLI of the `web` subcommand), `update_content`. The routes of `web_ui.py` belong to the `misc` worker. The hooks, error handlers and security belong to webcore (done).
- The Rust CLI is in `crates/ai-intervention-agent/src/cli.rs` and `main.rs`. The `web` subcommand has to run the same startup as `python -m ai_intervention_agent.web_ui` (read how the Python service manager spawns it: `service_manager.py:1221-1270`, `_start_web_service_locked`). Read `api/mdns.md` and `api/config.md`, `api/tasks.md`.

## Rust modules you own

`crates/ai-intervention-agent/src/web/lease.rs`, `web/routes/lease.rs`, `web/config_sync.rs`, `web/run.rs` (startup and shutdown of the Web UI process, wiring of the task queue, notifier, mDNS publisher, cleanup tasks, signal handling), and the `web` flow in `main.rs`. You may add fields to `AppState` (leases, the mDNS handle) with one constructor line each.

## Details that need care

- The lease protocol: the lease ids, the ttl, how many leases at most, what renew and release return, how `watch_until_unused` decides (grace period, check period, first-lease rule), and the process exit path. Time through the clock.
- The order of startup and shutdown: what is created first, what is stopped last, what is persisted on exit (the task snapshot, the notification inflight store, Bark retraction on exit).
- Hot reload: which config keys apply live to which part, and what each callback logs.
- The state of ports: how the process binds (address reuse, port in use error text), what it prints at start (the page parses nothing, but users read the log), the exit codes.

## Tests you must write

Vectors for `LeaseBook` as a state machine driven by a script of (time, call) steps. Scenarios (`service_web_*`) for the lease routes, including a scenario with `--exit-when-unused` (the harness must see the process exit: add a step kind `expect_exit` with a timeout if missing). A test that starts the Rust Web UI process through the real binary, makes a task through HTTP, stops it with SIGTERM, starts it again and finds the task (persistence). A test of the config-changed event after a file change (needs the `sse` slice for the real stream: use the bus API through a unit test until it merges).

## Out of scope

The MCP-side service manager (`service-client` worker), the routes of `misc`, packaging.

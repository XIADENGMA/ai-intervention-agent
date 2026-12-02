# Brief W19: the MCP side of the service manager

Slice name: `service-client`. Branch: `rust-rewrite-service-client`. Read `routes-common.md` too (only for the style).

## Goal

Port `service_manager.py`: the code in the MCP process that finds the Web UI, starts it when it is not running, replaces an older version of it, keeps a lease on it, and talks to it over HTTP. The MCP worker (`mcp/`) built its tool with a small trait for this and a read-only implementation (`AttachOnly`). Your slice is the real implementation.

## Python to port (read every line)

- `service_manager.py` in full: the HTTP clients and their caches (`get_async_client`, `get_sync_client`, cache invalidation on config change), `is_web_service_running`, version checks and the replacement of an older Web UI (`_warn_if_other_version`, `_release_numbers`, `_is_older_than_this_process`, `_no_task_is_open`, `_replace_older_web_ui`, `_is_this_web_ui`), `health_check_service`, the pre-shutdown hooks, `keep_web_ui_lease` and `release_web_ui_lease`, `ServiceManager`, `get_web_ui_config`, the child environment and log path, the detached spawn, port availability, the start lock (`_start_lock_file`, `_try_lock`, `_take_file_lock`, `_one_mcp_process_starts_the_web_ui`), `start_web_service`, `update_web_content`, `ensure_web_ui_running`, `cleanup_http_clients`.
- `web_ui_lease_keeper.py` (`LeaseKeeper`: the thread that renews the lease every 10 s).
- `process_meta.py` (ported by the MCP worker as `crate::process_meta`; reuse it).
- The tests under `tests/` that name these modules.
- The trait and the types in `crates/ai-intervention-agent/src/mcp/` (the Web UI locator, `web_client.rs`) and `docs/rust-rewrite/api/mcp.md`, `api/config.md`.

## Rust modules you own

`crates/ai-intervention-agent/src/service/` (`manager.rs`, `spawn.rs`, `start_lock.rs`, `version.rs`, `keeper.rs`, `client.rs`). Wire your implementation into the MCP flow in `main.rs` in place of `AttachOnly` (keep `AttachOnly` for tests and for `--attach-only` use if the MCP worker offered such a flag).

## Details that need care

- The spawn: the same binary with the `web` subcommand, detached from the parent (new session on Unix, `CREATE_NEW_PROCESS_GROUP | DETACHED_PROCESS` on Windows), with the child environment and the log file, stdout and stderr redirected as Python does. Do not launch a real Web UI from a unit test without a temporary data directory and a free port.
- The start lock is a file lock shared by many MCP processes (one per IDE window). Use `flock` on Unix and `LockFileEx` on Windows through a small dependency or `libc`/`windows-sys` (keep the number of new dependencies low and log the choice). Prove with a test that spawns several processes that try at once, and that only one starts the Web UI.
- Version replacement: the rule for "older than this process", the "no task is open" check, the release call, and the wait for the old process to exit.
- Timeouts, retries and the health cache. Time through the clock.

## Tests you must write

Vectors for the pure helpers (`_release_numbers`, version comparison, `_coerce_env_*`, env construction, log path choice, `_detached_spawn_kwargs` as a platform table). Integration tests with the real Rust binary: start when absent, attach when present, replace an older fake Web UI (a tiny fake server that reports an old version and accepts a release), a race of several MCP processes, lease renewal and release, survival of the Web UI after the MCP process ends while another lease is alive. If the Python side can be the other party (an older Python Web UI as the process to replace), add one test with it.

## Out of scope

The Web UI side (`service-web` worker), the routes.

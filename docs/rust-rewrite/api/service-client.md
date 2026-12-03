# API map: service-client

Slice `service-client`, branch `rust-rewrite-service-client`. The Rust code is in `crates/ai-intervention-agent/src/service/` (`manager.rs`, `spawn.rs`, `start_lock.rs`, `version.rs`, `keeper.rs`, `client.rs`). Paths below start at `ai_intervention_agent::service` unless they say otherwise. The errors that the manager raises are in `service/error.rs`.

Each table lists every module-level name of a Python file, and every method of its classes, with the Rust counterpart or "dropped" and the reason. A name that starts with an underscore is private in Python. Its Rust counterpart is private too unless the table says otherwise.

How to read the Rust side:

- There is no global. `ManagedWebUi` is one provider that an MCP process owns. It holds the registry of the processes that it started, the in-process start gate, the memory of replacements and one `LeaseKeeper`. Two providers in one process behave as two MCP processes, which the tests use.
- `ManagedWebUi` implements `mcp::webui::WebUiProvider`. `ensure_running` is `ensure_web_ui_running`, `release_lease` is `release_web_ui_lease`, and `cleanup` is the part of `ServiceManager.cleanup_all` that the exit paths call.
- Every operating system call goes through two traits in `spawn.rs`: `Spawner` (`Popen`) and `ChildProcess` (`poll`, `terminate`, `kill`). `OsSpawner` is the real one. The tests use a fake that starts a Web UI in a thread.
- Every wait is a field of `manager::Timing`. The defaults are the numbers of the Python code. Time of day comes from a `Clock`.
- The Web UI that the manager starts is this binary with the `web` subcommand. `WebUiCommand` holds the program and the arguments before the flags, so a test can start the Python Web UI instead.
- Log lines use the targets `ai_intervention_agent::service_manager` (Python `logger` of `service_manager`) and `ai_intervention_agent::web_ui_lease_keeper`. The text of each line is the Python text.

## `service_manager.py`

| Python | Rust | Notes |
| --- | --- | --- |
| `logger` | `tracing` macros with the target of `MANAGER_LOGGER` | `pub(crate)` constant in `service/mod.rs`. |
| `NOTIFICATION_AVAILABLE`, `_notification_initialized`, `_notification_manager_singleton`, `_initialize_notification_system_fn`, `_ensure_notification_system_loaded` | dropped | The notifier belongs to `FeedbackService` (`mcp::notifier::NewTaskNotifier`). The manager has no notification code. |
| `_async_client`, `_async_client_loop`, `_sync_client`, `_http_client_lock`, `get_async_client`, `get_sync_client`, `create_http_session`, `_close_async_client_best_effort`, `cleanup_http_clients` | dropped | `mcp::web_client::WebClient` is a value that the provider owns. `reqwest` pools its connections and closes them when the value drops. There is no loop to bind a client to. |
| `_config_cache`, `_config_cache_lock`, `_config_cache_generation`, `_config_callbacks_registered`, `_config_callbacks_lock`, `_invalidate_runtime_caches_on_config_change`, `reset_config_cache_for_testing`, `_ensure_config_change_callbacks_registered`, `invalidate_web_ui_config_cache` | dropped | `ConfigHandle::snapshot` is read on every call, so a change of the file is seen at the next call and there is nothing to invalidate. |
| `get_web_ui_config` | `Inner::load` (private) with `mcp::settings::WebUiSettings::from_config` | Reads the snapshot and the `AI_INTERVENTION_AGENT_WEB_UI_*` variables, and builds the `Target`. |
| `_web_service_start_lock` | `Inner::start_gate` | A tokio mutex. |
| `_ENV_WEB_UI_HOST`, `_ENV_WEB_UI_PORT`, `_ENV_WEB_UI_LANGUAGE` | `config::env::ENV_WEB_UI_HOST`, `ENV_WEB_UI_PORT`, `ENV_WEB_UI_LANGUAGE` | Reused. |
| `_coerce_env_str`, `_coerce_env_int` | `config::env::coerce_env_str`, `coerce_env_int` | Reused. The config slice recorded its vectors from these two functions (`tools/golden/vectors/config_misc.py`, replayed by `tests/vectors_config_misc.rs`). |
| `is_web_service_running` | `client::is_web_service_running` | Takes the timeout. `client::PORT_CHECK_TIMEOUT` is the 2 seconds of `ensure_web_ui_running`. |
| `_HEALTH_NOTES_SEEN`, `_HEALTH_NOTES_LOCK`, `_note_health_once`, `reset_web_ui_check_memory_for_testing` | `version::HealthNotes` with `warn_once` and `forget` | One memory for each provider, not one for the process. |
| `_UNKNOWN_VERSIONS` | `version::UNKNOWN_VERSIONS` | |
| `_own_version` | `version::own_version` | The version of the crate. Python reads the metadata of the installed package. |
| `_body_preview` | `client::body_preview` | |
| `_warn_if_other_version` | `client::Checks::warn_if_other_version`, `version::HealthNotes::warn_if_other_version`, `version::other_version_note` | The text is built by `other_version_note`. The memory decides whether it is logged. |
| `_REPLACE_ATTEMPTED`, `_REPLACE_LOCK` | `Inner::replacements` | One async mutex around the set of addresses that were tried. |
| `_REPLACE_EXIT_WAIT_SECONDS` | `version::REPLACE_EXIT_WAIT_SECONDS` | Also `Timing::replace_exit_wait`. |
| `_REPLACE_BUSY`, `_REPLACE_OFF` | `version::REPLACE_BUSY`, `version::REPLACE_OFF` | `version::DEFAULT_KEPT` is the text that Python builds for any other case. |
| `_SWITCH_OFF_WORDS`, `_switch_is_on` | dropped | The loader of the config file turns the value into a bool before the manager sees it (`config::sections::validate_section`). Checked against Python for `"off"`, `"no"`, `0`, `1`, `"false"`, `"disabled"`, `false` and `"x"`: same result. See the quirks below. |
| `_release_numbers` | `version::release_numbers`, `version::release_of`, `version::Release`, `version::ReleaseError` | `ReleaseError(n)` is the `int()` error that a run of `n` digits raises above the limit of 4300. |
| `_is_older_than_this_process` | `version::is_older_than` | |
| `_reported_version` | `client::reported_version` | |
| `_no_task_is_open` | `client::Checks::no_task_is_open`, `client::no_task_in` | `None` is "could not tell". |
| `_web_ui_now` | `client::Checks::web_ui_now` with `client::WebUiNow` | |
| `_replace_older_web_ui` | `Inner::replace_older_web_ui` with `manager::Replacement` | Private. `Replacement` is public because the tests name it. |
| `_is_this_web_ui` | `client::Checks::is_this_web_ui`, `mcp::webui::is_this_web_ui` | The second one reads the reply, the first adds the version warning. |
| `health_check_service` | `client::Checks::health_check_service` | |
| `_pre_shutdown_hooks`, `register_pre_shutdown_hook`, `unregister_pre_shutdown_hook` | dropped | `FeedbackService::shutdown` closes the open tasks and takes back the pushes, then releases the lease. |
| `_lease_keeper` | `manager::Parts::lease` | One `LeaseKeeper` for each provider. |
| `keep_web_ui_lease` | `keeper::LeaseKeeper::keep` | |
| `release_web_ui_lease` | `keeper::LeaseKeeper::release`, `ManagedWebUi::release_lease` | The provider also remembers the answer for `cleanup`. |
| `_others_still_use_web_ui` | `client::others_still_use_web_ui` | |
| `ServiceManager` | `manager::ManagedWebUi` | No singleton. |
| `ServiceManager._instance`, `_lock`, `__new__`, `__init__` | `ManagedWebUi::new(Parts)`, `ManagedWebUi::for_this_binary` | `Parts` holds every dependency. `for_this_binary` is what the MCP server calls. |
| `ServiceManager._register_cleanup`, `_signal_handler` | dropped | The exit paths in `mcp/server.rs` do the work. Python's SIGTERM handler closes tasks and releases the lease. EOF and SIGINT also clean up the processes. |
| `ServiceManager.register_process` | `Inner::register_process` | Private. |
| `ServiceManager.unregister_process` | `Inner::unregister_process` | Private. |
| `ServiceManager.forget_process` | `ManagedWebUi::forget_process` | No signal and no wait. |
| `ServiceManager.get_process` | dropped | The registry holds a `ChildProcess`, which only the manager uses. |
| `ServiceManager.is_process_running` | `ManagedWebUi::is_process_running` | |
| `ServiceManager.terminate_process` | `ManagedWebUi::terminate_process` | |
| `ServiceManager._graceful_shutdown`, `_force_shutdown` | `Inner::graceful_shutdown`, `Inner::force_shutdown` | Private. |
| `ServiceManager._cleanup_process_resources` | `Inner::release_resources` | Private. A `ChildProcess` closes its handles when it drops. |
| `ServiceManager._wait_for_port_release` | `Inner::wait_for_port_release` | Private. |
| `ServiceManager.cleanup_all` | `ManagedWebUi::cleanup_all(lease_answer)`, `WebUiProvider::cleanup` | `cleanup` uses the answer that `release_lease` remembered. |
| `ServiceManager.get_status` | `ManagedWebUi::status` with `manager::ProcessStatus` | A list, not a dict. |
| `_web_ui_child_env` | `spawn::child_env`, `spawn::CHILD_ENCODING` | |
| `_get_web_ui_log_path` | `spawn::web_ui_log_path`, `spawn::open_log`, `spawn::LOG_DIR_NAME`, `LOG_FILE_NAME`, `LOG_LIMIT_BYTES` | `logs/` is beside the config file. Python puts it in the package directory. |
| `_detached_spawn_kwargs` | `spawn::Detach`, `spawn::detach_for`, `Detach::current`, `spawn::CREATE_NEW_PROCESS_GROUP`, `DETACHED_PROCESS` | A platform table. See the differences below. |
| `_is_port_available` | `spawn::is_port_available` | |
| `_START_LOCK_WAIT_SECONDS` | `start_lock::WAIT`, `start_lock::POLL`, `start_lock::LockTiming` | |
| `_start_lock_file` | `start_lock::lock_path` | |
| `_try_lock`, `_take_file_lock` | `start_lock::take`, `start_lock::LockError` | |
| `_release_file_lock` | `Drop` of `start_lock::StartLock` | |
| `_one_mcp_process_starts_the_web_ui` | `start_lock::one_mcp_process_starts` | |
| `start_web_service` | `Inner::start_web_service` | Private. Takes the in-process gate, then the file lock. |
| `_start_web_service_locked` | `Inner::start_web_service_locked`, `Inner::spawn_failed`, `Inner::wait_for_web_ui` | Private. Also `spawn::WebUiCommand`, `Launch`, `Spawner`, `ChildProcess`, `OsSpawner`. |
| `update_web_content` | `client::update_web_content`, `client::transport_failure` | |
| `ensure_web_ui_running` | `WebUiProvider::ensure_running` of `ManagedWebUi`, `Inner::ensure`, `Inner::attach` | The first half is `attach`. Then the start. The lease is kept in both. |

## `web_ui_lease_keeper.py`

| Python | Rust | Notes |
| --- | --- | --- |
| `__all__` | the `pub` items of `keeper.rs` | |
| `logger` | `tracing` macros with the target of `KEEPER_LOGGER` | |
| `_JOIN_SECONDS` | `RELEASE_JOIN_TIMEOUT` in `keeper.rs` | Private. |
| `_web_ui_client` | `LeaseKeeper::new` makes a `WebClient` with a connect timeout of 500 ms (`LEASE_CONNECT_TIMEOUT`) | Redirects are not followed, as in Python. |
| `_Worker` | `Shared`, `State` and `Worker` in `keeper.rs` | A watch channel stops the task. A notify wakes it. |
| `LeaseKeeper.__init__` | `LeaseKeeper::new(token)`, `LeaseKeeper::with_options(token, renew_every, name)`, `LeaseKeeper::holder` | `TokenSource` is a closure that gives the API token for each request. |
| `LeaseKeeper.keep` | `LeaseKeeper::keep(&Target)` | Pins the address. The first renewal runs at once. |
| `LeaseKeeper.release` | `LeaseKeeper::release` | Returns the answer of the Web UI, or `None`. |
| `LeaseKeeper.abandon` | `LeaseKeeper::abandon` | Stops the renewals and says nothing to the Web UI. |
| `LeaseKeeper._run` | `run_renewals` | Private. |
| `LeaseKeeper._renew` | `renew` | Private. |
| `LeaseKeeper._release_at` | private code in `LeaseKeeper::release` | |
| (the keeper of `mcp/webui.rs`) | moved to `service/keeper.rs` | The MCP worker had a first version of the keeper in `mcp/webui.rs`. It is gone from there. |

## `exceptions.py` (the four classes that the manager raises)

| Python | Rust | Notes |
| --- | --- | --- |
| `ServiceConnectionError`, `ServiceUnavailableError`, `ServiceTimeoutError`, `ValidationError` | `error::ServiceError` with `error::ErrorKind::{Connection, Unavailable, Timeout, Validation}` | `ServiceError::connection`, `unavailable`, `timeout` and `validation` take the code and the message. `class_name()` gives the Python class. |

## `process_meta.py`

Neither Python file calls it. `crate::process_meta` stays as the MCP worker made it. The version that the manager compares is `version::own_version`.

## The MCP server

| Rust | What it does |
| --- | --- |
| `mcp::server::WebUiMode::{AttachOnly, Managed}` | `Managed` is what the binary uses. `AttachOnly` stays for tests and for a caller that must not start a process. |
| `mcp::server::serve_stdio_in(mode, config, env, ring, input, output, stop)` | `serve_stdio` with the mode named. `serve_stdio` keeps its signature and uses `AttachOnly`. |
| `mcp::server::run_stdio` | Runs `Managed`. After the input ends, and after SIGINT, it calls `WebUiProvider::cleanup`. After SIGTERM it does not. |
| `mcp::webui::WebUiProvider::cleanup` | New method with an empty default. `AttachOnly` has nothing to clean. |
| `mcp::webui::target_for` | The `Target` of a `WebUiSettings`. Shared by both providers. |

## What the tests hold

| File | What it proves |
| --- | --- |
| `contract/vectors/service_version.json.gz`, `service_client.json.gz`, `service_spawn.json` | The pure helpers against the Python functions: release numbers, version order, notes, health reading, the child environment, the log path, the platform table of `_detached_spawn_kwargs`, the port probe. |
| `tests/service_start_lock.rs` | A second process holds the lock. This process cannot take it, waits, and takes it as soon as the other one dies, even by SIGKILL. The log lines of the wait. |
| `tests/service_manager.rs` | 28 cases with fakes: every start failure, the wait loop, the replacement of an older Web UI in each outcome, cleanup with and without another lease. |
| `tests/service_real.rs` | The real binary as the MCP server and as the Web UI: start, attach, four servers at once, replacement of a fake 0.0.1, renewal and release of the lease, and a Web UI that outlives a server that ends while another lease lives. |
| `tests/service_python_peer.rs` | The Python Web UI as the other party: two servers on one Web UI, the end by itself under `--exit-when-unused`, replacement of an older one, an older one with a task kept. |
| contract scenario `mcp_call_web_ui_dies` | Passes with the manager. It left `contract/mcp/pending.txt`. |

## Differences that were accepted

- JSON bodies go through `serde_json`. `NaN`, `Infinity` and integers over 64 bits are invalid, and a lone surrogate becomes U+FFFD (decision D1).
- The text of a request failure other than a refused connection or a timeout is the one of `reqwest`, not `httpx`.
- A Unix child is detached with `process_group(0)`, not `setsid`. The workspace denies `unsafe`, and `setsid` needs `pre_exec`. Windows gets `CREATE_NEW_PROCESS_GROUP | DETACHED_PROCESS` as the brief says. Python passes no flag there.
- The child inherits the descriptors that the parent opened without `CLOEXEC`. Python closes them.
- The `int()` error for a run of more than 4300 digits keeps its Python text.
- The log line of a start with a missing program says "Web UI 的可执行文件或脚本未找到". It does not name an interpreter.
- A failed name lookup in the port probe has the text of `std`, with no errno.
- `std` binds with `SO_REUSEADDR` on Unix only. The probe is the same on Windows as in Python.
- Python raises `OverflowError` in `_is_port_available` for port 70000. The port is validated earlier, so the Rust probe never sees it.
- `ensure_running` runs as a detached task. A caller that is cancelled half way does not leave a Web UI without a lease. Python would skip `keep_web_ui_lease` in that case.
- `logs/` and the start lock are beside the config file. Python uses the package directory for the first.

## Quirks that were copied

- A Web UI that started and then exited while another Web UI answers on the port counts as a success. The exited entry stays in the registry until cleanup.
- `_SWITCH_OFF_WORDS` lists `disabled`, but the config loader treats `"disabled"` as no switch at all. The value stays on, as in Python.
- A start lock that cannot be taken in 20 seconds does not stop the start. The manager goes on without it.
- A Web UI without a lease route (an older release) makes the keeper log that it will not end by itself. The manager then ends the process that it started. The Rust Web UI has the routes, and a release that leaves no lease makes it end by itself.

## Not done here

Nothing is left. The Rust Web UI process takes tasks, keeps leases, answers `/api/close` and honours `--exit-when-unused` (slices tasks-write and service-web). The scenario `mcp_call_web_ui_absent` passes. The leases are proven against the Python Web UI in `tests/service_python_peer.rs` and against the Rust one in `tests/service_real.rs` and in the replacement test of `tests/service_python_peer.rs`.

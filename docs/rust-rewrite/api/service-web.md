# Service web slice: API map

This page maps the life of the Python Web UI process to its Rust port: how it starts and stops, the leases that keep it alive, the hot reload of the config and the single task of a Web UI that a person started by hand. The workers who call this code start here.

- Python: `web_ui_lease.py`, `web_ui_routes/lease.py`, `web_ui_config_sync.py`, `remote_environment.py`, and from `web_ui.py` the constructor fields, `update_content`, `run`, `web_feedback_ui` and the `__main__` block.
- Rust: `ai_intervention_agent::web` in `crates/ai-intervention-agent/src/web/`, and the `web` flow of `main.rs` and `cli.rs`. Paths below start at `web` unless they say otherwise.
- Out of scope: the MCP-side service manager that spawns this process, the `misc` routes, mDNS itself (`service::mdns`), packaging.

## How to read the Rust side

- `python -m ai_intervention_agent.web_ui ...` is `ai-intervention-agent web ...`. `main.rs` parses the flags with `cli::WebArgs` and hands them to `web::run::run(&WebArgs) -> i32`. The return value is the exit status.
- The process starts in this order. Logging. The config with its watcher. The WebAssembly page choice. The listener, so that a port in use ends the process before it touches any file. The clock, the task queue (which restores `tasks-<port>.json`), the notifier and the cleanup task. The state. The callback of the `config_changed` event. The banner. mDNS. The lease monitor. The signal handlers. The ready lines. The server.
- It stops in this order. The lease monitor, mDNS, the answer (the output file, or the summary on the terminal), the notifier with a grace of 1.5 s, the config with its watcher, the queue cleanup. The last three are what the `atexit` hooks of Python do.
- Nothing is saved at exit. The queue writes its snapshot at every change, and the notifier writes its in-flight file when a send starts and ends.
- The snapshot and the in-flight file sit beside the config file (`run::data_dir`). Python keeps them beside its code. A binary has no such directory.
- Python binds its port last, inside `app.run`. Rust binds first. The lines it prints are the same when the port is free.
- Time comes from a `Clock`. The queue, the notifier, the state and the lease book read one clock.
- A Python log line becomes a `tracing` event with the same text and level. A test reads them through a `tracing` layer.
- A name that starts with an underscore in Python is private in Rust unless the table gives a path.
- A constructor (`__init__`) is part of the row of its class.

## Hot reload

The manager of the config runs its callbacks in the order they were registered, after a change of the file or of a request. A handle without a manager has no file. It runs the callbacks that were put on it with `ConfigHandle::register_local_change_callback` inside the change, after its snapshot took the new config. `config_sync` registers two callbacks, each once, on the manager or on the handle, whichever the config has:

1. `ChangedEvent::emit`: one `config_changed` event on the bus, with a leading-edge debounce of 0.25 s. `config_sync::ensure_base_config_runtime_hooks(&AppState)` registers it. Python does that on the first request that passes the access list. `run::run` does it when the process starts. A page cannot listen before its first request, so nobody can tell the difference.
2. `TimeoutSync::apply`: the new default countdown goes to the unanswered tasks that took the default, and to the single task unless a caller chose its countdown. `config_sync::ensure_task_queue_runtime_hooks(&AppState)` registers it, and `GET /api/config` calls that on each request, as Python does. The first call registers the callback, notes the default of the moment as its baseline and moves no task.

`AppState::hooks` holds the two flags as `std::sync::Once`, so a request that comes while the first one registers waits for it. The countdown callback holds the config handle only weakly, because the manager holds the callback and the handle holds the manager.

A third callback of Python, `_sync_network_security_from_config`, has no counterpart: `AppState::access_policy` builds the access list again when the config snapshot is another one.

| Key in `[feedback]` | Part | What it logs |
| --- | --- | --- |
| `frontend_countdown`, or the older `auto_resubmit_timeout` | the queue (`update_auto_resubmit_timeout_for_all`), the single task | INFO `配置变更：已将 {n} 个未完成任务的 auto_resubmit_timeout 同步为 {s} 秒`, only when `n > 0` |
| any key | the event bus | DEBUG `config_changed 事件已通过 SSE 总线广播`, or `config_changed 事件被 debounce 抑制（距上次 emit {ms} ms < 250 ms 窗口）` |

The countdown goes to the tasks only when it differs from the one applied last. The baseline is noted at registration, so a change of another key leaves the tasks alone. A change before the first `GET /api/config` is never applied to the tasks, as in Python.

## Joined copies

The merge of `service-web` with `rust-rewrite` found two copies of each item below. Each lives in one place now, and every caller uses it. The tests of both copies moved with it.

| Item | The one copy | The copy that went |
| --- | --- | --- |
| The single task | `single_task::SingleTaskState` (the fields) and `SingleTask` (the lock). `Seed`, `empty_result`, `SingleTask::result_or_empty` and `update_content` are there too. `AppState::single_task: Arc<SingleTask>` is the only field. | `Single` and `Shared::single` of this slice. The routes of the misc slice and `run::run` read `single_task`. |
| The hot reload of the countdown | `config_sync::TimeoutSync`, `ensure_task_queue_runtime_hooks` | `single_task::ensure_task_queue_runtime_hooks`, `sync_existing_tasks_timeout` and the fields `hook_registered` and `last_applied` of the misc slice. `GET /api/config` calls `config_sync`. |
| The default countdown | `config_sync::default_auto_resubmit_timeout(&ConfigHandle)`. A handle without a manager calls `countdown::default_auto_resubmit_timeout(&Config)`. A handle with a manager reads the table of the manager through `default_timeout_of`. All three end in `validate_auto_resubmit_timeout`. | The handle version gave the raw value of a snapshot when the handle had no manager, so 4 stayed 4 and 9000 stayed 9000. It holds them inside the limits now. |
| `int(value)` of a JSON value | `countdown::int_from_value`, which also refuses a text of more than 4300 digits as `int()` does | `config_sync::python_int`, which took such a text. |
| The default of `--auto-resubmit-timeout` | `constants::AUTO_RESUBMIT_TIMEOUT_DEFAULT` | A second constant in `cli.rs`. |
| The config of the first binary | The manager, opened by `LiveConfig::open` in `run::run` | `web/settings.rs` (a reader of a few sections), `AppState::new` and the environment fallback in `config_file_text`. `rg` finds no caller of any of them. |

## `web_ui_lease.py`

| Python | Rust | Notes |
| --- | --- | --- |
| `__all__` | dropped | |
| `HOLDER_PATTERN` | `lease::is_holder_name(&str) -> bool` | The `fullmatch` of `[A-Za-z0-9_-]{8,64}`. A name with another character is not a name. The route treats a holder that is not a string as invalid. |
| `MAX_LEASES` | `lease::MAX_LEASES` | 256. |
| `CHECK_INTERVAL_SECONDS` | `lease::CHECK_INTERVAL_SECONDS` | 2.0. |
| `FROZEN_GAP_SECONDS` | `lease::FROZEN_GAP_SECONDS` | 15.0. |
| `TooManyLeases` | `lease::TooManyLeases` | A unit struct. `Display` is `256 leases are alive`. |
| `LeaseBook(ttl=, clock=)` | `lease::LeaseBook::new(Arc<dyn Clock>)`, `LeaseBook::with_ttl(clock, ttl)` | The clock is monotonic, as in Python. The default lifetime is `WEB_UI_LEASE_TTL_SECONDS` (30 s). |
| `LeaseBook.renew(holder) -> int` | `renew(&str) -> Result<usize, TooManyLeases>` | |
| `LeaseBook.release(holder) -> (bool, int)` | `release(&str) -> lease::Release { was_alive, left }` | |
| `LeaseBook.live_count()` | `live_count()` | |
| `LeaseBook.forgive_a_frozen_gap()` | `forgive_a_frozen_gap() -> bool` | |
| `LeaseBook.should_exit(exit_grace=, startup_grace=)` | `should_exit(lease::Graces { exit, startup })` | `Graces::default()` is 10 s and 30 s, the values of `WEB_UI_EXIT_GRACE_SECONDS` and `WEB_UI_STARTUP_GRACE_SECONDS`. |
| `LeaseBook._drop_ended` and the private fields | private `Inner::drop_ended` and fields | |
| `watch_until_unused(book, stop, on_unused, *, interval=)` | `lease::watch_until_unused(&LeaseBook, &mut impl Stop, FnMut() -> bool, f64)` | An async task. `Stop` is the stop flag of `service::mdns`. The closure answers `true` to leave. Python also leaves on `None`, and a Rust closure cannot answer `None`. |
| `WEB_UI_LEASE_TTL_SECONDS`, `WEB_UI_EXIT_GRACE_SECONDS`, `WEB_UI_STARTUP_GRACE_SECONDS` (imported from `runtime_constants.py`) | `constants::*` | Owned by the constants slice. |

## `web_ui_routes/lease.py`

| Python | Rust | Notes |
| --- | --- | --- |
| `logger` | `tracing` macros | |
| `_EXIT_DELAY_SECONDS` | `routes::lease::EXIT_DELAY` | 500 ms, so that the answer reaches the caller. |
| `_LIMIT` | private `routes::lease::LIMIT` | `600 per minute` for each route, through `limiter::limited`. |
| `LeaseRoutesMixin._setup_lease_routes` | `routes::lease::routes() -> Router<AppState>` | `POST /api/lease` and `POST /api/lease/release`. Twelve recorded scenarios `service_web_lease_*` cover the answers, the codes, the cap, the expiry and the exit. |
| `renew_lease`, `release_lease` | private `renew_lease`, `release_lease` | A body that is not a JSON object, a missing holder and a holder that does not look like a name give the answers of Python. |
| `LeaseRoutesMixin._exit_if_unused` | `routes::lease::exit_if_unused(&AppState) -> bool` | Stops the server unless a lease came alive since the decision. |
| `LeaseRoutesMixin._start_lease_monitor`, `_stop_lease_monitor` | `routes::lease::LeaseMonitor::start(&AppState) -> Option<Self>`, `LeaseMonitor::stop(self)` | `None` for a Web UI that was not started with `--exit-when-unused`. `stop` waits for the task. |

## `web_ui_config_sync.py`

| Python | Rust | Notes |
| --- | --- | --- |
| `logger` | `tracing` macros | |
| `_get_default_auto_resubmit_timeout_from_config()` | `config_sync::default_auto_resubmit_timeout(&ConfigHandle) -> i64` | A handle without a manager answers from its snapshot through `countdown::default_auto_resubmit_timeout(&Config)`, held inside the limits. |
| the body of the same function over a `[feedback]` table | `config_sync::default_timeout_of(&Map<String, Value>) -> i64` | Takes `frontend_countdown`, then the older key. A value that is not a number or a text of digits (at most 4300) gives the built-in default. A number is cut like `int()` and held inside the range. |
| `_sync_existing_tasks_timeout_from_config()` | `config_sync::TimeoutSync::apply(&self)` | `TimeoutSync::new(Weak<ConfigHandle>, Arc<TaskQueue>, Arc<SingleTask>)`. |
| `_LAST_APPLIED_AUTO_RESUBMIT_TIMEOUT` | `TimeoutSync::last_applied` | `TimeoutSync::record_baseline` sets it at registration. |
| `_sync_network_security_from_config`, `_ensure_network_security_hot_reload_callback_registered` | dropped | `AppState::access_policy` follows the config. See `webcore.md`. |
| `_ensure_feedback_timeout_hot_reload_callback_registered()` | `config_sync::ensure_task_queue_runtime_hooks(&AppState)` | The countdown callback. Registered once, on the manager or, for a handle without one, on the handle. `GET /api/config` calls it. |
| `_CONFIG_CHANGED_EMIT_DEBOUNCE_S` | `config_sync::CONFIG_CHANGED_EMIT_DEBOUNCE_SECONDS` | 0.25. |
| `_last_emit_monotonic`, `_emit_debounce_lock` | `ChangedEvent::last_emit: Mutex<Option<f64>>` | Python starts at `0.0`. The Rust clock starts at zero with the process, so the start is `None`, which means never. |
| `_emit_config_changed_to_sse_bus()` | `config_sync::ChangedEvent::emit(&self)` | `ChangedEvent::new(EventBus, Arc<dyn Clock>)`. The event is `config_sync::CONFIG_CHANGED` with `reason` and `hint`. |
| `_ensure_config_changed_sse_callback_registered()` | `config_sync::ensure_base_config_runtime_hooks(&AppState)` | The event callback. `run::run` calls it when the process starts. |

## `web_ui.py`

### Module level

| Python | Rust | Notes |
| --- | --- | --- |
| `_FEEDBACK_TIMEOUT_CALLBACK_REGISTERED`, `_FEEDBACK_TIMEOUT_CALLBACK_LOCK`, `_CONFIG_CHANGED_SSE_CALLBACK_REGISTERED`, `_CONFIG_CHANGED_SSE_CALLBACK_LOCK` | `config_sync::Hooks` in `Shared::hooks` | One `Once` for each callback. The two `_NETWORK_SECURITY_*` names are dropped with their callback. |
| `_LAST_APPLIED_AUTO_RESUBMIT_TIMEOUT` | `TimeoutSync::last_applied` | See above. |
| `_CURRENT_WEB_UI_INSTANCE` | dropped | `TimeoutSync` holds the `Arc<SingleTask>` itself. |
| `ensure_bind_without_reverse_dns`, `_server_bind_without_reverse_dns`, `_WERKZEUG_SERVER_BIND` | dropped | Tokio binds without a reverse lookup. See `webcore.md`. |
| `keep_stdio_from_raising` | dropped | `run::say` writes bytes and ignores a closed pipe. A Python process on `LANG=C` writes backslash escapes for the text it cannot encode. Rust writes UTF-8. |
| `web_feedback_ui(prompt, predefined_options, task_id, auto_resubmit_timeout, output_file, host, port, external_base_url, mdns_hostname, trusted_hosts, exit_when_unused)` | `run::run(&WebArgs) -> i32`, with `run::Plan::from_args(&WebArgs)` for the arguments | `validate_auto_resubmit_timeout` is applied in `Plan::from_args`. `bind_task_queue_to_port(port)` is `TaskQueue::in_data_dir(.., NonZeroU16::new(port), ..)`. |
| the `output_file` branch of `web_feedback_ui` | `run::write_output_file(&Path, &FeedbackResult, Option<&Path>) -> io::Result<()>` | `~` leads to the home that the third argument names. The folders above the file are made. JSON with two spaces of indent and no escape for non-ASCII text. A file that cannot be written ends the run with status 1 and one line on stderr. Python ends with a traceback and the same status. |
| the `__main__` block | `cli::WebArgs`, `run::Plan::from_args`, `run::summary_prints`, `run::print_text` | argparse is clap. `--auto-resubmit-timeout` reads text like `int()`. An empty `--output-file` counts as none. A bad command line ends with status 2 in both. |
| `_options_one_per_line` (from `server_config.py`) | `mcp::response::options_one_per_line` | Owned by the MCP slice. |

### `WebFeedbackUI`

| Python | Rust | Notes |
| --- | --- | --- |
| `__init__(prompt, predefined_options, task_id, auto_resubmit_timeout, host, port, external_base_url, mdns_hostname, trusted_hosts, exit_when_unused)` | `run::Plan` (host, port, `WebSettings`), then `AppState::with_parts(..)` | The rows below name each field. The routes, the security setup, CORS, Swagger, compression and the limiter belong to other slices. |
| `prompt`, `predefined_options`, `task_id`, `auto_resubmit_timeout` | `WebSettings::seed: single_task::Seed` | What `SingleTaskState::from(&Seed)` starts with. |
| `host`, `port` | `Shared::host`, `Shared::port` | |
| `external_base_url`, `mdns_hostname`, `trusted_hosts` | `WebSettings` fields of the same names | `Plan::from_args` splits `--trusted-hosts` on commas and strips each entry, and `--predefined-options` on `\|\|\|`. Empty pieces are dropped. |
| `exit_when_unused` | `WebSettings::exit_when_unused` | |
| `_lease_book` | `Shared::leases: LeaseBook` | |
| `_lease_monitor`, `_lease_monitor_stop` | `routes::lease::LeaseMonitor`, kept by `run::run` | |
| `current_prompt`, `current_options`, `current_options_defaults`, `current_task_id`, `current_auto_resubmit_timeout`, `_single_task_timeout_explicit`, `has_content`, `initial_empty`, `feedback_result`, `_state_lock` | `single_task::SingleTaskState` fields `prompt`, `options`, `options_defaults`, `task_id`, `auto_resubmit_timeout`, `timeout_explicit`, `has_content`, `initial_empty`, `feedback_result`, behind `Shared::single_task: Arc<SingleTask>` | `SingleTask::lock()` is `_state_lock`. `snapshot()` copies the fields. A thread that panicked under the lock left valid fields, so the lock is taken again. |
| `_mdns_*` fields, `_mdns_thread` | `service::mdns::MdnsService`, kept by `run::run` | See `mdns.md`. |
| `_project_root`, `_static_dir` | dropped | The assets are embedded. |
| `_base_config_runtime_hooks_registered`, `_base_config_runtime_hooks_lock`, `_ensure_base_config_runtime_hooks_registered()` | `Shared::hooks`, `config_sync::ensure_base_config_runtime_hooks(&AppState)` | Eager, when the process starts. |
| `_task_queue_runtime_hooks_registered`, `_task_queue_runtime_hooks_lock`, `_ensure_task_queue_runtime_hooks_registered()` | `Shared::hooks`, `config_sync::ensure_task_queue_runtime_hooks(&AppState)` | Lazy, on `GET /api/config`, as in Python. |
| `update_content(new_prompt, new_options=None, new_task_id=None)` | `single_task::SingleTask::update_content(&str, Option<Vec<String>>, Option<String>)` | Does not touch `feedback_result` or the countdown. Logs `内容已更新 (task_id: {id}, prompt_len: {chars})` or `内容已清空，显示无有效内容页面` at INFO. |
| `shutdown_server()` | `AppState::shutdown_server` | Owned by `webcore`. The signal handlers and the lease exit call it. |
| `run()` | `run::run(&WebArgs) -> i32` | Returns the exit status. The answer goes to the output file or the terminal inside `run`. |
| the prints of `run()` before the server | `run::start_prints(host, port, Option<&RemoteEnvironment>) -> Vec<String>`, `run::ready_prints() -> Vec<String>` | One string for each `print`, so a string may hold a line break. `run::print_text(&[String])` is what `print` writes. |
| the SIGTERM handler of `run()` | `run::forward_stop_signals(&AppState)` | SIGINT and SIGTERM both ask the server to stop. A stop that comes before the server runs is kept. |
| the empty result at the end of `run()` | `single_task::empty_result()`, `SingleTask::result_or_empty()` | An answer with no key counts as none. The misc routes read the same state. |
| `Flask.run`, `show_server_banner` | `web::serve(state, listener)` | The two lines ` * Serving Flask app` and ` * Debug mode: off` are not printed. |
| `werkzeug` bind errors | `run::bind_failure_lines(port, &io::Error, on_macos) -> Vec<String>` | The message of the system, then for a port in use the `Port {port} is in use` line, and on macOS for port 5000 the AirPlay line. Exit status 1. |
| `select_address_family`, `get_sockaddr` of Werkzeug | `run::resolve(host, port)`, `run::listen(host, port)` | A host with a colon is IPv6, any other host is IPv4, an empty host is `0.0.0.0`. On Unix the socket gets `SO_REUSEADDR`, so a restart does not wait for connections that are closing. |

## `remote_environment.py`

| Python | Rust | Notes |
| --- | --- | --- |
| `RemoteEnvironment` | `remote_environment::RemoteEnvironment { is_ssh, is_wsl, ssh_source, wsl_source }` | |
| `_PROC_VERSION_PATH` | `remote_environment::PROC_VERSION_PATH` | |
| `_detect_ssh`, `_detect_wsl` | private `first_set`, `names_microsoft` | A variable that holds only white space says nothing. A kernel file that cannot be read, or is not UTF-8, says nothing. |
| `detect_remote_environment()` | `remote_environment::detect_remote_environment(&dyn Env, &Path) -> RemoteEnvironment` | The environment and the kernel file are arguments. The process passes `ProcessEnv` and `PROC_VERSION_PATH`. |

## The command line

| Python | Rust | Notes |
| --- | --- | --- |
| `--prompt`, `--predefined-options`, `--task-id`, `--auto-resubmit-timeout`, `--output-file`, `--host`, `--port`, `--external-base-url`, `--mdns-hostname`, `--trusted-hosts`, `--exit-when-unused` | `cli::WebArgs` | The flags and defaults of `argparse`. A flag that comes twice keeps its last value (`args_override_self`), and the start of a long name is enough when no other name starts the same way (`infer_long_args`). Two names that start the same way, or a start that matches no name, end with status 2. The service manager spawns the process with `--prompt "" --predefined-options "" --host H --port P --external-base-url X --mdns-hostname M --trusted-hosts a,b --exit-when-unused`, and the contract harness adds the flags of a scenario after its own. |
| `parser.parse_args()` | `Cli::parse()` in `main.rs` | |
| `sys.exit(0)` | `main::exit_code(status)` | A status outside 0 to 255 counts as failure. |

## Test harness

These are not Python names. Other slices use them.

| Item | Where | What it does |
| --- | --- | --- |
| step `expect_exit` | `aiia-contract` `scenario::ExpectExit`, `Server::wait_for_exit` | Waits for the server process to end by itself and records `{"exited": true, "code": n}`. The default wait is 10 s. A process that is still running when the time is up fails the scenario. |
| `{{repeat}}` and `keep_last` | `aiia-contract` `RequestStep` | A request step with `repeat: n` runs n times, and `{{repeat}}` is the round. `keep_last: k` records only the last k exchanges. |

## Recorded evidence

| What | File |
| --- | --- |
| `LeaseBook` as a state machine, the watcher, the numbers, the holder names | `tools/golden/vectors/service_web_lease.py`, `contract/vectors/service_web_lease.json.gz`, `tests/vectors_service_web_lease.rs` |
| The probe, `__main__` (with repeated and shortened flags), the default countdown (with texts of 40, 4300 and 4301 digits), the port in use and the AirPlay hint | `tools/golden/vectors/service_web_run.py`, `contract/vectors/service_web_run.json.gz`, `tests/vectors_service_web_run.rs` |
| The callbacks of the config sync with their log lines, the debounce, `update_content` | `tools/golden/vectors/service_web_sync.py`, `contract/vectors/service_web_sync.json`, `tests/vectors_service_web_sync.rs` |
| The lease routes against Python | `contract/scenarios/service_web_lease_*.json`, twelve scenarios |
| The process as a real binary | `tests/web_process.rs`, `tests/web_stop_signals.rs`, `tests/web_listen.rs`, `tests/web_lease_routes.rs`, `tests/service_real.rs`, `tests/mcp_real_client.rs` |
| The hot reload on a manager and on a handle without one | `tests/web_config_sync.rs`, `tests/misc_routes.rs` (the callback through `GET /api/config`), the unit tests of `web/config_sync.rs` |
| The flags of a scenario after the harness flags, and the single question | `contract/scenarios/misc_config_single_question.json` |
| The files and health routes of the config | `contract/scenarios/system_host_open_config*.json`, `system_obs_health_host_facts.json`, `notify_settings_file_text.json`, `notify_settings_persist_failed.json` (pass now that the Web UI opens the config file) |

## Quirks

- Python prints the banner and restores the snapshot before it binds. A second process on a port in use prints a banner, takes the tasks of the first process and then fails. Rust binds first and prints nothing for a start that fails.
- The SSH hint says `host=127.0.0.1` even when the host is `localhost`.
- The two Flask lines and the `Running on` lines of Werkzeug are not printed.
- A `--host` name that does not resolve to an address of the family that its colon asks for gives `no IPv4 address for {host}` in Rust. Python prints the text of the resolver.
- `POST /api/tasks` is not in this tree. The test that restarts the process finds its task through a snapshot file in the form that Python writes. The same flow over HTTP waits for the tasks-write slice.
- The countdown callback is registered by the first `GET /api/config`, so a countdown that changes before the first page read never reaches the open tasks. Python does the same.
- Python registers the event callback on the first request that the access list lets in. Rust registers it when the process starts. A config change before that request puts a `config_changed` event in the history of the bus. Only a client that asks for events after an id that it never got could see it.

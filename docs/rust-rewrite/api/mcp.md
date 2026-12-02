# MCP slice: API map

This page maps the Python MCP server to its Rust port. Callers in other slices port from it.

- Python: `server.py`, `server_feedback.py`, `server_config.py`, `mcp_tool_call_metrics.py`, `process_meta.py`, `feedback_types.py`, and the part of `local_images.py` that the server calls.
- Rust: `ai_intervention_agent::mcp` in `crates/ai-intervention-agent/src/mcp/`, `ai_intervention_agent::process_meta`, the entry in `src/main.rs`, and the contract harness in `crates/aiia-contract/src/mcp/` with `contract/mcp/`.
- Out of scope: the Web UI routes, the service manager, the notification providers and the rest of `local_images.py`. This page says where each of them plugs in.

## Wiring

`main.rs` picks the mode and `server::run_stdio` builds the server.

```rust
fn main() -> ExitCode {
    process_meta::mark_process_start();                 // first, so the start time is early
    let cli = Cli::parse();
    match cli.command {
        Some(Command::Web(args)) => run_web(&args),     // the Web UI process
        None if cli.print_config => run_print_config(), // JSON on stdout, exit
        None => run_mcp(),                              // the MCP server on stdio
    }
}

fn run_mcp() -> i32 {
    let runtime = tokio::runtime::Runtime::new()?;
    let status = runtime.block_on(server::run_stdio());
    runtime.shutdown_timeout(RUNTIME_STOP_BUDGET);      // 200 ms: a read of stdin never ends by itself
    status
}
```

`run_stdio` joins the parts in `Assembly` and then waits for the end of stdin or a signal.

```rust
let config: Arc<dyn ConfigSource> = Arc::new(ConfigFile::locate()); // stand-in
let provider = Arc::new(AttachOnly::new(config.clone(), env.clone(), http.clone())?);
let server = assemble(Assembly {
    config, env, http,
    provider,                         // dyn WebUiProvider
    notifier: Arc::new(NoNotifier),   // dyn NewTaskNotifier
    images: Arc::new(PassThrough),    // dyn LocalImages
    ring,
    timings: Timings::default(),
});
tokio::select! {
    () = server.serve(stdin, stdout) => 0,   // stdin ended, the service was shut down
    code = stop_signal() => { server.shutdown().await; code }   // 143 for SIGTERM, 0 for SIGINT
}
```

Four seams are stand-ins. A later worker replaces each one in `run_stdio` and changes nothing else in `mcp/`.

| Seam | Now | Replace with | Python it comes from |
| --- | --- | --- | --- |
| `WebUiProvider` in `webui.rs` | `AttachOnly`: uses a Web UI that already runs, keeps the lease, never starts one | the service client that starts or replaces the Web UI process and keeps its lease | `service_manager.py`: `start_web_service`, `health_check_service`, `keep_web_ui_lease`, `ServiceManager.cleanup_all` |
| `NewTaskNotifier` in `notifier.rs` | `NoNotifier` | the notify manager: system, sound and Bark, with the link from `resolve_external_base_url` | `_dispatch_new_task_notification`, `_retract_bark_push`, `_wait_for_bark_retractions`, `_new_request_title` |
| `LocalImages` in `local_images.rs` | `PassThrough`: the prompt goes out as written | the rest of `local_images.py`, and a real `RpcPeer::client_roots` (see below) | `_prepare_local_images`, `_read_local_images`, `_client_roots` |
| `ConfigSource` in `config_file.rs` | `ConfigFile`: reads `config.toml` itself | the loader of the config slice. `ConfigHandle` already implements the trait. | `config_manager.get_config` |

What a replacement must keep, because tests pin it:

- `ensure_running` runs at the start of every tool call. It must be cheap when the Web UI is up and must keep the lease. `release_lease` runs last in the exit path, after the tasks were closed.
- `NewTaskNotifier::new_task` must not fail the call. `retract(id, None)` returns at once. `retract(id, Some(t))` waits for the provider up to `t`. The exit path calls `retract` for every task that was open, even when the close request failed, then `wait_for_retractions`. `tests/mcp_exit_path.rs` pins the order and the budgets.
- `LocalImages::prepare` may block. The tool gives it 20 s. `has_candidates` and `has_directories` are cheap pre-checks that let the tool skip the call.
- Two scenarios fail until `WebUiProvider` can start a Web UI: `mcp_call_web_ui_absent` and `mcp_call_web_ui_dies`. They sit in `contract/mcp/pending.txt`. Move them out of the list when they pass.

`RpcPeer::client_roots` returns an empty list. Python asks a client that declares the `roots` capability for `roots/list` (3 s limit) and turns each `file://` URI into a folder with `local_images.file_uri_to_path`. The local images worker adds both.

## What changes for a caller

1. There is no FastMCP. `rpc.rs` reads one JSON-RPC message per line from stdin and writes one per line to stdout. The server code does not use `rmcp`. The client tests do.
2. Module globals became objects. The counters, the streaks and the list of open tasks live in `FeedbackService`. The tool call metrics stay a process global, as in Python.
3. Python installed `atexit` and SIGTERM hooks from inside the tool. Rust has one owner: `run_stdio` calls `FeedbackService::shutdown` at the end of stdin and on a signal.
4. Failures are typed. `ToolFailure::Invalid` becomes the JSON-RPC error of a `ToolError`. `ToolFailure::Cancelled` sends nothing. `Failure` stands for a Python exception inside the tool. `Failure::describe` gives the text that `_describe_failure` gives, and that text goes to the agent as a normal result.
5. Time is an argument. `Timings` holds every pause and budget. The defaults are the Python values. Tests shorten them.
6. The server does not start a Web UI in this slice. `AttachOnly` answers a missing Web UI with a text that names the command to start one.
7. Texts that a client or the agent can read are Python's, byte for byte, including the Chinese texts. Log lines on stderr are not compared.

## `server.py`

| Python | Rust | Notes |
| --- | --- | --- |
| `__all__` | dropped | A re-export list. Rust has module paths. |
| `logger` | `server::LOGGER` | The `tracing` target `ai_intervention_agent.server`. |
| `_root_logger`, `_stderr_handler`, `_stderr_formatter` | `server::init_tracing` | `tracing` on stderr. Warnings and above unless `RUST_LOG` says otherwise. A ring layer keeps the last warnings and errors for the info resource. |
| `_resolve_server_version` | `protocol::SERVER_VERSION` | `CARGO_PKG_VERSION`. Python reads the package metadata. |
| `reset_sse_stats_cache_for_testing`, `reset_recent_logs_cache_for_testing` | dropped | Test hooks. `InfoSource` is an object, so a test builds a new one. |
| `_build_server_icons`, `_SERVER_ICONS` | `protocol::server_info` and `mcp/handshake/icons/` | The icons are files that `include_bytes!` embeds. `tools/golden/gen_mcp_assets.py` captures them from Python. |
| `mcp` (the FastMCP object) | `rpc::Server`, built by `server::assemble` | |
| `_INTERACTIVE_FEEDBACK_ANNOTATIONS`, `interactive_feedback` (the decorator) | `protocol::tool_entry`, `tool::TOOL_NAME`, `tool::CALL_TITLE`, `tool::check_arguments` | The `tools/list` entry is a recorded file, `handshake/tool.json`. `check_arguments` produces the validation text of pydantic. |
| `_ERROR_HANDLING_MIDDLEWARE`, `get_mcp_error_stats` | `server_info::ErrorStats::{record, snapshot}` | Keys are `{error_type}:{method}`. |
| `_RATE_LIMITING_MIDDLEWARE` | `rpc::RateLimiter` | 10 requests per second, burst 20, error code -32000. |
| `_TOOL_CALL_COUNTER_MIDDLEWARE` | `metrics::record_call`, called in `rpc::Server::call_tool` | See Tool call metrics. |
| `_TIMING_MIDDLEWARE`, `_LOGGING_MIDDLEWARE` | the names stay in `protocol::MIDDLEWARE` | Their log lines are dropped. They log at INFO under loggers that `main` sets to WARNING, so Python prints nothing by default. |
| `_SSE_STATS_CACHE_TTL_S`, `_sse_stats_cache`, `_sse_stats_cache_ts`, `_sse_stats_cache_lock`, `_fetch_sse_stats_cached` | private state of `InfoSource` | A cache with a time to live, as in Python. |
| `_RECENT_LOGS_CACHE_TTL_S`, `_recent_logs_cache`, `_recent_logs_cache_key`, `_recent_logs_cache_ts`, `_recent_logs_cache_lock`, `_fetch_recent_logs_cached`, `_log_entry_time` | private state of `InfoSource`, `logring::LogRing::recent` | |
| `_web_ui_up`, `_task_counts`, `_web_ui_task_counts`, `server_info_resource` | `InfoSource::read`, `InfoSource::read_text` | The resource `aiia://server/info`. |
| `cleanup_services` | `FeedbackService::shutdown` | Python also stops child processes and the notification manager. Attach-only starts none. The notifier worker adds its own stop here. |
| `_build_arg_parser` | `cli::Cli` (clap) | `--print-config`, `--version`, `-V`. The `--help` text differs. See Open points. |
| `_SENSITIVE_KEY_SUBSTRINGS`, `_REDACTED_VALUE`, `_is_sensitive_key`, `_redact_sensitive` | `redact::{is_sensitive_key, redact_sensitive, REDACTED_VALUE}` | |
| `_is_using_default_config` | `print_config::is_using_default_config` | Both the file and the project root are resolved, as `Path.resolve()` does. |
| `_json_for_stdout` | `print_config::run`, with `pyjson::dumps_indented(value, false, 2)` | The ASCII fallback is not ported. See Quirks. |
| `_print_effective_config` | `print_config::{payload, run}` | |
| `main` | `main::run_mcp`, `server::run_stdio`, `server::boot_line` | The retry loop is not ported. See Quirks. |
| `_cli_main` | `main::main` | |

## `server_feedback.py`

| Python | Rust | Notes |
| --- | --- | --- |
| `logger` | `feedback::LOGGER` (private) | The target `ai_intervention_agent.server_feedback`. |
| `_FEEDBACK_COUNTERS`, `_FEEDBACK_COUNTERS_LOCK`, `_bump_feedback_counter`, `get_feedback_counters` | `feedback::Counters`, `FeedbackService::counters`, `Counters::snapshot` | `created_total`, `completed_total`, `failed_total`, in this order. |
| `reset_feedback_counters_for_testing`, `reset_failure_streak_for_testing`, `reset_unanswered_streak_for_testing`, `reset_inflight_tasks_for_testing` | dropped | Test hooks. The state lives in the service object. |
| `_FAILURE_STREAK_LIMIT`, `_FAILURE_REASON_MAX_CHARS`, `_TOKEN_WALL_HINT` | private consts in `feedback.rs` | 3, 400 and the same hint text. |
| `_Streak` (`hit`, `clear`, `count`) | `feedback::Streak` | |
| `_FAILURE_STREAK`, `_UNANSWERED_STREAK` | `FeedbackService::failure_streak`, `FeedbackService::unanswered_streak` | |
| `_one_line`, `_giving_up_text` | `feedback::one_line`, `feedback::giving_up_text` | |
| `_describe_failure` | `feedback::Failure::describe` | A class name before the message, unless the error is one of ours. |
| `_failed_call_response` | `FeedbackService::failed_call_response` (private) | |
| `_silence_logging_capability_deprecation` | dropped | It silenced a warning of the Python SDK. |
| `_emit_ctx_info` | `CallContext::info`, `CallPeer::log_info` | A `notifications/message` at level info, if the client's level allows it. |
| `_PROGRESS_KEEPALIVE_INTERVAL_S`, `_client_keepalive` | `Timings::keepalive`, `FeedbackService::start_keepalive`, `CallPeer::progress` | |
| `_CLIENT_ROOTS_TIMEOUT_S`, `_client_roots` | `feedback::CLIENT_ROOTS_TIMEOUT` (private), `CallPeer::client_roots` | The Rust peer returns an empty list. See Wiring. |
| `_LOCAL_IMAGES_TIMEOUT_S`, `_read_local_images`, `_prepare_local_images` | `LOCAL_IMAGES_TIMEOUT` (private), `FeedbackService::prepare_local_images`, `LocalImages` | |
| `_PROMPT_IMAGES_POST_TIMEOUT_S` | `POST_TIMEOUT_WITH_IMAGES` (private) | 15 s with images, 5 s without. |
| `_new_request_title`, `_dispatch_new_task_notification` | `NewTaskNotifier::new_task`, `NewTask::web_ui` | The notifier builds the title from the language in `NewTask::web_ui`. |
| `_retract_bark_push`, `_wait_for_bark_retractions` | `NewTaskNotifier::retract`, `NewTaskNotifier::wait_for_retractions` | |
| `_POLL_INTERVAL_FAST_S`, `_POLL_INTERVAL_SAFETY_NET_S`, `_FETCH_RETRY_BACKOFF_S` | `Timings::{poll_fast, poll_safety_net, fetch_retry_backoff}` | 2 s, 30 s and 0, 0.1, 0.25, 0.5, 1 s. |
| `_WEB_UI_LOST_PROBES`, `_WEB_UI_REVIVE_MAX`, `_WebUILossWatch` | private consts and `LossWatch` | A revive on every third refusal, three times at most. |
| `_revive_web_ui` | `WaitRun::revive_web_ui` (private) | Calls `WebUiProvider::ensure_running`. |
| `_DEADLINE_EXTENSION_PROBE_MAX` | private const | 50. |
| `_INFLIGHT_TASKS`, `_track_task`, `_untrack_task` | `feedback::InFlight::{track, untrack, snapshot, len, is_empty}` | Order of creation, a repeated id replaces the first. |
| `_SHUTDOWN_CLOSE_BUDGET_S`, `_SHUTDOWN_CLOSE_REQUEST_TIMEOUT_S`, `_SHUTDOWN_RETRACT_BUDGET_S`, `_SHUTDOWN_RETRACT_REQUEST_TIMEOUT_S` | `Timings::shutdown_close_budget` and private consts | 1.5 s and 1 s for the closes, 1.5 s and 1 s for the retractions. |
| `_exit_safety_net_installed`, `_sigterm_closer_installed`, `_install_exit_safety_net`, `_install_sigterm_closer`, `_close_tasks_then_die` | `server::stop_signal`, `FeedbackService::shutdown` | One owner replaces the hooks. SIGTERM ends with status 143. |
| `_close_inflight_tasks_sync` | `FeedbackService::close_inflight_tasks` | A 200 or a 404 counts as closed. |
| `_retract_pushes_at_exit` | `FeedbackService::retract_pushes_at_exit` (private) | Runs for every open task, also when its close failed. |
| `_close_orphan_task_best_effort`, `_DETACHED_CLEANUPS`, `_retire_detached_cleanup`, `_run_to_completion` | `FeedbackService::close_orphan_task`, `spawn_close_orphan`, `cancel_cleanup` | A cancelled call closes its task in a task of its own, so the cancel does not wait for the Web UI. |
| `wait_for_task_completion` | `FeedbackService::wait_for_task_completion` | Event stream first, polling as the fallback. |
| `launch_feedback_ui` | `FeedbackService::run`, `post_task` (private) | The Python function creates the task and waits. |
| `interactive_feedback` | `FeedbackService::interactive_feedback` | The tool body. `rpc::Server::call_tool` wraps it with the cancel handle and the metrics. |
| `FeedbackServiceContext` | dropped | A context manager that only tests used. |

## `server_config.py`

| Python | Rust | Notes |
| --- | --- | --- |
| `_mcp_types_module`, `_lazy_mcp_types` | dropped | Lazy import of the Python SDK. |
| `logger` | `tracing` macros | |
| `PROMPT_MAX_LENGTH` | `prompts::PROMPT_TEXT_MAX_LENGTH` | 100000. |
| `RESUBMIT_PROMPT_DEFAULT` | `settings::RESUBMIT_PROMPT_DEFAULT` | |
| `PROMPT_SUFFIX_DEFAULT` | the default of `prompt_suffix` in `config/model.rs` | |
| `MAX_MESSAGE_LENGTH`, `MAX_OPTION_LENGTH`, `OPTION_TRUNCATION_MARK`, `MAX_STORED_OPTION_LENGTH` | the same names in `options.rs` | |
| `WebUIConfig` and its validators | `settings::WebUiSettings::from_config`, `SettingsError` | Takes the config and an environment lookup. A port outside 1 to 65535 gives the pydantic text. The service client worker reuses this type. |
| `FeedbackConfig` and its readers | `settings::FeedbackSettings::from_config`, `prompts::{normalize_resubmit_mode, normalize_resubmit_followups, normalize_suffix_presets}` | |
| `get_feedback_config` | `FeedbackSettings::from_config` on a `ConfigSource` snapshot | |
| `calculate_backend_timeout` | `settings::calculate_backend_timeout` | |
| `get_feedback_prompts`, `pick_resubmit_text` | `FeedbackSettings::suffix_settings`, `FeedbackSettings::pick_resubmit_text`, `prompts::{pick_resubmit_prompt, pick_prompt_suffix}` | |
| `_append_prompt_suffix` | `response::append_prompt_suffix` | |
| `_make_resubmit_response` (three overloads) | `FeedbackService::resubmit_object` (private) and `response::ContentBlock` | |
| `_normalize_option_default`, `clean_predefined_options`, `validate_input_with_defaults` | `options::{normalize_option_default, clean_predefined_options, validate_input_with_defaults}` | |
| `validate_input` | no counterpart | It is `validate_input_with_defaults` with the defaults dropped. The service client port calls `options::validate_input_with_defaults` and ignores the third value. |
| `_task_id_prefix`, `_generate_task_id` | `taskid::{prefix_for, generate}` | `taskid::current_dir_name` reads the working directory. |
| `get_target_host`, `format_url_host`, `get_target_base_url`, `is_loopback_url` | `urls::{get_target_host, format_url_host, get_target_base_url, is_loopback_url}` | The notify and Web UI workers need `is_loopback_url`. |
| `resolve_external_base_url`, `suggest_lan_base_url` | not ported | The notifier needs the first for the link of a push. The Web UI routes need both. See Open points. |
| `_format_file_size`, `_guess_mime_type_from_data`, `_process_image`, `_options_one_per_line`, `parse_structured_response` | `response::{format_file_size, guess_mime_type_from_data, process_image, options_one_per_line, parse_structured_response}` | `response::PyException` carries the Python class name of an error that the agent reads. |

## `mcp_tool_call_metrics.py`

| Python | Rust | Notes |
| --- | --- | --- |
| `_counter`, `_counter_lock`, `_latency_state` | private registry in `metrics.rs` | One process-wide mutex. |
| `_DEFAULT_LATENCY_BUCKETS`, `_DEFAULT_LATENCY_BUCKET_COUNTS`, `_MCP_LATENCY_INF_BUCKET` | `metrics::LATENCY_BUCKETS` | 0.1, 0.5, 1, 5, 30, 120, 300, 600 seconds. The `+Inf` bucket is `Latency::count`. |
| `reset_mcp_tool_call_stats` | `metrics::reset` | |
| `get_mcp_tool_call_stats` | `metrics::tool_call_stats` | A list of `(tool, ToolStats)` in the order in which the tools were first seen. `ToolStats` has `success`, `failure` and `total`. |
| `_record_latency` | private in `record_call` | A bucket counts the calls that took at most its bound. |
| `get_mcp_tool_call_latency_snapshot` | `metrics::latency_snapshot` | A list of `Latency` rows with `tool`, `status`, `count`, `sum_seconds` and `buckets`. |
| `ToolCallCounterMiddleware` | `metrics::record_call`, called in `rpc::Server::call_tool` | See below. |

### Tool call metrics

`/api/system/metrics` reads `tool_call_stats` and `latency_snapshot`. The Web UI worker ports the two families `aiia_mcp_tool_calls_total` and `aiia_mcp_tool_call_duration_seconds` from `web_ui_routes/system.py`. A family with no rows is left out, as in Python.

- A call counts as `success` when the tool returns, also when the text tells the agent that the call failed. A call counts as `failure` when it ends in a JSON-RPC error: arguments that do not fit, or a tool name that does not exist.
- A call that the client cancelled counts nothing.
- A request that the rate limiter refused never reaches the counter, because the limiter runs before it. The order is error handling, rate limiting, counting, dereference, timing, logging.
- The counters belong to the process. The Web UI runs in another process, so its copy stays empty, and the route shows no MCP family there. Python behaves the same. Say so in the Web UI map when you port the route.

## `process_meta.py`

| Python | Rust | Notes |
| --- | --- | --- |
| `PROCESS_STARTED_AT_UNIX` | `process_meta::process_started_at_unix`, `process_meta::mark_process_start` | `main` marks the start before anything else. |
| `is_this_project` | `process_meta::is_this_project` | Takes a `&str`. A caller with a JSON value writes `value.as_str().is_some_and(is_this_project)`. |
| `_PROJECT_NAME` | private const | |
| `_checkout_root` | private `checkout_root` | A checkout has `<root>/crates/<crate>`, a `.git` (directory or file), a workspace manifest and a crate manifest that names this project. |
| `resolve_build_info`, `_BUILD_INFO_CACHE`, `_BUILD_INFO_CACHE_LOCK` | `process_meta::resolve_build_info`, `process_meta::build_info_at` | `BuildInfo` has `git_commit`, `git_branch` and `git_dirty`, each `"unknown"` when not found. It is found once per process. `git` runs with a 2 s limit. |
| `reset_build_info_cache_for_testing` | dropped | `build_info_at` is the uncached call that tests use. |
| `__all__` | dropped | |
| (the project root of `--print-config`) | `process_meta::project_root` | New. A binary that was built elsewhere has none. |

## `feedback_types.py` and `local_images.py`

| Python | Rust | Notes |
| --- | --- | --- |
| `FeedbackImage`, `FeedbackResult` | `response::ContentBlock` | The tool returns content blocks. The two classes were typing helpers. |
| `PromptImage` | `aiia_types::PromptImage` | Ported by the tasks slice. |
| `PreparedPrompt` | `local_images::PreparedPrompt` | `prompt` and the encoded `images`. Python also keeps `skipped`. Nothing reads it in the server. |
| `has_image_candidates` | `LocalImages::has_candidates` | |
| `normalize_image_dirs`, `DEFAULT_IMAGE_DIRS` | `LocalImages::has_directories` | The server only asks whether the setting names a folder. |
| `resolve_allowed_dirs`, `prepare_prompt_images`, `encode_prompt_images` | `LocalImages::prepare` | Not ported. `PassThrough` returns the prompt as written. |
| `file_uri_to_path`, `image_url`, `sniff_image_mime`, `Reason`, `SkippedImage`, `MAX_IMAGES`, `MAX_IMAGE_BYTES`, `MAX_TOTAL_BYTES` and every private helper | not ported | The local images worker ports them. `parse_prompt_images` belongs to the task routes. |

A prompt that links local images shows the gap. Python rewrites a link to a Windows path, a drive letter with slashes, a `file:` URI or an `<img>` tag. The scenario `mcp_call_local_image_paths` records the result. The Rust server fails it until the port exists, so it sits in the pending list. A prompt that holds Windows paths and no image syntax stays as written in both servers.

## Behavior worth knowing

These are Python behaviors that the port keeps. The scenarios and vectors record each one.

- The first answer of a task wins. A second submit gets HTTP 409 `task_already_answered`. A scenario that answers the wrong task times out, so pick the id from the message of the server and not from the task list.
- The exit path closes every open task within 1.5 s, one request at most 1 s. It then asks the notifier to retract the pushes of all of them, and then gives the lease back. A 404 on close counts as closed.
- SIGTERM ends the process with status 143 after the exit path. The end of stdin ends it with status 0 after the same path.
- A task that the Web UI no longer knows counts as an unanswered round. On every third refusal in a row the server tries to revive the Web UI, three times at most.
- After three failed calls in a row the failure text changes to the giving-up text. A typed answer clears the unanswered rounds.
- A `tools/call` with arguments that do not fit fails with the pydantic text and creates no task.
- The gate of the SDK opens on a good `initialize` or on `notifications/initialized`, and never waits for the notification.

## Quirks

Places where Python looks wrong and the port copies it. A caller must not repair them.

1. A tool call that returns failure text counts as `success` in the metrics. Only a JSON-RPC error counts as `failure`.
2. A call of a tool name that does not exist makes a `failure` row under that name. A client chooses the label.
3. A request that the rate limiter refused is not counted, and a call that the client cancelled is not counted.
4. The tool call counters live in the MCP process. The Web UI metrics route reads its own, empty, copy.
5. `redact` hides every key whose name contains `token`, `secret`, `password`, `credential`, `api_key`, `device_key` and the other fragments of its list, after it removes `_` and `-` and lowercases. It hides the whole value, also a table, and also a number such as `max_tokens`.
6. `--print-config` leaves out `network_security`, and it sets the `web_ui` section from the merged settings after the environment overrides.
7. `using_defaults` is true when the file lies inside the project folder, and also when no path is known. A binary built elsewhere has no project folder, so it says false for every path.
8. An answered task stays in the task list for more than 10 s. A script that takes `tasks[0]` reads an old task.
9. `ping`, `notifications/initialized` and the unhandled methods check their parameters the way the SDK does, including the order of the errors. The `mcp_ping_params` and `mcp_unknown_method` scenarios pin them.
10. A field of the Web UI answer with the wrong type makes Python raise, and the text of the exception reaches the agent. `response::PyException` keeps the kind and the message.
11. An option may be a string, an object with `label`, `text` or `value`, or a `[label, default]` pair. Anything else is dropped without a word. A default is true for a number that is not zero and for the words `true`, `1`, `yes`, `y`, `on` and `selected` in any case.

Not copied, on purpose:

- SIGINT. The Python server waits for its stdin thread, up to 300 s, when the input is still open. Rust runs the exit path and ends with status 0 at once.
- The retry loop of `main`. Python restarts `mcp.run` up to three times with a back-off after an exception. The Rust loop does not raise.
- The ASCII fallback of `_json_for_stdout`. Rust always writes UTF-8.
- The `python=` part of the boot line, and the log lines of the timing and logging middleware.
- The 2026-07-28 protocol era. Python answers `server/discover` and requests that carry the version in `_meta`. Rust speaks the handshake era. A client in auto mode falls back to `initialize`. A client that insists on discovery fails. The scenario `mcp_modern_discover` pins the difference and sits in the pending list.

## Tests and vectors

Re-record a vector with `PYTHONPATH=src "$AIIA_ORACLE_PYTHON" tools/golden/vectors/<name>.py`. The output is the same bytes on every run. Re-record scenarios with `cargo xtask contract mcp-record [names]`. Check them with `cargo xtask contract mcp-verify [names] [--slow] [--binary BIN]`.

| What | Where | What it holds |
| --- | --- | --- |
| Scenarios | `contract/mcp/*.json`, goldens in `contract/mcp/golden/` | 46 scripts that the Python server ran. `tests/mcp_contract.rs` and `mcp-verify` replay them against the binary. |
| Pending list | `contract/mcp/pending.txt` | Scenarios that Rust fails for a stated reason. A scenario that passes while listed fails the run. |
| Metrics vector | `mcp_metrics.json.gz`, `tests/vectors_mcp_metrics.rs` | 1162 steps of calls, failures, bucket edges and resets |
| Other vectors | `mcp_casefold`, `mcp_options`, `mcp_prompts`, `mcp_pyerror`, `mcp_pyrepr`, `mcp_redact`, `mcp_response`, `mcp_settings`, `mcp_urls`, `process_meta` | one `tests/vectors_*.rs` replay for each |
| Feedback flow | `tests/mcp_feedback_flow.rs` | the wait with a fake Web UI: events, polling, revive, cancel, refusals, keepalive |
| Exit path | `tests/mcp_exit_path.rs` | order of closes, retractions and lease; budgets; refused and missing tasks; slow retraction |
| Exit signals | `tests/mcp_exit_signals.rs` | SIGINT with the input open |
| Real clients | `tests/mcp_real_client.rs`, `tools/golden/mcp_client_check.py` | the `rmcp` client in all three lifecycle modes against the Rust binary, and the official Python client in legacy and auto mode against both servers |
| Server | `tests/mcp_server.rs` | the stdio server over in-memory pipes, against a scripted Web UI |
| Checkout | `tests/process_meta_checkout.rs` | `build_info_at` reports a checkout only for the source tree of this project, in temporary trees with real `git` |

The real client tests need the oracle Python with the `mcp` package. The Python part skips with a note when the import fails.

The scenario runner can read a value from the message it waits for. `await_message` takes `capture` with the same form as `http`. Scenarios that call the tool more than once use it, because the task list keeps answered tasks.

Open points that no test covers yet:

- `resolve_external_base_url` and `suggest_lan_base_url` have no Rust code.
- The `--help` text. clap writes `Usage:`, argparse writes `usage:`, so the two cannot match byte for byte and no scenario records it.
- `ConfigFile::locate` finds the file from `HOME` or `XDG_CONFIG_HOME` when no variable names it. The harness always sets the variable, and a test cannot change the environment without `unsafe`.
- `roots/list` and everything behind `LocalImages`.
- Windows. `file_uri_to_path` and the drive-letter rules only act on Windows, and the machine that records the vectors is a Mac.

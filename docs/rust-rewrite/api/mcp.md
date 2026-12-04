# MCP slice: API map

This page maps the Python MCP server to its Rust port. Callers in other slices port from it.

- Python: `server.py`, `server_feedback.py`, `server_config.py`, `mcp_tool_call_metrics.py`, `process_meta.py` and `feedback_types.py`. The images of a prompt and the request for the roots of the client have their own page, `api/local-images.md`.
- Rust: `ai_intervention_agent::mcp` in `crates/ai-intervention-agent/src/mcp/`, `ai_intervention_agent::process_meta`, the entry in `src/main.rs`, and the contract harness in `crates/aiia-contract/src/mcp/` with `contract/mcp/`.
- Out of scope: the Web UI routes, the service manager and the notification providers. This page says where each of them plugs in.
- The 2026-07-28 protocol era is served beside the handshake era on the same pipe, and the first request of a connection picks which one. Its map is `api/mcp-modern.md`.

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

fn run_print_config() -> i32 {
    server::init_tracing(&LogRing::new());              // Python logs to stderr here too
    let config = LiveConfig::open();                    // creates the file or migrates a legacy one, no watcher
    print_config::run(config.manager(), &config.handle().snapshot(), project_root, env, &mut stdout)
}                                                       // `config` drops: the manager shuts down
```

`run_stdio` opens the configuration and starts the watcher, as Python does when it imports `config_manager` and calls `get_config()`. `serve_stdio` joins the parts in `Assembly` and then waits for the end of the input or a signal.

```rust
let config = LiveConfig::open();      // `live_config.rs`: ConfigManager::open("config.toml") and its handle
config.watch();                       // the file watcher, 2 s between two looks
serve_stdio(config, process_env(), ring, stdin, stdout, stop_signal()).await

// inside serve_stdio
let provider = Arc::new(AttachOnly::new(config.handle().clone(), env.clone(), http.clone())?);
let server = assemble(Assembly {
    config: config.handle().clone(),  // Arc<ConfigHandle>
    env, http,
    provider,                         // dyn WebUiProvider
    notifier: Arc::new(NoNotifier),   // dyn NewTaskNotifier
    images: Arc::new(DiskImages::new()),  // dyn LocalImages; tests pass PassThrough
    ring,
    timings: Timings::default(),
});
tokio::select! {
    () = server.serve(input, output) => 0,   // the input ended, the service was shut down
    code = stop => { server.shutdown().await; code }   // 143 for SIGTERM, 0 for SIGINT
}
// `config` drops on every way out and calls ConfigManager::shutdown
```

The configuration is not a seam any more. `LiveConfig` owns the manager and the `Arc<ConfigHandle>` that the server reads, and its `Drop` calls `ConfigManager::shutdown`. The end of the input, a signal and an early return all write a change that still waits for its delay and stop the watcher. A test that needs its own file, clock or pace builds a `ConfigManager` with `open_in`, wraps it with `LiveConfig::with_manager`, starts the watcher with `watch_with` and calls `serve_stdio`.

Two seams are stand-ins. A later worker replaces each one in `serve_stdio` and changes nothing else in `mcp/`. The third seam, `LocalImages`, is real now: `serve_stdio` passes `DiskImages`, and `api/local-images.md` maps it.

| Seam | Now | Replace with | Python it comes from |
| --- | --- | --- | --- |
| `WebUiProvider` in `webui.rs` | `AttachOnly`: uses a Web UI that already runs, keeps the lease, never starts one | the service client that starts or replaces the Web UI process and keeps its lease | `service_manager.py`: `start_web_service`, `health_check_service`, `keep_web_ui_lease`, `ServiceManager.cleanup_all` |
| `NewTaskNotifier` in `notifier.rs` | `NoNotifier` | the notify manager: system, sound and Bark, with the link from `resolve_external_base_url` | `_dispatch_new_task_notification`, `_retract_bark_push`, `_wait_for_bark_retractions`, `_new_request_title` |
What a replacement must keep, because tests pin it:

- `ensure_running` runs at the start of every tool call. It must be cheap when the Web UI is up and must keep the lease. `release_lease` runs last in the exit path, after the tasks were closed.
- `NewTaskNotifier::new_task` must not fail the call. `retract(id, None)` returns at once. `retract(id, Some(t))` waits for the provider up to `t`. The exit path calls `retract` for every task that was open, even when the close request failed, then `wait_for_retractions`. `tests/mcp_exit_path.rs` pins the order and the budgets.
- `LocalImages::prepare` may block. The tool gives it 20 s. `has_candidates` and `has_directories` are cheap pre-checks that let the tool skip the call.
- Two scenarios fail until `WebUiProvider` can start a Web UI: `mcp_call_web_ui_absent` and `mcp_call_web_ui_dies`. They sit in `contract/mcp/pending.txt`. Move them out of the list when they pass.

`RpcPeer::client_roots` asks a client that declares the `roots` capability for `roots/list`, as Python does, and turns each `file://` address into a folder. The caller waits 3 s for the answer. `rpc.rs` hands every answer to the `BackChannel` of the connection. `api/local-images.md` has the details.

## What changes for a caller

1. There is no FastMCP. `rpc.rs` reads one JSON-RPC message per line from stdin and writes one per line to stdout. The server code does not use `rmcp`. The client tests do.
2. Module globals became objects. The counters, the streaks and the list of open tasks live in `FeedbackService`. The tool call metrics stay a process global, as in Python.
3. Python installed `atexit` and SIGTERM hooks from inside the tool. Rust has one owner: `serve_stdio` calls `FeedbackService::shutdown` at the end of the input and on a signal, and `LiveConfig` shuts the config manager down when it drops.
4. Failures are typed. `ToolFailure::Invalid` becomes the JSON-RPC error of a `ToolError`. `ToolFailure::Cancelled` sends nothing. `Failure` stands for a Python exception inside the tool. `Failure::describe` gives the text that `_describe_failure` gives, and that text goes to the agent as a normal result.
5. Time is an argument. `Timings` holds every pause and budget. The defaults are the Python values. Tests shorten them.
6. The server does not start a Web UI in this slice. `AttachOnly` answers a missing Web UI with a text that names the command to start one.
7. Texts that a client or the agent can read are Python's, byte for byte, including the Chinese texts. Log lines on stderr are not compared.

## One copy with the config slice

The two slices wrote the same Python helpers twice. Each pair was compared on both recordings. One copy is left in `config/`, and the MCP code calls it. A change in the single copy fails the vectors of both slices.

| Python | One copy | What differed |
| --- | --- | --- |
| `prompt_switching.py` | `config/prompt_switching.rs` | Nothing in the answers. The MCP copy typed a suffix preset as a struct, which drops extra keys. Python keeps them, so a preset is an ordered map now. |
| `str.casefold` | `config/casefold.rs`. `mcp::casefold` re-exports it, because `web/cors.rs` imports that path. | Nothing. Both tables held 1530 entries. |
| `json.dumps` | `config/pyjson.rs`: `dumps`, `dumps_indented`, `dumps_indent2` | The config copy only wrote `indent=2`. It takes `ensure_ascii` and `indent` now. |
| the Web UI overrides | `config/env.rs`, `config/pyint.rs` | The warning text. The MCP copy had the text of `_coerce_env_int`. The config copy had English text, so it takes the Python text. A closure is an `Env`, so the lookup of the MCP process stays a closure. |
| `repr`, `str`, `bool`, `isprintable` | `config/pyrepr.rs`, `config/printable_table.rs` | `isprintable`. The config copy used a crate with Unicode 16, and Python 3.13 has 15.1. The two disagreed on 5185 code points. The table of the oracle won. |
| the redaction rule | `config/redact.rs` | Nothing. |

`mcp/charclass_table.rs` and `mcp/nfkc_table.rs` have no twin. Only `taskid.rs` and `urls.rs` read them. `tools/golden/gen_py_tables.py` writes all three tables from the oracle. The decisions are in `docs/rust-rewrite/decisions/mcp-wire.tsv`.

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
| `_SENSITIVE_KEY_SUBSTRINGS`, `_REDACTED_VALUE`, `_is_sensitive_key`, `_redact_sensitive` | `config::redact::{is_sensitive_key, redact_sensitive, REDACTED_VALUE}` | The one copy, shared with the config slice. |
| `_is_using_default_config` | `print_config::is_using_default_config` | Both the file and the project root are resolved, as `Path.resolve()` does. |
| `_json_for_stdout` | `print_config::run`, with `config::pyjson::dumps_indent2` | The ASCII fallback is not ported. See Quirks. |
| `_print_effective_config` | `print_config::{payload, run}` | The sections are `ConfigManager::get_all()` and the path is `ConfigManager::config_file()`, as in Python. The `env_overrides` come from `config::env::active_web_ui_overrides`. |
| `main` | `main::run_mcp`, `server::run_stdio`, `server::serve_stdio`, `server::boot_line` | The retry loop is not ported. See Quirks. |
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
| `_CLIENT_ROOTS_TIMEOUT_S`, `_client_roots` | `Timings::client_roots`, `CallPeer::client_roots`, `roots::list` | 3 s. See `api/local-images.md`. |
| `_LOCAL_IMAGES_TIMEOUT_S`, `_read_local_images`, `_prepare_local_images` | `Timings::local_images`, `FeedbackService::prepare_local_images` (private), `LocalImages::prepare` | 20 s. |
| `_PROMPT_IMAGES_POST_TIMEOUT_S` | `Timings::post_with_images`, and `Timings::post` for the literal 5 | 15 s with images, 5 s without. |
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
| `PROMPT_MAX_LENGTH` | `config::prompt_switching::PROMPT_TEXT_MAX_LENGTH` | 100000. |
| `RESUBMIT_PROMPT_DEFAULT` | `settings::RESUBMIT_PROMPT_DEFAULT` | |
| `PROMPT_SUFFIX_DEFAULT` | the default of `prompt_suffix` in `config/model.rs` | |
| `MAX_MESSAGE_LENGTH`, `MAX_OPTION_LENGTH`, `OPTION_TRUNCATION_MARK`, `MAX_STORED_OPTION_LENGTH` | the same names in `options.rs` | |
| `WebUIConfig` and its validators | `settings::WebUiSettings::from_config`, `SettingsError` | Takes the config and an environment lookup. The three variables are read by `config::env::{coerce_env_str, coerce_env_int}`. A port outside 1 to 65535 gives the pydantic text. The service client worker reuses this type. |
| `FeedbackConfig` and its readers | `settings::FeedbackSettings::from_config`, `config::prompt_switching::{normalize_resubmit_mode, normalize_resubmit_followups, normalize_suffix_presets}` | A suffix preset is an ordered JSON map, as in Python, so a key beyond `phase`, `label` and `suffix` survives. |
| `get_feedback_config` | `FeedbackSettings::from_config` on `ConfigHandle::snapshot().feedback` | |
| `calculate_backend_timeout` | `settings::calculate_backend_timeout` | |
| `get_feedback_prompts`, `pick_resubmit_text` | `FeedbackSettings::suffix_settings`, `FeedbackSettings::pick_resubmit_text`, `config::prompt_switching::{pick_resubmit_prompt, pick_prompt_suffix}` | |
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

`api/local-images.md` maps `local_images.py` and the roots request. This table keeps the names that the server code of this page uses.

| Python | Rust | Notes |
| --- | --- | --- |
| `FeedbackImage`, `FeedbackResult` | `response::ContentBlock` | The tool returns content blocks. The two classes were typing helpers. |
| `PromptImage` | `aiia_types::PromptImage` | Ported by the tasks slice. |
| `PreparedPrompt` | `local_images::PreparedPrompt` | `prompt`, the encoded `images` and `skipped`. The server logs the counts and reads nothing else. |
| `has_image_candidates` | `LocalImages::has_candidates` | |
| `normalize_image_dirs`, `DEFAULT_IMAGE_DIRS` | `LocalImages::has_directories` | The server only asks whether the setting names a folder. |
| `resolve_allowed_dirs`, `prepare_prompt_images`, `encode_prompt_images` | `LocalImages::prepare` | `DiskImages` does the work. `PassThrough` returns the prompt as written. |
| `file_uri_to_path`, `image_url`, `sniff_image_mime`, `Reason`, `SkippedImage`, `MAX_IMAGES`, `MAX_IMAGE_BYTES`, `MAX_TOTAL_BYTES` and every private helper | `mcp::local_images` and `crate::images` | `parse_prompt_images` belongs to the task routes. |

A prompt that links local images is rewritten as Python rewrites it. The scenario `mcp_call_local_image_paths` links an image by a Windows path, by a drive letter with slashes, by a `file:` address and by an `<img>` tag. No such file exists, so each link becomes a placeholder that names the reason. The Rust server passes the scenario. A prompt that holds Windows paths and no image syntax stays as written in both servers.

## Behavior worth knowing

These are Python behaviors that the port keeps. The scenarios and vectors record each one.

- The first answer of a task wins. A second submit gets HTTP 409 `task_already_answered`. A scenario that answers the wrong task times out, so pick the id from the message of the server and not from the task list.
- The exit path closes every open task within 1.5 s, one request at most 1 s. It then asks the notifier to retract the pushes of all of them, and then gives the lease back. A 404 on close counts as closed.
- SIGTERM ends the process with status 143 after the exit path. The end of stdin ends it with status 0 after the same path.
- A task that the Web UI no longer knows counts as an unanswered round. On every third refusal in a row the server tries to revive the Web UI, three times at most.
- After three failed calls in a row the failure text changes to the giving-up text. A typed answer clears the unanswered rounds.
- A `tools/call` with arguments that do not fit fails with the pydantic text and creates no task.
- The gate of the SDK opens on a good `initialize` or on `notifications/initialized`, and never waits for the notification.
- Opening the configuration has side effects, for the server and for `--print-config` alike. A missing file is created from the defaults. A `config.jsonc` or `config.json` next to a missing TOML file is migrated, and the old file stays as `<old>.bak`. When `AI_INTERVENTION_AGENT_CONFIG_FILE` names a file, only that path is used. The scenarios `mcp_cli_print_config_missing_file` and `mcp_cli_print_config_legacy_jsonc` record both, and read the files back.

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
12. `initialize` checks `capabilities.roots.listChanged` as pydantic reads a boolean in lax mode. `0`, `1`, `true`, `"no"` and `"TRUE"` pass. `2`, `0.5` and `"maybe"` fail with the pydantic text. The scenario `mcp_initialize_roots_flag` and the vector `local_images_roots` pin it. The other members of `capabilities` are not checked. See `api/local-images.md`.

Not copied, on purpose:

- SIGINT. The Python server waits for its stdin thread, up to 300 s, when the input is still open. Rust runs the exit path and ends with status 0 at once.
- The retry loop of `main`. Python restarts `mcp.run` up to three times with a back-off after an exception. The Rust loop does not raise.
- The ASCII fallback of `_json_for_stdout`. Rust always writes UTF-8.
- The moment of the watcher. Python starts it at the first `get_config()`. Rust starts it when the server boots, so an edit is seen before the first tool call.
- The default file for `--version` and `--help`. Python creates it when it imports `config_manager`, before it reads the arguments. clap answers those two flags first, so Rust creates nothing.
- The `python=` part of the boot line, and the log lines of the timing and logging middleware.

## Tests and vectors

Re-record a vector with `PYTHONPATH=src "$AIIA_ORACLE_PYTHON" tools/golden/vectors/<name>.py`. The output is the same bytes on every run. Re-record scenarios with `cargo xtask contract mcp-record [names]`. Check them with `cargo xtask contract mcp-verify [names] [--slow] [--binary BIN]`.

| What | Where | What it holds |
| --- | --- | --- |
| Scenarios | `contract/mcp/*.json`, goldens in `contract/mcp/golden/` | 119 scripts that the Python server ran. 30 of them are `mcp_modern_*` (`api/mcp-modern.md`) and 20 are `mcp_cli_print_config*`. Six `mcp_call_local_images_*` scripts and `mcp_initialize_roots_flag` belong to the local images slice. `tests/mcp_contract.rs` and `mcp-verify` replay them against the binary. |
| Pending list | `contract/mcp/pending.txt`, `contract/mcp/pending.d/<slice>.txt` | Scenarios that Rust fails for a stated reason. A scenario that passes while listed fails the run. No scenario is listed now. |
| Metrics vector | `mcp_metrics.json.gz`, `tests/vectors_mcp_metrics.rs` | 1162 steps of calls, failures, bucket edges and resets |
| Other vectors | `mcp_casefold`, `mcp_env_logs`, `mcp_options`, `mcp_prompts`, `mcp_pyerror`, `mcp_pyjson`, `mcp_pyrepr`, `mcp_redact`, `mcp_response`, `mcp_settings`, `mcp_urls`, `process_meta` | one `tests/vectors_*.rs` replay for each. `mcp_pyjson` holds `json.dumps` for every mix of `ensure_ascii` and `indent`. `mcp_env_logs` holds the log lines that the Web UI overrides write. `mcp_pyrepr` also holds the ranges that `isprintable` rejects. |
| Feedback flow | `tests/mcp_feedback_flow.rs` | the wait with a fake Web UI: events, polling, revive, cancel, refusals, keepalive |
| Exit path | `tests/mcp_exit_path.rs` | order of closes, retractions and lease; budgets; refused and missing tasks; slow retraction |
| Exit signals | `tests/mcp_exit_signals.rs` | SIGINT with the input open |
| Real clients | `tests/mcp_real_client.rs`, `tools/golden/mcp_client_check.py` | the `rmcp` client in all three lifecycle modes against the Rust binary (`initialize` ends on 2025-11-25, auto and discover on 2026-07-28), and the official Python client in legacy and auto mode against both servers, with equal reports. Two more tests of the same file answer `roots/list` with each client (`tools/golden/mcp_client_roots.py`) |
| Server | `tests/mcp_server.rs` | the stdio server over in-memory pipes, against a scripted Web UI. `serve_stdio` stops the watcher and writes a change that waits for its delay, at the end of the input and on the stop signal |
| Loader | `tests/mcp_live_config.rs` | `LiveConfig` on a temp file with a manual timer and a gated pace: an edit shows at the next look, a drop writes the pending change and cancels the timer, and a missing runtime only warns |
| Checkout | `tests/process_meta_checkout.rs` | `build_info_at` reports a checkout only for the source tree of this project, in temporary trees with real `git` |

The real client tests need the oracle Python with the `mcp` package. The Python part skips with a note when the import fails.

The scenario runner can read a value from the message it waits for. `await_message` takes `capture` with the same form as `http`. Scenarios that call the tool more than once use it, because the task list keeps answered tasks.

`await_message` then pauses for `after_ms`, 250 ms unless the scenario says otherwise. The server writes "Waiting for human feedback" before it opens its event stream and before its first poll. An answer that comes at once can come before the stream is open. The change never reaches the stream, and the server finds the answer at its safety net of 30 s, which is longer than the 20 s of a `recv`. The Python server has the same gap, so no real user meets it, but a script that answers within a millisecond does. `evidence/mcp-wait-gap.txt` has the numbers.

A scenario may also place files in the state directory with `files`: a text is written with mode 0644 and `null` removes the file. `{{state_dir}}` and `{{port}}` fill in the texts, and `{{state_dir}}` fills in the values of `env`. An `inspect` step reads files back after the process ended. The golden holds whether each exists, whether it is a directory, its mode and its text.

A scenario may play a client that declares roots. `client.roots` makes `initialize` declare the capability. `client.roots_answer` says what the client does with `roots/list`: `{"how": "list", "roots": [...]}`, `{"how": "error", "code": N, "message": "..."}`, or silence, which is the default. `{{state_dir}}` fills in the roots. `blobs` writes binary files from base64 into the state directory. `api/local-images.md` lists the scenarios that use them.

Open points that no test covers yet:

- `resolve_external_base_url` and `suggest_lan_base_url` have no Rust code.
- The `--help` text. clap writes `Usage:`, argparse writes `usage:`, so the two cannot match byte for byte and no scenario records it.
- The search for the config file from `HOME` or `XDG_CONFIG_HOME`, when no variable names it, runs in `config::paths::find_config_file`. The harness always sets the variable, so no scenario reaches the search. `vectors_config_paths` covers it.
- `main::data_dir` calls the same search, so it can migrate a legacy macOS folder. `run_web` still uses it for the task snapshot. The service-web worker picks the real data folder.
- The MCP process has its own `init_tracing` and `LogRing`. The logging slice has the ring and the layer that the Web UI uses. The two are not joined.
- Other slices keep their own `repr`, `isprintable` or `isalnum` rules on the `unicode-general-category` crate: `tasks/pyvalue.rs`, `logging/event.rs`, `logging/sanitize.rs`, `service/mdns/pyrepr.rs`, `notify/pyrepr.rs`, `notify/providers/bark.rs`, `web/hosts.rs` (`python_repr`) and `pycompat::decimal_digit`. The crate follows Unicode 16 where Python 3.13 follows 15.1, so they differ from Python on the characters that Unicode 16 added. Each owner decides whether to call `config::pyrepr::is_printable` instead.
- Windows. The drive-letter rules of `file_uri_to_path` are tested through a platform argument, but `paths::real_path` for Windows is an approximation that no test ran on Windows. The machine that records the vectors is a Mac. See `api/local-images.md`.

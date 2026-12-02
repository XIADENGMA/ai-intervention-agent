# API map: logging

Python source: `src/ai_intervention_agent/enhanced_logging.py`.
Rust module: `crates/ai-intervention-agent/src/logging/`.

## How a module logs

Python code makes `EnhancedLogger(__name__)`. Rust code uses `tracing` and makes no logger. The
target is the module path, and the line shows it with dots. A call in
`ai_intervention_agent::web_ui::routes` is written under `ai_intervention_agent.web_ui.routes`.

Only events whose target is `ai_intervention_agent` or starts with `ai_intervention_agent::`
take the full pipeline: phrase mapping, duplicate check, ring. Every other target, and every
record of the `log` crate, is a library line. It is checked against the level, cleaned and
written, as Python's `InterceptHandler` does.

| Python | Rust |
| --- | --- |
| `logger.debug(msg)`, `info`, `warning`, `error` | `tracing::debug!`, `info!`, `warn!`, `error!` |
| `logger.log(level, msg)` | the macro of that level |
| `logger.warning_once(cause, msg)` | `warning_once!(cause, "msg {}", x)` |
| `logger.event(name, k=v)` | `event!("name", k = v)` |
| `logger.setLevel(level)` | `logging::set_logger_level("name", LogLevel::Debug)` |

Both macros take `target: "path",` first, as the `tracing` macros do.

## Start up

```rust
logging::init()?;                                 // first thing in main
logging::configure_logging_from_config(&config);  // once the config is loaded
```

`init` is safe to call twice. It fails with `InitError::SubscriberAlreadySet` when other code
installed a global subscriber first. It also routes the `log` crate to the same layer, unless
some other `log` logger is already set, which then keeps its records. The line goes to stderr,
never to stdout.

## Map

| Python | Rust | Notes |
| --- | --- | --- |
| `_SENSITIVE_LOG_MARKERS` | private, in `sanitize.rs` | Same 22 strings. A text with none of them skips every pattern. |
| `LogSanitizer` | `logging::LogSanitizer` | `LogSanitizer::new().sanitize(&str) -> Cow<str>`. The 14 patterns are hand-written matchers with Python `re` rules. The compiled pattern list is not exposed. |
| `sanitize_log_text` | `logging::sanitize_log_text(&str) -> Cow<str>` | Redacts first, then writes NUL, LF and CR as `\x00`, `\n`, `\r`. |
| `***REDACTED***` | `logging::REDACTED` | |
| `LogDeduplicator` | `logging::LogDeduplicator` | `new(clock, time_window, max_cache_size)`, `should_log(&mut self, &str) -> (bool, Option<String>)`. A line that repeats inside the window gives `(false, Some("重复 N 次"))`, with N from 2. Every other line gives `(true, None)`. `len`, `is_empty` and `contains` are for tests. |
| `LogDeduplicator._cleanup_cache` | private | Drops expired entries, and the oldest quarter when the cache is over its size. |
| `LogDeduplicator._LAZY_CLEANUP_INTERVAL_SECONDS` | private | 30 s. |
| `EnhancedLogger.__init__` window and size | `DEDUP_WINDOW_SECONDS`, `DEDUP_MAX_CACHE_SIZE` | 5.0 and 1000. |
| `_sanitize_and_escape` | dropped | It is the loguru patcher. The engine calls `sanitize_log_text` before it writes. |
| `_record_message` | dropped | `tracing` fills in the arguments before the layer sees the message. |
| `_loguru_logger`, `_stderr_stream`, `_sink_id` | the sink of `logging::global()` | stderr, DEBUG and up, no colors. |
| `_ROOT_INTERCEPT_HANDLER_ATTR`, `_is_root_intercept_handler`, `_install_root_intercept_once` | `logging::init` | Idempotent. |
| `InterceptHandler` | `logging::LoggingLayer` and `tracing_log::LogTracer` | One layer takes events and `log` records. |
| `SanitizingFilter` | dropped | It guards stdlib handlers that bypass loguru. In Rust every line goes through the layer. |
| `SingletonLogManager`, `setup_logger` | dropped | `logging::global()` is the one state. A logger is a name. |
| `EnhancedLogger` | `tracing` macros, `logging::Logging` | The duplicate cache and the set of warned causes are kept per logger name inside `Logging`. |
| `EnhancedLogger._get_effective_level` | `logging::effective_level(message, requested)` | The first phrase of the list that the text contains wins. It runs on the finished text. |
| `EnhancedLogger._render` | dropped | `format!` fills in the arguments. |
| `EnhancedLogger.log` | `Logging::log(&LogEvent) -> bool` | The `tracing` layer calls it. The result says whether a line was written. |
| `EnhancedLogger.log(**kwargs)`: `exc_info`, `extra`, `stack_info`, `stacklevel` | dropped | A `tracing` event has no traceback. About 145 Python calls pass `exc_info`. In Rust put the error in a field, such as `error = %err`, and it follows the message as `error=...`. |
| `EnhancedLogger.setLevel` | `logging::set_logger_level`, `Logging::clear_logger_level` | Applies to the logger and the ones below it. |
| `EnhancedLogger.warning_once` | `warning_once!` | WARNING the first time a logger sees the cause, DEBUG after. |
| `EnhancedLogger._format_event_value` | `logging::EventValue` | For `str`, `bool`, integers, `f64` and `Option<T>`. Text is printed like Python's `repr`. |
| `EnhancedLogger.event` | `event!`, `logging::format_event` | INFO, `event=name key=value`. |
| `enhanced_logger` | none | The module's own lines use the logger `ai_intervention_agent.logging`. |
| `LOG_LEVEL_MAP` | `logging::LogLevel` | `from_name`, `parse`, `number`, `name`, `ALL`. |
| `VALID_LOG_LEVELS` | `logging::VALID_LOG_LEVELS` | |
| `logging.DEBUG` to `CRITICAL` | `logging::{NOTSET, DEBUG, INFO, WARNING, ERROR, CRITICAL}` | Python level numbers as `i64`. |
| `logging.getLevelName` | `logging::level_name(i64)` | `Level N` for a number with no name. |
| `_LOG_LEVEL_ENV_VAR` | `logging::LOG_LEVEL_ENV_VAR` | |
| `get_log_level_from_config` | `logging::resolve_log_level(env, config) -> ResolvedLevel` | Pure. The notices that Python logs come back for the caller to write. |
| `_apply_log_level` | private, in `Logging` | Sets the root level and the handler level. There is no werkzeug logger. |
| `configure_logging_from_config` | `logging::configure_logging_from_config(&ConfigHandle) -> LogLevel` | Reads the environment variable and `web_ui.log_level`. Call it after `init`. |
| `get_current_log_level` | `logging::current_level() -> LevelSnapshot` | |
| `apply_runtime_log_level` | `logging::set_runtime_level(&str) -> Result<LevelChange, LevelError>` | The route must reject a non-string before it calls. |
| `_LOG_RING_MAXLEN` | `logging::RING_MAXLEN` | 200. |
| `_LOG_RING_MESSAGE_MAXLEN` | `logging::RING_MESSAGE_MAXLEN` | 500. |
| `_LOG_RING_SERVER_INFO_LIMIT` | `logging::RING_SERVER_INFO_LIMIT` | 20. Python uses it only for a fast path of `get_recent_logs`, which gives the same result. |
| `_LOG_RING_ENDPOINT_DEFAULT_LIMIT` | `logging::RING_ENDPOINT_DEFAULT_LIMIT` | 50. Same use. The route writes 50 as a plain number. |
| `_log_ring`, `_log_ring_lock` | private, in `Logging` | |
| `_record_to_ring` | `Logging::record_to_ring` | `Logging::log` calls it. It is public for tests that fill the ring. |
| `get_recent_logs` | `logging::recent_logs(Option<i64>) -> Vec<LogEntry>` | Oldest first. All entries when the limit is absent or not positive. |
| `get_recent_error_stats` | `logging::recent_error_stats(f64) -> (usize, usize)` | `(errors not older than the cutoff, entries in the ring)`. |
| `clear_recent_logs` | `logging::clear_recent_logs()` | |

Rust additions: `Logging` (state with a clock, a sink and a zone, for tests and for `global()`),
`Source`, `LogEvent`, `Zone`, `format_timestamp`, `LoggingLayer`, `InitError`.

## JSON shapes

The structs derive `Serialize`. The fields come in this order, which is the order of the
Python dictionaries.

| Rust type | Fields |
| --- | --- |
| `LevelSnapshot` | `root_level`, `aiia_level`, `valid_levels` |
| `LevelChange` | `old_level`, `new_level`, `logger` |
| `LogEntry` | `ts_unix`, `level_no`, `level_name`, `logger_name`, `message` |

`LevelError` displays as `log level 'x' is not valid; valid=('DEBUG', 'INFO', 'WARNING', 'ERROR', 'CRITICAL')`.
The log-level route sends that text as the `error` field of a 400 body, as Python does.

## Who calls what in Python

| Python caller | Needs |
| --- | --- |
| `web_ui_routes/system.py`, `GET` and `POST /api/system/log-level` | `current_level`, `set_runtime_level`, `LevelError` |
| `web_ui_routes/system.py`, recent-logs route | `recent_logs(Some(limit))` for `1 <= limit <= RING_MAXLEN`, default 50 |
| `web_ui_routes/system.py`, metrics and health routes | `recent_error_stats(now - 300.0)` |
| `server.py`, server info resource | `recent_logs(Some(20))` |
| `server.py`, `web_ui.py` | `configure_logging_from_config` |
| `server.py`, `SanitizingFilter` on a stdlib handler | nothing, the layer sanitizes every line |
| every module with `EnhancedLogger(__name__)` | `tracing` macros, `warning_once!`, `event!` |

//! Log setup, the ring buffer behind recent-logs, and the runtime log level.
//!
//! One `tracing` layer takes every event of the process, from this crate and from libraries
//! (also those that use the `log` crate), and writes it to stderr in Python's line format. Every
//! line has its secrets redacted and its line breaks escaped, so that a message cannot forge a
//! second line. A line of this crate also goes through the phrase mapping, is dropped when its
//! logger wrote the same text in the last five seconds, and is kept in a ring of the last 200
//! lines of WARNING and above for the recent-logs route.

mod dedup;
mod engine;
mod event;
mod layer;
mod level;
mod ring;
mod sanitize;
mod timestamp;

pub use crate::{event, warning_once};
pub use dedup::{DEDUP_MAX_CACHE_SIZE, DEDUP_WINDOW_SECONDS, LogDeduplicator};
pub use engine::{LogEvent, Logging, Source};
pub use event::{EventValue, format_event};
pub use layer::{InitError, LoggingLayer, global, init};
pub use level::{
    CRITICAL, DEBUG, ERROR, INFO, LOG_LEVEL_ENV_VAR, LevelChange, LevelError, LevelNotice,
    LevelSnapshot, LogLevel, NOTSET, ResolvedLevel, VALID_LOG_LEVELS, WARNING, effective_level,
    level_name, resolve_log_level,
};
pub use ring::{
    LogEntry, RING_ENDPOINT_DEFAULT_LIMIT, RING_MAXLEN, RING_MESSAGE_MAXLEN, RING_SERVER_INFO_LIMIT,
};
pub use sanitize::{LogSanitizer, REDACTED, sanitize_log_text};
pub use timestamp::{Zone, format_timestamp};

use crate::config::ConfigHandle;

/// Switches the root level of this process, as `POST /api/system/log-level` does.
pub fn set_runtime_level(level: &str) -> Result<LevelChange, LevelError> {
    global().set_runtime_level(level)
}

/// The levels that `GET /api/system/log-level` returns.
pub fn current_level() -> LevelSnapshot {
    global().current_level()
}

/// The newest `limit` WARNING and ERROR lines, oldest first. All of them when `limit` is absent
/// or not positive.
pub fn recent_logs(limit: Option<i64>) -> Vec<LogEntry> {
    global().recent_logs(limit)
}

/// `(ERROR lines not older than cutoff, lines in the ring)`.
pub fn recent_error_stats(cutoff_ts_unix: f64) -> (usize, usize) {
    global().recent_error_stats(cutoff_ts_unix)
}

pub fn clear_recent_logs() {
    global().clear_recent_logs();
}

/// Sets the level of one logger and the loggers below it, like Python's `Logger.setLevel`.
pub fn set_logger_level(logger: &str, level: LogLevel) {
    global().set_logger_level(logger, level);
}

/// Sets the level from `AI_INTERVENTION_AGENT_LOG_LEVEL` or the `web_ui.log_level` config value.
/// Call it once at startup, after [`init`].
pub fn configure_logging_from_config(config: &ConfigHandle) -> LogLevel {
    let env = std::env::var_os(LOG_LEVEL_ENV_VAR).map(|value| value.to_string_lossy().into_owned());
    global().configure(env.as_deref(), &config.snapshot().web_ui.log_level)
}

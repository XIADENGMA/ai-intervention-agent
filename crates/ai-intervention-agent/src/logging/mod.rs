//! Log setup, the ring buffer behind recent-logs, and the runtime log level.

mod dedup;
mod engine;
mod event;
mod level;
mod ring;
mod sanitize;
mod timestamp;

pub use crate::event;
pub use dedup::{DEDUP_MAX_CACHE_SIZE, DEDUP_WINDOW_SECONDS, LogDeduplicator};
pub use engine::{LogEvent, Logging, Source};
pub use event::{EventValue, format_event};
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

//! Log setup, the ring buffer behind recent-logs, and the runtime log level.

mod dedup;
mod sanitize;

pub use dedup::{DEDUP_MAX_CACHE_SIZE, DEDUP_WINDOW_SECONDS, LogDeduplicator};
pub use sanitize::{LogSanitizer, REDACTED, sanitize_log_text};

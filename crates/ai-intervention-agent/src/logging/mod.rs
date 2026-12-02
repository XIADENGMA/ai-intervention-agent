//! Log setup, the ring buffer behind recent-logs, and the runtime log level.

mod sanitize;

pub use sanitize::{LogSanitizer, REDACTED, sanitize_log_text};

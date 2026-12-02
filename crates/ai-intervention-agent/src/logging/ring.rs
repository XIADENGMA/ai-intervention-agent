//! The ring of the most recent WARNING and ERROR lines.

use std::borrow::Cow;
use std::collections::VecDeque;

use serde::Serialize;

use super::level::{self, ERROR, WARNING};
use super::sanitize::LogSanitizer;

/// How many entries the ring holds. It is also the largest `limit` of the recent-logs route.
pub const RING_MAXLEN: usize = 200;

/// The longest message of an entry, in characters. A longer one is cut and ends with `…`.
pub const RING_MESSAGE_MAXLEN: usize = 500;

/// How many entries the server-info resource shows.
pub const RING_SERVER_INFO_LIMIT: usize = 20;

/// How many entries the recent-logs route returns when the request names no limit.
pub const RING_ENDPOINT_DEFAULT_LIMIT: usize = 50;

/// One line in the ring. The fields and their order are the JSON that the routes return.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct LogEntry {
    pub ts_unix: i64,
    pub level_no: i64,
    pub level_name: String,
    pub logger_name: String,
    pub message: String,
}

#[derive(Debug, Default)]
pub(crate) struct LogRing {
    entries: VecDeque<LogEntry>,
}

impl LogRing {
    /// Keeps a line of WARNING or above. Secrets are redacted and the message is cut to
    /// [`RING_MESSAGE_MAXLEN`] characters. Line breaks stay as they are. Only the stderr line is
    /// escaped.
    pub(crate) fn record(&mut self, ts_unix: i64, level_no: i64, logger_name: &str, message: &str) {
        if level_no < WARNING {
            return;
        }
        let sanitized = LogSanitizer.sanitize(message);
        if self.entries.len() == RING_MAXLEN {
            self.entries.pop_front();
        }
        self.entries.push_back(LogEntry {
            ts_unix,
            level_no,
            level_name: level::level_name(level_no).into_owned(),
            logger_name: logger_name.to_owned(),
            message: cut(sanitized),
        });
    }

    /// The newest `limit` entries, oldest first. All of them when `limit` is absent or not
    /// positive.
    pub(crate) fn recent(&self, limit: Option<i64>) -> Vec<LogEntry> {
        let keep = match limit {
            Some(limit) if limit > 0 => usize::try_from(limit).unwrap_or(usize::MAX),
            _ => usize::MAX,
        };
        let skip = self.entries.len().saturating_sub(keep);
        self.entries.iter().skip(skip).cloned().collect()
    }

    /// `(entries of ERROR or above that are not older than cutoff, entries in the ring)`.
    pub(crate) fn error_stats(&self, cutoff_ts_unix: f64) -> (usize, usize) {
        let errors = self
            .entries
            .iter()
            .filter(|entry| entry.level_no >= ERROR && entry.ts_unix as f64 >= cutoff_ts_unix)
            .count();
        (errors, self.entries.len())
    }

    pub(crate) fn clear(&mut self) {
        self.entries.clear();
    }
}

fn cut(message: Cow<'_, str>) -> String {
    match message.char_indices().nth(RING_MESSAGE_MAXLEN) {
        None => message.into_owned(),
        Some((end, _)) => {
            let mut short = String::with_capacity(end + '…'.len_utf8());
            short.push_str(&message[..end]);
            short.push('…');
            short
        }
    }
}

//! The last warnings and errors of this process, for the info resource.
//!
//! A tracing layer copies each WARN and ERROR event into a ring of fixed size. The info
//! resource shows the newest entries next to those of the Web UI process.

use std::collections::VecDeque;
use std::fmt::Debug;
use std::sync::{Arc, Mutex, PoisonError};
use std::time::{SystemTime, UNIX_EPOCH};

use serde_json::{Map, Value, json};
use tracing::field::{Field, Visit};
use tracing::{Event, Level, Subscriber};
use tracing_subscriber::Layer;
use tracing_subscriber::layer::Context;

/// How many entries the ring keeps.
const CAPACITY: usize = 200;
/// Longest message of an entry, in characters. A longer one is cut and ends with an ellipsis.
const MESSAGE_MAX_CHARS: usize = 500;

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct LogEntry {
    pub ts_unix: i64,
    pub level_no: i64,
    pub level_name: &'static str,
    pub logger_name: String,
    pub message: String,
}

impl LogEntry {
    /// The entry as the info resource prints it.
    pub fn to_value(&self) -> Map<String, Value> {
        let Value::Object(map) = json!({
            "ts_unix": self.ts_unix,
            "level_no": self.level_no,
            "level_name": self.level_name,
            "logger_name": self.logger_name,
            "message": self.message,
        }) else {
            return Map::new();
        };
        map
    }
}

#[derive(Default)]
pub struct LogRing {
    entries: Mutex<VecDeque<LogEntry>>,
}

impl LogRing {
    pub fn new() -> Arc<Self> {
        Arc::new(Self::default())
    }

    pub fn push(&self, level: &Level, logger_name: &str, message: &str) {
        let (level_no, level_name) = if *level == Level::ERROR {
            (40, "ERROR")
        } else if *level == Level::WARN {
            (30, "WARNING")
        } else {
            return;
        };
        let message = if message.chars().count() > MESSAGE_MAX_CHARS {
            let mut cut: String = message.chars().take(MESSAGE_MAX_CHARS).collect();
            cut.push('…');
            cut
        } else {
            message.to_owned()
        };
        let ts_unix = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .map_or(0, |elapsed| i64::try_from(elapsed.as_secs()).unwrap_or(0));
        let mut entries = self.entries.lock().unwrap_or_else(PoisonError::into_inner);
        if entries.len() == CAPACITY {
            entries.pop_front();
        }
        entries.push_back(LogEntry {
            ts_unix,
            level_no,
            level_name,
            logger_name: logger_name.to_owned(),
            message,
        });
    }

    /// The newest `limit` entries, oldest first.
    pub fn recent(&self, limit: usize) -> Vec<LogEntry> {
        let entries = self.entries.lock().unwrap_or_else(PoisonError::into_inner);
        let skip = entries.len().saturating_sub(limit);
        entries.iter().skip(skip).cloned().collect()
    }

    /// The layer to install into the tracing subscriber.
    pub fn layer(self: &Arc<Self>) -> RingLayer {
        RingLayer {
            ring: Arc::clone(self),
        }
    }
}

pub struct RingLayer {
    ring: Arc<LogRing>,
}

#[derive(Default)]
struct MessageVisitor {
    message: String,
}

impl Visit for MessageVisitor {
    fn record_debug(&mut self, field: &Field, value: &dyn Debug) {
        if field.name() == "message" {
            self.message = format!("{value:?}");
        }
    }

    fn record_str(&mut self, field: &Field, value: &str) {
        if field.name() == "message" {
            value.clone_into(&mut self.message);
        }
    }
}

impl<S: Subscriber> Layer<S> for RingLayer {
    fn on_event(&self, event: &Event<'_>, _context: Context<'_, S>) {
        let metadata = event.metadata();
        if *metadata.level() > Level::WARN {
            return;
        }
        let mut visitor = MessageVisitor::default();
        event.record(&mut visitor);
        self.ring
            .push(metadata.level(), metadata.target(), &visitor.message);
    }
}

#[cfg(test)]
mod tests {
    use tracing_subscriber::layer::SubscriberExt;

    use super::*;

    #[test]
    fn only_warnings_and_errors_are_kept() {
        let ring = LogRing::new();
        let subscriber = tracing_subscriber::registry().with(ring.layer());
        tracing::subscriber::with_default(subscriber, || {
            tracing::info!(target: "x.y", "quiet");
            tracing::warn!(target: "x.y", "careful {}", 1);
            tracing::error!(target: "x.z", "broken");
        });
        let entries = ring.recent(20);
        let seen: Vec<(&str, &str, &str)> = entries
            .iter()
            .map(|e| (e.level_name, e.logger_name.as_str(), e.message.as_str()))
            .collect();
        assert_eq!(
            seen,
            [("WARNING", "x.y", "careful 1"), ("ERROR", "x.z", "broken")]
        );
        assert_eq!(entries[0].level_no, 30);
        assert_eq!(entries[1].level_no, 40);
    }

    #[test]
    fn the_ring_keeps_the_newest_200_and_cuts_long_messages() {
        let ring = LogRing::new();
        for index in 0..205 {
            ring.push(&Level::WARN, "t", &format!("m{index}"));
        }
        let all = ring.recent(1000);
        assert_eq!(all.len(), 200);
        assert_eq!(all[0].message, "m5");
        let last_two = ring.recent(2);
        assert_eq!(last_two[0].message, "m203");
        assert_eq!(last_two[1].message, "m204");
        ring.push(&Level::ERROR, "t", &"é".repeat(501));
        let cut = ring.recent(1).remove(0).message;
        assert_eq!(cut.chars().count(), 501);
        assert!(cut.ends_with('…'));
        ring.push(&Level::ERROR, "t", &"é".repeat(500));
        assert!(!ring.recent(1)[0].message.ends_with('…'));
    }

    #[test]
    fn an_entry_prints_its_fields_in_the_order_of_the_python_ring() {
        let ring = LogRing::new();
        ring.push(&Level::WARN, "t", "m");
        let value = Value::Object(ring.recent(1)[0].to_value());
        let keys: Vec<&str> = value
            .as_object()
            .map(|map| map.keys().map(String::as_str).collect())
            .unwrap_or_default();
        assert_eq!(
            keys,
            [
                "ts_unix",
                "level_no",
                "level_name",
                "logger_name",
                "message"
            ]
        );
    }
}

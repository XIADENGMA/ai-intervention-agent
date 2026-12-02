//! The events of `GET /api/events` that the page handles.
//!
//! The server also sends `log_level_changed` and `oversize_drop`. No page handles them, so they
//! are not here. Schemas follow `sse_event_schemas.py`. The heartbeat and gap payloads are
//! written by `_format_sse_heartbeat_payload` and `_format_sse_gap_warning_payload`.

use serde::{Deserialize, Serialize};

use crate::task::{TaskStats, TaskStatus};

/// `event:` name of a task change.
pub const TASK_CHANGED: &str = "task_changed";
/// `event:` name of the warning that the server dropped events the client had not seen.
pub const GAP_WARNING: &str = "gap_warning";
/// `event:` name of a configuration change.
pub const CONFIG_CHANGED: &str = "config_changed";
/// `event:` name of the keep-alive that an idle stream sends every 25 seconds.
pub const HEARTBEAT: &str = "heartbeat";

/// A task was created (`old_status` is null), moved, removed, or had its countdown changed.
///
/// With equal `old_status` and `new_status` only the countdown changed. The page reads the list
/// again for every one of these and uses nothing of the payload.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct TaskChanged {
    pub task_id: String,
    pub old_status: Option<TaskStatus>,
    pub new_status: TaskStatus,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub stats: Option<TaskStats>,
}

/// The stream resumed from an event id that the server no longer holds.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct GapWarning {
    pub reason: String,
    pub after_id: u64,
}

/// The configuration changed on disk or through the settings page.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ConfigChanged {
    pub reason: String,
    /// English text for a page that has no translation of its own.
    pub hint: String,
}

/// The keep-alive. The data is `{"ts_unix": <seconds>}`, or `{}` when the clock failed.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct Heartbeat {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub ts_unix: Option<i64>,
}

/// One event of the stream, read from its `event:` name and its `data:` text.
#[derive(Debug, Clone, PartialEq, Serialize)]
#[serde(tag = "event", content = "data", rename_all = "snake_case")]
pub enum SseEvent {
    TaskChanged(TaskChanged),
    GapWarning(GapWarning),
    ConfigChanged(ConfigChanged),
    Heartbeat(Heartbeat),
}

impl SseEvent {
    /// Read the data text of an event. A name that the page does not handle gives `Ok(None)`.
    ///
    /// Data that is not valid JSON, or lacks a required key, is an error. The page still acts on
    /// the event name in that case, so a caller must not drop the event because of the error.
    pub fn parse(name: &str, data: &str) -> Result<Option<Self>, serde_json::Error> {
        let event = match name {
            TASK_CHANGED => Self::TaskChanged(serde_json::from_str(data)?),
            GAP_WARNING => Self::GapWarning(serde_json::from_str(data)?),
            CONFIG_CHANGED => Self::ConfigChanged(serde_json::from_str(data)?),
            HEARTBEAT => Self::Heartbeat(serde_json::from_str(data)?),
            _ => return Ok(None),
        };
        Ok(Some(event))
    }

    /// The `event:` name of this event.
    pub fn name(&self) -> &'static str {
        match self {
            Self::TaskChanged(_) => TASK_CHANGED,
            Self::GapWarning(_) => GAP_WARNING,
            Self::ConfigChanged(_) => CONFIG_CHANGED,
            Self::Heartbeat(_) => HEARTBEAT,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_new_task_has_no_old_status() {
        let data = r#"{"task_id":"t","old_status":null,"new_status":"pending"}"#;
        let event = SseEvent::parse(TASK_CHANGED, data).unwrap().unwrap();
        let SseEvent::TaskChanged(changed) = event else {
            panic!("not a task_changed event");
        };
        assert_eq!(changed.old_status, None);
        assert_eq!(changed.new_status, TaskStatus::Pending);
        assert_eq!(changed.stats, None);
    }

    #[test]
    fn an_empty_heartbeat_is_still_a_heartbeat() {
        let event = SseEvent::parse(HEARTBEAT, "{}").unwrap().unwrap();
        assert_eq!(event, SseEvent::Heartbeat(Heartbeat { ts_unix: None }));
    }

    #[test]
    fn an_event_that_no_page_handles_is_not_an_error() {
        assert_eq!(SseEvent::parse("oversize_drop", "{}").unwrap(), None);
        assert_eq!(SseEvent::parse("", "").unwrap(), None);
    }

    #[test]
    fn broken_data_is_an_error_and_not_a_guess() {
        assert!(SseEvent::parse(TASK_CHANGED, "not json").is_err());
        assert!(SseEvent::parse(GAP_WARNING, "{}").is_err());
    }

    #[test]
    fn the_name_of_an_event_is_the_name_it_was_read_from() {
        for (name, data) in [
            (
                TASK_CHANGED,
                r#"{"task_id":"t","old_status":null,"new_status":"active"}"#,
            ),
            (GAP_WARNING, r#"{"reason":"history_evicted","after_id":3}"#),
            (CONFIG_CHANGED, r#"{"reason":"r","hint":"h"}"#),
            (HEARTBEAT, r#"{"ts_unix":1}"#),
        ] {
            let event = SseEvent::parse(name, data).unwrap().unwrap();
            assert_eq!(event.name(), name);
        }
    }
}

//! The values that the page keeps between events: what the `window.*` globals of
//! `multi_task.js:2-142` held.
//!
//! Some of these types belong to a later slice and exist here only so that [`crate::AppCtx`] can
//! name them. Each one says which slice owns it. When that slice lands, it replaces the type in
//! this file with a `pub use` of its own, and no field of `AppCtx` changes.

use std::collections::HashMap;
use std::fmt;

use serde::{Deserialize, Serialize};

/// The id of a task. The server makes it, and the page only compares and prints it.
#[derive(Debug, Clone, PartialEq, Eq, Hash, PartialOrd, Ord, Default, Serialize, Deserialize)]
#[serde(transparent)]
pub struct TaskId(String);

impl TaskId {
    pub fn new(id: impl Into<String>) -> Self {
        Self(id.into())
    }

    pub fn as_str(&self) -> &str {
        &self.0
    }
}

impl fmt::Display for TaskId {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(&self.0)
    }
}

impl From<&str> for TaskId {
    fn from(id: &str) -> Self {
        Self::new(id)
    }
}

/// A task as the list read gives it. Slice S2 replaced the stand-in of the foundation with the
/// wire type, so every slice reads the fields that the server writes, with their real types: a
/// countdown is whole seconds, the status is an enum.
pub use aiia_types::Task;

/// The state of the task stream, as the status dot shows it. Owner: `ui-live`.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum ConnState {
    Connected,
    Reconnecting,
    #[default]
    Disconnected,
}

impl ConnState {
    /// The word that `#sse-status-indicator` carries, as the script writes it.
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::Connected => "connected",
            Self::Reconnecting => "reconnecting",
            Self::Disconnected => "disconnected",
        }
    }
}

impl From<aiia_ui_core::backoff::SseStatus> for ConnState {
    fn from(status: aiia_ui_core::backoff::SseStatus) -> Self {
        use aiia_ui_core::backoff::SseStatus;
        match status {
            SseStatus::Connected => Self::Connected,
            SseStatus::Reconnecting => Self::Reconnecting,
            SseStatus::Disconnected => Self::Disconnected,
        }
    }
}

/// The three theme choices of `theme.js`. Owner: slice S10.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum Theme {
    #[default]
    Auto,
    Light,
    Dark,
}

impl Theme {
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::Auto => "auto",
            Self::Light => "light",
            Self::Dark => "dark",
        }
    }
}

/// What `settings-manager.js` keeps. The page holds the server's answers and its own local
/// values apart, as raw JSON, until slice S9 types them.
#[derive(Debug, Clone, PartialEq, Default)]
pub struct Settings {
    /// Answers of `GET /api/get-notification-config` and `GET /api/get-feedback-prompts`.
    pub server: Option<serde_json::Value>,
    /// The `ai-intervention-agent-settings` entry of `localStorage`.
    pub local: Option<serde_json::Value>,
}

/// A toast that is waiting or showing. The status line of this crate writes the single
/// `#_aiia-toast` pill itself, as the old script does, and this list is for slices that want to
/// show their own.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Toast {
    pub message: String,
    pub duration_ms: u32,
}

/// The text that the unsent bar offers back. Owner: slice S3.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Unsent {
    pub text: String,
}

/// Tasks that arrived while the user was busy: `pendingNewTaskCount` and
/// `pendingNewTaskSummary`. Owner: slice S3.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct NewTaskHintState {
    pub count: u32,
    pub summary: String,
}

/// An image the user picked. Owner: slice S6, which adds the file handle and the preview state.
#[derive(Debug, Clone, PartialEq, Default)]
pub struct ImageItem {
    pub id: String,
    pub name: String,
    pub size: u64,
    pub original_size: u64,
    /// The picture as a data URL, once it is read and shrunk.
    pub base64: Option<String>,
    pub timestamp: f64,
    pub last_modified: f64,
}

/// What the composer holds for a task that is not on screen. Owner: slice S3.
#[derive(Debug, Clone, PartialEq, Default)]
pub struct ComposerSnapshot {
    pub text: String,
    pub options: Vec<bool>,
    pub images: Vec<ImageItem>,
}

/// The options of a task and which of them the details marked as recommended
/// (`taskOptionSets`).
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct OptionSet {
    pub options: Vec<String>,
    pub defaults: Vec<bool>,
}

/// The countdown of a task that is not the one on screen (`taskCountdowns`). Owner: slice S4.
#[derive(Debug, Clone, Copy, PartialEq, Default)]
pub struct CountdownRecord {
    pub remaining: f64,
    pub timeout: f64,
}

/// Everything the page keeps for one task. One record replaces the eight maps keyed by task id
/// in `multi_task.js:2-142`: `taskDeadlines`, `taskCountdowns`, `taskTextareaContents`,
/// `taskOptionsStates`, `taskOptionSets`, `taskImages`, `autoSubmitAttempted` and
/// `__aiiaTypingAutoExtendBlocked`.
#[derive(Debug, Clone, PartialEq, Default)]
pub struct TaskLocal {
    /// The text of the composer, parked while another task is on screen.
    pub text: Option<String>,
    /// Which option boxes were ticked.
    pub options_state: Option<Vec<bool>>,
    pub option_set: Option<OptionSet>,
    pub images: Vec<ImageItem>,
    /// Absolute server time in seconds at which the task times out.
    pub deadline: Option<f64>,
    pub countdown: Option<CountdownRecord>,
    /// The automatic submit has been tried for this task.
    pub auto_submit_attempted: bool,
    /// The server refused more typing extensions (422 `extends_limit_reached`).
    pub extend_blocked: bool,
}

/// The records of all tasks.
pub type PerTask = HashMap<TaskId, TaskLocal>;

/// When and in which task somebody last typed, and the gate of the automatic extension that
/// typing causes: `lastFeedbackTypingAtMs`, `lastFeedbackTypingTaskId`,
/// `__aiiaTypingAutoExtendInFlight` and `__aiiaTypingAutoExtendNextAtMs`. It is not reactive on
/// purpose, because a keystroke must not wake any effect.
#[derive(Debug, Clone, PartialEq, Default)]
pub struct TypingStamp {
    pub last_typing_at_ms: f64,
    pub last_typing_task: Option<TaskId>,
    pub extend_in_flight: bool,
    pub extend_next_at_ms: f64,
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_task_reads_the_fields_the_page_uses_and_ignores_the_rest() {
        let task: Task = serde_json::from_str(
            r##"{"task_id":"probe-1","status":"active","deadline":1796184696.97,
                "auto_resubmit_timeout":120,"remaining_time":119,"prompt":"# one",
                "feedback_placeholder":"Say it","header_label":"Probe","iteration_label":null,
                "created_at":"x","extends_used":0,"loop_id":null}"##,
        )
        .unwrap();
        assert_eq!(task.task_id, "probe-1");
        assert_eq!(task.deadline, Some(1796184696.97));
        assert_eq!(task.header_label.as_deref(), Some("Probe"));
        assert_eq!(task.iteration_label, None);
    }

    #[test]
    fn a_task_id_prints_and_compares_as_its_text() {
        let id = TaskId::from("a-b");
        assert_eq!(id.to_string(), "a-b");
        assert_eq!(id.as_str(), "a-b");
        assert_eq!(id, TaskId::new(String::from("a-b")));
        let json = serde_json::to_string(&id).unwrap();
        assert_eq!(json, r#""a-b""#);
    }

    #[test]
    fn the_status_words_are_the_ones_of_the_script() {
        assert_eq!(ConnState::default().as_str(), "disconnected");
        assert_eq!(ConnState::Connected.as_str(), "connected");
        assert_eq!(ConnState::Reconnecting.as_str(), "reconnecting");
        assert_eq!(Theme::default().as_str(), "auto");
        assert_eq!(Theme::Dark.as_str(), "dark");
        assert_eq!(Theme::Light.as_str(), "light");
    }

    #[test]
    fn the_state_of_the_machine_maps_to_the_state_of_the_pill_word_for_word() {
        use aiia_ui_core::backoff::SseStatus;
        for (status, word) in [
            (SseStatus::Connected, "connected"),
            (SseStatus::Reconnecting, "reconnecting"),
            (SseStatus::Disconnected, "disconnected"),
        ] {
            assert_eq!(ConnState::from(status).as_str(), word);
            assert_eq!(
                serde_json::to_value(status).ok(),
                Some(serde_json::Value::from(word)),
                "the machine writes the same word"
            );
        }
    }

    #[test]
    fn a_new_record_holds_nothing() {
        let record = TaskLocal::default();
        assert_eq!(record.text, None);
        assert!(record.images.is_empty());
        assert!(!record.auto_submit_attempted);
        assert!(!record.extend_blocked);
        assert_eq!(TypingStamp::default().last_typing_task, None);
    }
}

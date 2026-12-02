//! The task shapes that the page reads: the list, one task, and the countdown extension.
//!
//! They follow the JSON bodies of `web_ui_routes/task.py` and `docs/rust-rewrite/frontend/api-usage.md`.
//! The server keeps its own types under `tasks/`, so these are the page's view of the wire. A body
//! that the oracle recorded must read into these types and write back to the same JSON.

use serde::{Deserialize, Serialize};
use serde_json::Value;

/// Where a task is in its life, in the words of the API.
///
/// A queue stores `pending`, `active` and `completed`. `removed` only shows up in events. A word
/// that this build does not know reads as `Unknown`, so a newer server does not break an older page.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum TaskStatus {
    Pending,
    Active,
    Completed,
    Removed,
    #[default]
    #[serde(other)]
    Unknown,
}

impl TaskStatus {
    /// The lower-case word of the API. `Unknown` has no word of its own, so it gives `unknown`.
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Pending => "pending",
            Self::Active => "active",
            Self::Completed => "completed",
            Self::Removed => "removed",
            Self::Unknown => "unknown",
        }
    }
}

/// Task counts by state. The `stats` field of the list and of a `task_changed` event.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct TaskStats {
    pub total: u32,
    pub pending: u32,
    pub active: u32,
    pub completed: u32,
    /// The queue's `max_tasks`, which only unanswered tasks count against.
    pub max: u32,
}

/// One entry of `GET /api/tasks`.
///
/// The server writes every key and uses `null` for a label that is not set, so the optional
/// fields serialize as `null` and not as a missing key. `prompt` holds the first 100 characters.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
pub struct Task {
    pub task_id: String,
    #[serde(default)]
    pub status: TaskStatus,
    #[serde(default)]
    pub prompt: String,
    #[serde(default)]
    pub created_at: Option<String>,
    /// The countdown length in seconds. Zero means that no countdown runs.
    #[serde(default)]
    pub auto_resubmit_timeout: Option<i64>,
    #[serde(default)]
    pub remaining_time: Option<i64>,
    /// Server wall time in seconds at which the countdown ends.
    #[serde(default)]
    pub deadline: Option<f64>,
    #[serde(default)]
    pub extends_used: Option<u32>,
    #[serde(default)]
    pub extends_max: Option<u32>,
    #[serde(default)]
    pub feedback_placeholder: Option<String>,
    #[serde(default)]
    pub header_label: Option<String>,
    #[serde(default)]
    pub loop_id: Option<String>,
    #[serde(default)]
    pub loop_objective: Option<String>,
    #[serde(default)]
    pub loop_phase: Option<String>,
    #[serde(default)]
    pub success_criteria: Option<String>,
    #[serde(default)]
    pub iteration_label: Option<String>,
}

/// The answer of `GET /api/tasks`. A failure carries `success: false` and `error` only.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
pub struct TasksResponse {
    pub success: bool,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub tasks: Option<Vec<Task>>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub stats: Option<TaskStats>,
    /// Server wall time in seconds. The page keeps the offset to its own clock.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub server_time: Option<f64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub error: Option<String>,
}

/// The `task` object of `GET /api/tasks/{id}`: the whole prompt, the options and the answer.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
pub struct TaskDetail {
    pub task_id: String,
    #[serde(default)]
    pub status: TaskStatus,
    #[serde(default)]
    pub prompt: String,
    #[serde(default)]
    pub predefined_options: Option<Vec<String>>,
    #[serde(default)]
    pub predefined_options_defaults: Option<Vec<bool>>,
    #[serde(default)]
    pub created_at: Option<String>,
    #[serde(default)]
    pub auto_resubmit_timeout: Option<i64>,
    #[serde(default)]
    pub remaining_time: Option<i64>,
    #[serde(default)]
    pub deadline: Option<f64>,
    /// The stored answer of a finished task. The page never reads it, so it stays opaque.
    #[serde(default)]
    pub result: Option<Value>,
    #[serde(default)]
    pub feedback_placeholder: Option<String>,
    #[serde(default)]
    pub header_label: Option<String>,
    #[serde(default)]
    pub loop_id: Option<String>,
    #[serde(default)]
    pub loop_objective: Option<String>,
    #[serde(default)]
    pub loop_phase: Option<String>,
    #[serde(default)]
    pub success_criteria: Option<String>,
    #[serde(default)]
    pub iteration_label: Option<String>,
}

/// The answer of `GET /api/tasks/{id}`. An unknown task gives `success: false` and `error`.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
pub struct TaskDetailResponse {
    pub success: bool,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub server_time: Option<f64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub task: Option<TaskDetail>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub error: Option<String>,
}

/// Why the page asks for more time. The server counts only `manual` against the limit of three.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum ExtendReason {
    Manual,
    Typing,
}

/// The body of `POST /api/tasks/{id}/extend`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ExtendRequest {
    pub seconds: i64,
    pub reason: ExtendReason,
}

/// The answer of `POST /api/tasks/{id}/extend`, whether it worked or not.
///
/// A refusal answers with `success: false`, a `code` such as `extends_limit_reached` (HTTP 422)
/// or `invalid_seconds` (HTTP 400), and the counts. An unknown task answers with `error` only.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
pub struct ExtendResult {
    pub success: bool,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub code: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub error: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub extends_used: Option<u32>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub extends_max: Option<u32>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub new_remaining_time: Option<i64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub new_auto_resubmit_timeout: Option<i64>,
}

impl ExtendResult {
    /// The code that stops further typing extensions of a task.
    pub const LIMIT_REACHED: &'static str = "extends_limit_reached";

    /// True when the server refused because the task has used all its extensions.
    pub fn is_limit_reached(&self) -> bool {
        !self.success && self.code.as_deref() == Some(Self::LIMIT_REACHED)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn a_status_word_that_is_not_known_reads_as_unknown() {
        let status: TaskStatus = serde_json::from_value(json!("archived")).unwrap();
        assert_eq!(status, TaskStatus::Unknown);
        let status: TaskStatus = serde_json::from_value(json!("completed")).unwrap();
        assert_eq!(status, TaskStatus::Completed);
    }

    #[test]
    fn a_task_without_labels_keeps_them_as_null() {
        let wire = json!({"task_id": "t", "status": "pending", "prompt": "p", "created_at": null,
            "auto_resubmit_timeout": 60, "remaining_time": 60, "deadline": 1.5,
            "extends_used": 0, "extends_max": 3, "feedback_placeholder": null,
            "header_label": null, "loop_id": null, "loop_objective": null, "loop_phase": null,
            "success_criteria": null, "iteration_label": null});
        let task: Task = serde_json::from_value(wire.clone()).unwrap();
        assert_eq!(task.header_label, None);
        assert_eq!(serde_json::to_value(&task).unwrap(), wire);
    }

    #[test]
    fn an_extend_request_writes_its_keys_in_the_order_the_page_does() {
        let body = ExtendRequest {
            seconds: 60,
            reason: ExtendReason::Typing,
        };
        assert_eq!(
            serde_json::to_string(&body).unwrap(),
            r#"{"seconds":60,"reason":"typing"}"#
        );
    }

    #[test]
    fn only_a_refusal_with_the_limit_code_is_the_limit() {
        let refused: ExtendResult = serde_json::from_value(
            json!({"success": false, "code": "extends_limit_reached", "error": "extends_limit_reached"}),
        )
        .unwrap();
        assert!(refused.is_limit_reached());
        let other: ExtendResult =
            serde_json::from_value(json!({"success": false, "code": "invalid_seconds"})).unwrap();
        assert!(!other.is_limit_reached());
        let accepted: ExtendResult = serde_json::from_value(json!({"success": true})).unwrap();
        assert!(!accepted.is_limit_reached());
    }
}

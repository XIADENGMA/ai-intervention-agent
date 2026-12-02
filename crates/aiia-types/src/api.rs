//! The body of a request that the server refused.

use serde::{Deserialize, Serialize};
use serde_json::{Map, Value};

/// What a refusal can carry. Each route family writes a different subset.
///
/// Task routes write `success: false` and `error`, and sometimes `code`. Config routes write
/// `status: "error"` and `message`. A refused submit writes all four. The rate limiter writes
/// `error` only. A key that no route family uses today stays in `extra`.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
pub struct ApiError {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub success: Option<bool>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub status: Option<String>,
    /// Fixed text of the server, or a machine word such as `task_already_answered`.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub error: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub code: Option<String>,
    /// Text for the user. The page shows it for a refused submit.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub message: Option<String>,
    #[serde(flatten)]
    pub extra: Map<String, Value>,
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn a_refused_submit_reads_with_all_four_keys() {
        let wire = json!({"error": "task_already_answered", "message": "Already answered.",
            "status": "error", "success": false});
        let error: ApiError = serde_json::from_value(wire.clone()).unwrap();
        assert_eq!(error.error.as_deref(), Some("task_already_answered"));
        assert_eq!(error.success, Some(false));
        assert_eq!(serde_json::to_value(&error).unwrap(), wire);
    }

    #[test]
    fn a_key_that_no_route_uses_yet_stays_in_extra() {
        let wire =
            json!({"error": "invalid_value", "fields": ["frontend_countdown"], "status": "error"});
        let error: ApiError = serde_json::from_value(wire.clone()).unwrap();
        assert_eq!(error.extra["fields"], json!(["frontend_countdown"]));
        assert_eq!(serde_json::to_value(&error).unwrap(), wire);
    }
}

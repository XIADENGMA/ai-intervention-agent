//! The feedback payload that the Web UI hands to the MCP tool. Port of `feedback_types.py`.
//!
//! Python declares these as `TypedDict(total=False)`, which nothing enforces at run time. A
//! stored task can hold other keys, so both types keep the keys they do not know.

use serde::{Deserialize, Serialize};
use serde_json::{Map, Value};

/// One image block of a feedback answer.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
pub struct FeedbackImage {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub data: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub filename: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub size: Option<u64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub content_type: Option<String>,
    #[serde(default, rename = "mimeType", skip_serializing_if = "Option::is_none")]
    pub mime_type_camel: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub mime_type: Option<String>,
    #[serde(flatten)]
    pub extra: Map<String, Value>,
}

/// The answer that `/api/feedback` returns for a finished task.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
pub struct FeedbackResult {
    pub user_input: String,
    pub selected_options: Vec<String>,
    pub images: Vec<FeedbackImage>,
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn an_image_keeps_the_keys_it_does_not_know() {
        let wire = json!({"data": "QUJD", "mimeType": "image/png", "custom": [1, 2]});
        let image: FeedbackImage = serde_json::from_value(wire.clone()).unwrap();
        assert_eq!(image.mime_type_camel.as_deref(), Some("image/png"));
        assert_eq!(serde_json::to_value(&image).unwrap(), wire);
    }
}

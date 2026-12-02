//! What the two submit routes answer when the queue takes no answer, and when the request holds
//! none. Port of `web_ui_routes/_task_answer.py`.
//!
//! The queue answers `false` both for a task that is gone and for a task that already has an
//! answer. The routes tell the two apart by whether the task is still there, and the
//! decision is made here once. Texts that Python takes from the i18n catalog are passed in by
//! the caller, which owns the catalog.

use serde_json::{Value, json};

use super::queue::TaskQueue;

/// The fields of a form that make up an answer. The first-party clients always send both, empty
/// when there is nothing to send. Besides these, a file in a field named `image_*` is an answer.
pub const ANSWER_FIELDS: [&str; 2] = ["feedback_text", "selected_options"];

/// Upload fields that carry an image start with this. `_upload_helpers.IMAGE_FIELD_PREFIX`
/// has the same value, and the image reader accepts no other field.
pub const IMAGE_FIELD_PREFIX: &str = "image_";

/// The catalog key of the text that goes with [`no_answer_body`].
pub const INVALID_BODY_MESSAGE_KEY: &str = "feedback.bodyMustBeForm";

/// The HTTP status of a request that holds no answer.
pub const NO_ANSWER_STATUS: u16 = 400;

/// Why the queue did not take an answer.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum AnswerRefusal {
    /// The caller closed the task, the user closed it elsewhere, or the cleanup removed it.
    TaskNotFound,
    /// Two clients submitted at once, a double click, or the countdown met a manual submit. The
    /// first answer counts and the later one did not reach the agent.
    AlreadyAnswered,
}

impl AnswerRefusal {
    pub fn status(self) -> u16 {
        match self {
            Self::TaskNotFound => 404,
            Self::AlreadyAnswered => 409,
        }
    }

    /// The catalog key of the `message` of [`AnswerRefusal::body`], when it has one.
    pub fn message_key(self) -> Option<&'static str> {
        match self {
            Self::TaskNotFound => None,
            Self::AlreadyAnswered => Some("feedback.alreadyAnswered"),
        }
    }

    /// The response body. The 409 body has the envelope of the 413 one: `status` and `message`
    /// from the OpenAPI schema, `success` for the task routes, and the reason in `error`. The
    /// 404 body has only `success` and `error`, and `message` does not appear in it.
    pub fn body(self, message: &str) -> Value {
        match self {
            Self::TaskNotFound => json!({"success": false, "error": "任务不存在"}),
            Self::AlreadyAnswered => json!({
                "success": false,
                "status": "error",
                "error": "task_already_answered",
                "message": message,
            }),
        }
    }
}

/// The refusal to answer with after `complete_task` returned an error. The task is looked up
/// again, outside the lock. When the cleanup removes it between the two reads, a 409 becomes
/// a 404. The answer was not taken in either case.
pub fn refused_answer(queue: &TaskQueue, task_id: &str) -> AnswerRefusal {
    if queue.get_task(task_id).is_none() {
        AnswerRefusal::TaskNotFound
    } else {
        AnswerRefusal::AlreadyAnswered
    }
}

/// Whether a form request holds an answer: a field `feedback_text` or `selected_options`, or
/// an uploaded file in a field named `image_*`.
///
/// Only the presence of a field counts, not its value: `feedback_text=` is an empty answer
/// that the user chose to send. A file under another field name is not an answer.
pub fn request_holds_an_answer<'a>(
    file_fields: impl IntoIterator<Item = &'a str>,
    form_fields: impl IntoIterator<Item = &'a str>,
) -> bool {
    file_fields
        .into_iter()
        .any(|name| name.starts_with(IMAGE_FIELD_PREFIX))
        || form_fields
            .into_iter()
            .any(|name| ANSWER_FIELDS.contains(&name))
}

/// The `400 invalid_body` body for a request that holds no answer. It has the envelope of the
/// 409 body. `message` is the catalog text for [`INVALID_BODY_MESSAGE_KEY`].
pub fn no_answer_body(message: &str) -> Value {
    json!({
        "success": false,
        "status": "error",
        "error": "invalid_body",
        "message": message,
    })
}

//! `POST /api/update`: put a prompt on the single-task page.
//!
//! The body is a JSON object with `prompt` and, optionally, `predefined_options`, `task_id` and
//! `auto_resubmit_timeout`. The page state is replaced as a whole and a waiting answer is dropped.

use axum::extract::{Extension, Request, State};
use axum::http::StatusCode;
use axum::response::Response;
use axum::routing::{MethodRouter, post};
use serde_json::{Map, Value, json};

use crate::config::network::validate_auto_resubmit_timeout;
use crate::config::pyrepr::py_str;
use crate::mcp::options::MAX_MESSAGE_LENGTH;
use crate::pycompat::strip;
use crate::web::answers::request_text;
use crate::web::countdown::{default_auto_resubmit_timeout, int_from_value};
use crate::web::environ::RequestFacts;
use crate::web::errors;
use crate::web::limiter::{Policy, limited};
use crate::web::routes::json_body::{GetJsonError, get_json, payload_too_large};
use crate::web::state::AppState;

pub(super) const PATH: &str = "/api/update";

/// The longest option, in characters. A longer one is cut and ends in `...`.
const OPTION_MAX_CHARS: usize = 500;

const TRUNCATION_MARK: &str = "...";

pub(super) fn route() -> MethodRouter<AppState> {
    limited(post(update_content), Policy::Default)
}

/// `update_content`. The route has no limit of its own, so the default limits apply.
async fn update_content(
    State(state): State<AppState>,
    Extension(facts): Extension<RequestFacts>,
    req: Request,
) -> Response {
    let rejection = |error: &str, key: &str| {
        errors::json(
            StatusCode::BAD_REQUEST,
            &json!({
                "status": "error",
                "error": error,
                "message": request_text(&state, &facts, key),
            }),
        )
    };
    let data = match get_json(req.into_body(), &facts).await {
        Ok(Value::Object(data)) => data,
        Ok(_) => return rejection("invalid_body", "feedback.bodyMustBeObject"),
        Err(GetJsonError::TooLarge) => return payload_too_large(&state, &facts),
        Err(GetJsonError::Unreadable) => {
            return rejection("invalid_json", "feedback.bodyMustBeJson");
        }
    };

    let Some(prompt) = data.get("prompt") else {
        return rejection("missing_field", "feedback.missingPrompt");
    };
    let Value::String(prompt) = prompt else {
        return rejection("invalid_field_type", "feedback.promptMustBeString");
    };
    let prompt = if prompt.chars().count() > MAX_MESSAGE_LENGTH {
        tracing::warn!(
            "the prompt of /api/update is too long: {} characters, the first {MAX_MESSAGE_LENGTH} \
             are kept and an ellipsis is added",
            prompt.chars().count()
        );
        let head: String = prompt.chars().take(MAX_MESSAGE_LENGTH).collect();
        format!("{head}{TRUNCATION_MARK}")
    } else {
        prompt.clone()
    };

    let options = match data.get("predefined_options") {
        None | Some(Value::Null) => Vec::new(),
        Some(Value::Array(items)) => clean_options(items),
        Some(_) => return rejection("invalid_field_type", "feedback.optionsMustBeArray"),
    };
    let task_id = task_id_of(&data);

    let default_timeout = default_auto_resubmit_timeout(&state.config.snapshot());
    let timeout_explicit = data.contains_key("auto_resubmit_timeout");
    let timeout = match data.get("auto_resubmit_timeout") {
        Some(raw) => match int_from_value(raw) {
            Some(timeout) => timeout,
            None => return rejection("invalid_field_value", "feedback.timeoutMustBeInt"),
        },
        None => default_timeout,
    };
    let timeout = validate_auto_resubmit_timeout(timeout);

    let has_content = !strip(&prompt).is_empty();
    {
        let mut page = state.single_task.lock();
        page.current_prompt = prompt.clone();
        page.current_options = options.clone();
        page.current_options_defaults = Vec::new();
        page.current_task_id = task_id.clone();
        page.current_auto_resubmit_timeout = timeout;
        page.timeout_explicit = timeout_explicit;
        page.has_content = has_content;
        page.feedback_result = None;
    }
    errors::json(
        StatusCode::OK,
        &json!({
            "status": "success",
            "message": request_text(&state, &facts, "feedback.contentUpdated"),
            "prompt": prompt,
            "prompt_html": "",
            "predefined_options": options,
            "predefined_options_defaults": [],
            "task_id": task_id,
            "auto_resubmit_timeout": timeout,
            "has_content": has_content,
        }),
    )
}

/// The options of the request: the strings, stripped, without the blank ones. An option over
/// [`OPTION_MAX_CHARS`] characters is cut and ends in `...`. Repeats stay.
fn clean_options(items: &[Value]) -> Vec<String> {
    items
        .iter()
        .filter_map(Value::as_str)
        .map(strip)
        .filter(|option| !option.is_empty())
        .map(|option| {
            if option.chars().count() > OPTION_MAX_CHARS {
                let head: String = option.chars().take(OPTION_MAX_CHARS).collect();
                format!("{head}{TRUNCATION_MARK}")
            } else {
                option.to_owned()
            }
        })
        .collect()
}

/// The task id of the page: stripped, and `None` when it is missing, `null` or blank. A value
/// that is not a string is read as its `str()`.
fn task_id_of(data: &Map<String, Value>) -> Option<String> {
    let text = match data.get("task_id") {
        None | Some(Value::Null) => return None,
        Some(Value::String(text)) => text.clone(),
        Some(other) => py_str(other),
    };
    let text = strip(&text);
    (!text.is_empty()).then(|| text.to_owned())
}

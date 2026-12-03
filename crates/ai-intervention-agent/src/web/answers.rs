//! What the two routes that take an answer share. Port of `_task_answer.py` and of the helpers at
//! the top of `web_ui_routes/feedback.py`.
//!
//! `POST /api/tasks/<id>/submit` and `POST /api/submit` end in `TaskQueue::complete_task`. The
//! queue answers only that it did not take the answer. This module tells the cause from the task
//! that is still in the queue or not, and it says what a request without an answer gets.

use std::collections::HashSet;

use axum::http::StatusCode;
use axum::response::Response;
use serde_json::Value;

use crate::config::pyrepr::py_str;
use crate::i18n::{detect_request_lang, get_locale_message};
use crate::mcp::options::MAX_STORED_OPTION_LENGTH;
use crate::pycompat::strip;
use crate::tasks::answer::{
    AnswerRefusal, INVALID_BODY_MESSAGE_KEY, no_answer_body, refused_answer,
};
use crate::web::environ::RequestFacts;
use crate::web::errors;
use crate::web::json::loads_bounded_str;
use crate::web::state::AppState;
use crate::web::uploads::form::ParsedForm;

/// The most options that `_sanitize_selected_options` keeps.
const MAX_SELECTED_OPTIONS: usize = 50;

/// How much of a name or a content type the log of a refused request shows.
const LOGGED_CHARS: usize = 80;
const LOGGED_FIELD_CHARS: usize = 40;
const LOGGED_FIELDS: usize = 5;

/// `_sanitize_selected_options`: the strings that were ticked, whatever the client sent. Anything
/// that is not a list is no selection. An item that is not text is read as `str(item)`. Items are
/// stripped, and empty ones, ones over `MAX_STORED_OPTION_LENGTH` characters and repeats are
/// dropped. The list stops at 50.
pub fn sanitize_selected_options(raw: &Value) -> Vec<String> {
    let Value::Array(items) = raw else {
        return Vec::new();
    };
    let mut seen: HashSet<String> = HashSet::new();
    let mut cleaned: Vec<String> = Vec::new();
    for item in items {
        if item.is_null() {
            continue;
        }
        let text = py_str(item);
        let item = strip(&text);
        if item.is_empty()
            || item.chars().count() > MAX_STORED_OPTION_LENGTH
            || !seen.insert(item.to_owned())
        {
            continue;
        }
        cleaned.push(item.to_owned());
        if cleaned.len() >= MAX_SELECTED_OPTIONS {
            break;
        }
    }
    cleaned
}

/// `_selected_options_from_form`: [`sanitize_selected_options`] of a form field that carries a
/// JSON array. A value that is not readable JSON means that nothing was selected.
pub fn selected_options_from_form(raw: &str) -> Vec<String> {
    loads_bounded_str(raw).map_or_else(|_| Vec::new(), |parsed| sanitize_selected_options(&parsed))
}

/// The language of the answer: `Accept-Language`, then the setting of the page, then English.
pub fn request_lang(state: &AppState, facts: &RequestFacts) -> &'static str {
    detect_request_lang(
        facts.view.header("accept-language"),
        &state.config.snapshot().web_ui.language,
    )
}

/// `msg(key)`: the text of `key` in the language of the request.
pub fn request_text(state: &AppState, facts: &RequestFacts, key: &str) -> String {
    get_locale_message(key, request_lang(state, facts), &[])
}

/// `refused_answer_response`: the answer when `complete_task` did not take the answer. A task
/// that is gone is a `404`. A task that is still there has an answer already, and that is a
/// `409` with the envelope of the `413`.
///
/// The queue is read after the call that refused, so a task that the cleanup removed in between
/// turns the `409` into a `404`. Neither took the answer.
pub fn refused_answer_response(state: &AppState, facts: &RequestFacts, task_id: &str) -> Response {
    let refusal = refused_answer(&state.tasks, task_id);
    let message = refusal
        .message_key()
        .map(|key| request_text(state, facts, key))
        .unwrap_or_default();
    let status = match refusal {
        AnswerRefusal::TaskNotFound => StatusCode::NOT_FOUND,
        AnswerRefusal::AlreadyAnswered => StatusCode::CONFLICT,
    };
    errors::json(status, &refusal.body(&message))
}

/// `no_answer_response`: the `400` for a form that holds no answer. `task_id` is given only when
/// the caller knows that the task exists. The log names the content type and the fields of the
/// files, and never a value.
pub fn no_answer_response(
    state: &AppState,
    facts: &RequestFacts,
    task_id: Option<&str>,
    form: &ParsedForm,
) -> Response {
    let subject = task_id.map_or_else(
        || "submission".to_owned(),
        |id| format!("submission of task {id}"),
    );
    let content_type: String = facts
        .view
        .header("content-type")
        .unwrap_or("")
        .chars()
        .take(LOGGED_CHARS)
        .collect();
    let file_fields: Vec<String> = form
        .files
        .names()
        .flatten()
        .take(LOGGED_FIELDS)
        .map(|name| name.chars().take(LOGGED_FIELD_CHARS).collect())
        .collect();
    tracing::warn!(
        "the {subject} holds no answer and was refused | content_type={content_type:?} \
         content_length={:?} file_fields={file_fields:?}",
        facts.view.content_length()
    );
    errors::json(
        StatusCode::BAD_REQUEST,
        &no_answer_body(&request_text(state, facts, INVALID_BODY_MESSAGE_KEY)),
    )
}

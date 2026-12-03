//! What the settings routes share: the language of an answer, and the answer when a route fails.

use axum::http::StatusCode;
use axum::response::Response;
use serde_json::json;
use tokio::task::JoinError;

use crate::i18n::{detect_request_lang, get_locale_message};
use crate::web::environ::RequestFacts;
use crate::web::errors;
use crate::web::state::AppState;

/// `msg()`: the language of the request is its `Accept-Language`, then the setting
/// `web_ui.language`, then English. The setting is read now, as Python reads it for each text.
pub(super) fn language(state: &AppState, facts: &RequestFacts) -> &'static str {
    detect_request_lang(
        facts.view.header("accept-language"),
        &state.config.snapshot().web_ui.language,
    )
}

/// The `500` of a route whose work failed, with the text of `key`.
pub(super) fn failure(lang: &str, key: &str) -> Response {
    errors::json(
        StatusCode::INTERNAL_SERVER_ERROR,
        &json!({
            "status": "error",
            "message": get_locale_message(key, lang, &[]),
        }),
    )
}

/// The result of work on a blocking thread, or a note in the log when that thread panicked.
/// A panic is Python's uncaught exception: the route answers with its failure text.
pub(super) fn joined<T>(work: Result<T, JoinError>, what: &str) -> Option<T> {
    match work {
        Ok(done) => Some(done),
        Err(error) => {
            tracing::error!("{what} failed: {error}");
            None
        }
    }
}

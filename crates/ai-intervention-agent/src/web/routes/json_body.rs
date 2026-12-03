//! `request.get_json(silent=False)`, for the routes that word the answer to a bad body
//! themselves. The shared extractors of `web::body` use the wording of `require_json_object`.

use axum::body::Body;
use axum::response::Response;
use serde_json::Value;

use crate::web::answers::request_lang;
use crate::web::body::{BodyError, is_json_content_type, read_body, request_too_large_response};
use crate::web::environ::RequestFacts;
use crate::web::json::loads_bounded;
use crate::web::state::AppState;

/// Why the body is not a JSON value.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum GetJsonError {
    /// `RequestEntityTooLarge`. Python's routes let it through to the handler of the app, which
    /// answers `413`.
    TooLarge,
    /// Every other failure of `get_json`: a content type that is not JSON, a body that is not
    /// JSON, a client that went away.
    Unreadable,
}

/// The JSON value of the body. The content type must be JSON, and a body is not read when it is
/// not.
pub(super) async fn get_json(body: Body, facts: &RequestFacts) -> Result<Value, GetJsonError> {
    let view = &facts.view;
    if !is_json_content_type(view.header("content-type")) {
        return Err(GetJsonError::Unreadable);
    }
    match read_body(body, view.content_length()).await {
        Ok(bytes) => loads_bounded(&bytes).map_err(|_| GetJsonError::Unreadable),
        Err(BodyError::TooLarge) => Err(GetJsonError::TooLarge),
        Err(BodyError::Disconnected) => Err(GetJsonError::Unreadable),
    }
}

/// The `413` of the app for a body over the limits.
pub(super) fn payload_too_large(state: &AppState, facts: &RequestFacts) -> Response {
    request_too_large_response(
        &facts.view.path,
        facts.view.content_length(),
        request_lang(state, facts),
    )
}

//! The answers that the host routes share.

use axum::http::StatusCode;
use axum::response::Response;
use serde_json::{Value, json};
use tokio::task::JoinError;

use crate::web::errors;

/// `jsonify({"success": False, "error": message}), status`.
pub(super) fn failure(status: StatusCode, message: &str) -> Response {
    errors::json(status, &json!({ "success": false, "error": message }))
}

/// `jsonify(body)` with status 200.
pub(super) fn success(body: &Value) -> Response {
    errors::json(StatusCode::OK, body)
}

/// A blocking task that did not finish, which only a panic causes. Flask answers an exception
/// that no view caught with its generic 500 page, and so does this.
pub(super) fn crashed(route: &str, error: &JoinError) -> Response {
    tracing::error!("{route} stopped on an unexpected error: {error}");
    errors::internal_server_error()
}

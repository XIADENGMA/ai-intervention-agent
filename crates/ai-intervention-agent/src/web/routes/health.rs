//! `GET /api/health`: the probe by which the MCP service knows that the port holds this server.
//!
//! A program that answers 200 to every path does not pass: the service wants `status` to be `ok`.
//! `version` lets it warn when it found another version. An older server has no `version`.

use axum::Router;
use axum::http::StatusCode;
use axum::response::Response;
use serde_json::json;

use super::get;
use crate::web::errors;
use crate::web::limiter::Policy;
use crate::web::state::AppState;

/// `get_project_version()`: the version of this package. Python reads the metadata of the
/// installed package, or the `pyproject.toml` beside the source. Here the build holds it.
pub(super) const VERSION: &str = env!("CARGO_PKG_VERSION");

pub fn routes() -> Router<AppState> {
    Router::new().route("/api/health", get(health, Policy::Default))
}

async fn health() -> Response {
    errors::json(
        StatusCode::OK,
        &json!({ "status": "ok", "version": VERSION }),
    )
}

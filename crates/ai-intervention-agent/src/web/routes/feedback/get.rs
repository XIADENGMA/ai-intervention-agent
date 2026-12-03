//! `GET /api/feedback`: the answer of the single-task page, once.

use axum::extract::State;
use axum::http::StatusCode;
use axum::response::Response;
use axum::routing::MethodRouter;
use serde_json::{Value, json};

use crate::web::errors;
use crate::web::limiter::Policy;
use crate::web::routes::get;
use crate::web::state::AppState;

pub(super) const PATH: &str = "/api/feedback";

pub(super) fn route() -> MethodRouter<AppState> {
    get(get_feedback, Policy::Default)
}

/// `get_feedback`. Reading the answer clears it, so a second call finds none.
async fn get_feedback(State(state): State<AppState>) -> Response {
    let body = match state.single_task.take_feedback() {
        Some(feedback) => json!({ "status": "success", "feedback": Value::Object(feedback) }),
        None => json!({ "status": "waiting", "feedback": null }),
    };
    errors::json(StatusCode::OK, &body)
}

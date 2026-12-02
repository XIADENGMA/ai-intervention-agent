//! `POST /api/tasks/<task_id>/activate`: make a task the one the page shows.
//!
//! Activating the active task again is not an error, because several tabs may switch to the same
//! task at once.

use std::sync::Arc;

use axum::extract::{Path, State};
use axum::http::StatusCode;
use axum::response::Response;
use axum::routing::{MethodRouter, post};
use serde_json::json;

use crate::web::errors;
use crate::web::limiter::{Policy, limited_if};
use crate::web::probe::Candidate;
use crate::web::state::AppState;
use crate::web::task_view::internal_error;

pub(super) const PATH: &str = "/api/tasks/{task_id}/activate";

pub(super) fn route() -> MethodRouter<AppState> {
    limited_if(post(activate_task), Policy::Per("60 per minute"), has_rule)
}

/// Flask's `<task_id>` takes one character or more. The pattern of axum also takes the empty
/// segment of `/api/tasks//activate`.
fn has_rule(candidate: &Candidate<'_>) -> bool {
    candidate.param("task_id").is_some_and(|id| !id.is_empty())
}

/// `activate_task`. A task that does not exist and a task that is answered give the same `400`.
async fn activate_task(State(state): State<AppState>, Path(task_id): Path<String>) -> Response {
    let queue = Arc::clone(&state.tasks);
    let id = task_id.clone();
    match tokio::task::spawn_blocking(move || queue.set_active_task(&id)).await {
        Ok(Ok(())) => errors::json(
            StatusCode::OK,
            &json!({ "success": true, "active_task_id": task_id }),
        ),
        Ok(Err(_)) => errors::json(
            StatusCode::BAD_REQUEST,
            &json!({ "success": false, "error": "切换任务失败" }),
        ),
        Err(error) => {
            tracing::error!("activating task {task_id} failed: {error}");
            internal_error()
        }
    }
}

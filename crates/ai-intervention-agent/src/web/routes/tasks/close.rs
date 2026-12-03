//! `POST /api/tasks/<task_id>/close`: take a task out of the queue.
//!
//! An answered task stays. The agent may still be on its way to fetch the answer, and the cleanup
//! removes the task a few seconds later.

use std::sync::Arc;

use axum::extract::{Path, State};
use axum::http::StatusCode;
use axum::response::Response;
use axum::routing::{MethodRouter, post};
use serde_json::json;

use crate::tasks::TaskStatus;
use crate::web::errors;
use crate::web::limiter::{Policy, limited_if};
use crate::web::probe::Candidate;
use crate::web::state::AppState;
use crate::web::task_view::internal_error;

pub(super) const PATH: &str = "/api/tasks/{task_id}/close";

pub(super) fn route() -> MethodRouter<AppState> {
    limited_if(post(close_task), Policy::Per("30 per minute"), has_rule)
}

/// Flask's `<task_id>` takes one character or more. The pattern of axum also takes the empty
/// segment of `/api/tasks//close`.
fn has_rule(candidate: &Candidate<'_>) -> bool {
    candidate.param("task_id").is_some_and(|id| !id.is_empty())
}

fn not_found() -> Response {
    errors::json(
        StatusCode::NOT_FOUND,
        &json!({ "success": false, "error": "任务不存在" }),
    )
}

/// `close_task`. The queue is read first and written second, so a task that the cleanup removes
/// in between is a `404` from the second step.
async fn close_task(State(state): State<AppState>, Path(task_id): Path<String>) -> Response {
    let Some(existing) = state.tasks.get_task(&task_id) else {
        return not_found();
    };
    if existing.status == TaskStatus::Completed {
        tracing::info!(
            "task {task_id} is completed, so close keeps it (the answer stays for the agent, \
             and the cleanup removes the task later)"
        );
        return errors::json(
            StatusCode::OK,
            &json!({ "success": true, "skipped": true, "reason": "task_completed" }),
        );
    }
    let queue = Arc::clone(&state.tasks);
    let id = task_id.clone();
    match tokio::task::spawn_blocking(move || queue.remove_task(&id)).await {
        Ok(Ok(())) => {
            tracing::info!("task {task_id} was closed by the user");
            errors::json(StatusCode::OK, &json!({ "success": true }))
        }
        Ok(Err(_)) => not_found(),
        Err(error) => {
            tracing::error!("closing task {task_id} failed: {error}");
            internal_error()
        }
    }
}

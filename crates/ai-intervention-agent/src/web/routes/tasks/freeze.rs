//! `POST /api/tasks/<task_id>/freeze`: turn the countdown of a task off for good.
//!
//! Only the countdown of the page stops. The wait of the MCP call is unchanged.

use std::sync::Arc;

use axum::extract::{Path, State};
use axum::http::StatusCode;
use axum::response::Response;
use axum::routing::{MethodRouter, post};
use serde_json::json;

use crate::tasks::DeadlineError;
use crate::web::errors;
use crate::web::limiter::{Policy, limited_if};
use crate::web::probe::Candidate;
use crate::web::state::AppState;
use crate::web::task_view::internal_error;

pub(super) const PATH: &str = "/api/tasks/{task_id}/freeze";

pub(super) fn route() -> MethodRouter<AppState> {
    limited_if(
        post(freeze_task_deadline),
        Policy::Per("10 per minute"),
        has_rule,
    )
}

/// Flask's `<task_id>` takes one character or more. The pattern of axum also takes the empty
/// segment of `/api/tasks//freeze`.
fn has_rule(candidate: &Candidate<'_>) -> bool {
    candidate.param("task_id").is_some_and(|id| !id.is_empty())
}

/// `freeze_task_deadline`. A task that is frozen already answers `409`, and an answered task
/// answers `400`, both with the countdown that the task has.
async fn freeze_task_deadline(
    State(state): State<AppState>,
    Path(task_id): Path<String>,
) -> Response {
    let queue = Arc::clone(&state.tasks);
    let id = task_id.clone();
    let frozen = match tokio::task::spawn_blocking(move || queue.freeze_task_deadline(&id)).await {
        Ok(frozen) => frozen,
        Err(error) => {
            tracing::error!("freezing the countdown of task {task_id} failed: {error}");
            return internal_error();
        }
    };
    match frozen {
        Err(failure) if failure.error == DeadlineError::TaskNotFound => errors::json(
            StatusCode::NOT_FOUND,
            &json!({ "success": false, "error": "任务不存在" }),
        ),
        Err(failure) => {
            let code = failure.error.code();
            let status = if failure.error == DeadlineError::AlreadyFrozen {
                StatusCode::CONFLICT
            } else {
                StatusCode::BAD_REQUEST
            };
            errors::json(
                status,
                &json!({
                    "success": false,
                    "error": code,
                    "code": code,
                    "new_auto_resubmit_timeout": failure.state.auto_resubmit_timeout,
                }),
            )
        }
        Ok(deadline) => {
            tracing::info!("task_id={task_id} countdown frozen (auto resubmit off)");
            errors::json(
                StatusCode::OK,
                &json!({
                    "success": true,
                    "new_auto_resubmit_timeout": deadline.auto_resubmit_timeout,
                }),
            )
        }
    }
}

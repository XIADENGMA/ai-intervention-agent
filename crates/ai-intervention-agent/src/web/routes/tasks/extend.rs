//! `POST /api/tasks/<task_id>/extend`: more time on the countdown of a task.
//!
//! The body is an optional JSON object. `seconds` is an integer from 10 to 300 and defaults to
//! 60. `reason` is `manual`, which uses up the three extends that a task has, or `typing`, which
//! the page sends while the user types and which has an allowance of its own.

use std::sync::Arc;

use axum::extract::{Path, State};
use axum::http::StatusCode;
use axum::response::Response;
use axum::routing::{MethodRouter, post};
use serde_json::{Value, json};

use crate::tasks::{DeadlineError, ExtendLimits};
use crate::web::body::OptionalJsonObject;
use crate::web::errors;
use crate::web::limiter::{Policy, limited_if};
use crate::web::probe::Candidate;
use crate::web::state::AppState;
use crate::web::task_view::{
    COUNTDOWN_EXTEND_DEFAULT_SECONDS, COUNTDOWN_EXTEND_REASON_MANUAL,
    COUNTDOWN_EXTEND_REASON_TYPING, COUNTDOWN_EXTEND_SECONDS_MAX, COUNTDOWN_EXTEND_SECONDS_MIN,
    COUNTDOWN_EXTENDS_MAX, COUNTDOWN_TYPING_EXTENDS_MAX, internal_error,
};

pub(super) const PATH: &str = "/api/tasks/{task_id}/extend";

pub(super) fn route() -> MethodRouter<AppState> {
    limited_if(
        post(extend_task_deadline),
        Policy::Per("10 per minute"),
        has_rule,
    )
}

/// Flask's `<task_id>` takes one character or more. The pattern of axum also takes the empty
/// segment of `/api/tasks//extend`.
fn has_rule(candidate: &Candidate<'_>) -> bool {
    candidate.param("task_id").is_some_and(|id| !id.is_empty())
}

/// `extend_task_deadline`. The seconds and the reason are checked before the task is looked up,
/// so a bad value gets its `400` even for a task that does not exist.
async fn extend_task_deadline(
    State(state): State<AppState>,
    Path(task_id): Path<String>,
    OptionalJsonObject(payload): OptionalJsonObject,
) -> Response {
    let seconds = match payload.get("seconds") {
        None => COUNTDOWN_EXTEND_DEFAULT_SECONDS,
        // An integer of Python has no size limit. One that does not fit is far outside the range
        // that the queue accepts, and the queue refuses it like any other.
        Some(Value::Number(number)) if number.is_i64() || number.is_u64() => {
            number.as_i64().unwrap_or(i64::MAX)
        }
        Some(_) => return refusal("seconds 必须是整数", "invalid_seconds"),
    };
    let typing = match payload.get("reason") {
        None => false,
        Some(Value::String(reason)) if reason == COUNTDOWN_EXTEND_REASON_MANUAL => false,
        Some(Value::String(reason)) if reason == COUNTDOWN_EXTEND_REASON_TYPING => true,
        Some(_) => return refusal("reason 必须是 manual 或 typing", "invalid_reason"),
    };
    let limits = ExtendLimits {
        max_extends: COUNTDOWN_EXTENDS_MAX,
        min_seconds: COUNTDOWN_EXTEND_SECONDS_MIN,
        max_seconds: COUNTDOWN_EXTEND_SECONDS_MAX,
        typing_max_extends: typing.then_some(COUNTDOWN_TYPING_EXTENDS_MAX),
    };

    let queue = Arc::clone(&state.tasks);
    let id = task_id.clone();
    let extended =
        tokio::task::spawn_blocking(move || queue.extend_task_deadline(&id, seconds, limits)).await;
    let extended = match extended {
        Ok(extended) => extended,
        Err(error) => {
            tracing::error!("extending the countdown of task {task_id} failed: {error}");
            return internal_error();
        }
    };
    let deadline = match extended {
        Ok(deadline) => deadline,
        Err(failure) if failure.error == DeadlineError::TaskNotFound => {
            return errors::json(
                StatusCode::NOT_FOUND,
                &json!({ "success": false, "error": "任务不存在" }),
            );
        }
        Err(failure) => {
            let code = failure.error.code();
            let status = if failure.error == DeadlineError::ExtendsLimitReached {
                StatusCode::UNPROCESSABLE_ENTITY
            } else {
                StatusCode::BAD_REQUEST
            };
            return errors::json(
                status,
                &json!({
                    "success": false,
                    "error": code,
                    "code": code,
                    "extends_used": failure.state.extends_used,
                    "extends_max": COUNTDOWN_EXTENDS_MAX,
                }),
            );
        }
    };

    let now_monotonic = state.clock.monotonic_seconds();
    let new_remaining = state.tasks.get_task(&task_id).map_or_else(
        || deadline.auto_resubmit_timeout.max(0),
        |task| task.get_remaining_time(now_monotonic),
    );
    tracing::info!(
        "task_id={task_id} countdown extended by {seconds}s (typing={typing}, \
         extends_used={}/{COUNTDOWN_EXTENDS_MAX})",
        deadline.extends_used
    );
    errors::json(
        StatusCode::OK,
        &json!({
            "success": true,
            "extends_used": deadline.extends_used,
            "extends_max": COUNTDOWN_EXTENDS_MAX,
            "new_remaining_time": new_remaining,
            "new_auto_resubmit_timeout": deadline.auto_resubmit_timeout,
        }),
    )
}

fn refusal(error: &str, code: &str) -> Response {
    errors::json(
        StatusCode::BAD_REQUEST,
        &json!({ "success": false, "error": error, "code": code }),
    )
}

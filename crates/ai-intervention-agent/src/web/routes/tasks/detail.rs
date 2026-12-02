//! `GET /api/tasks/<task_id>`: one task with its whole prompt and its answer.

use axum::extract::{Path, State};
use axum::http::StatusCode;
use axum::response::Response;
use axum::routing::MethodRouter;
use serde_json::json;

use crate::web::errors;
use crate::web::limiter::Policy;
use crate::web::routes::get;
use crate::web::state::AppState;
use crate::web::task_view::{Reading, detail_item, internal_error, sweep_answered};

pub(super) const PATH: &str = "/api/tasks/{task_id}";

pub(super) fn route() -> MethodRouter<AppState> {
    get(get_task, Policy::Per("300 per minute"))
}

/// `get_task`. The id is not checked: an id that the write route would refuse is just a task
/// that does not exist.
async fn get_task(State(state): State<AppState>, Path(task_id): Path<String>) -> Response {
    if let Err(error) = sweep_answered(&state.tasks).await {
        tracing::error!("reading a task failed: {error}");
        return internal_error();
    }
    let Some(task) = state.tasks.get_task(&task_id) else {
        return errors::json(
            StatusCode::NOT_FOUND,
            &json!({ "success": false, "error": "任务不存在" }),
        );
    };
    let reading = Reading::take(state.clock.as_ref());
    errors::json(
        StatusCode::OK,
        &json!({
            "success": true,
            "server_time": reading.server_time,
            "task": detail_item(&task, &reading),
        }),
    )
}

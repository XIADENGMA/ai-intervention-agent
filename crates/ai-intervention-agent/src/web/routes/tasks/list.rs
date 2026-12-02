//! `GET /api/tasks`: every task in the queue, with the counts.

use axum::extract::State;
use axum::http::StatusCode;
use axum::response::Response;
use axum::routing::MethodRouter;
use serde_json::{Value, json};

use crate::web::errors;
use crate::web::limiter::Policy;
use crate::web::routes::get;
use crate::web::state::AppState;
use crate::web::task_view::{Reading, internal_error, list_item, sweep_answered};

pub(super) const PATH: &str = "/api/tasks";

pub(super) fn route() -> MethodRouter<AppState> {
    get(get_tasks, Policy::Per("300 per minute"))
}

/// `get_tasks`. The route takes no query parameter. It first removes answered tasks that are old
/// enough, as a safety net for the background sweep.
async fn get_tasks(State(state): State<AppState>) -> Response {
    if let Err(error) = sweep_answered(&state.tasks).await {
        tracing::error!("listing the tasks failed: {error}");
        return internal_error();
    }
    let (tasks, stats) = state.tasks.get_all_tasks_with_stats();
    let reading = Reading::take(state.clock.as_ref());
    let items: Vec<Value> = tasks.iter().map(|task| list_item(task, &reading)).collect();
    errors::json(
        StatusCode::OK,
        &json!({
            "success": true,
            "tasks": items,
            "stats": stats,
            "server_time": reading.server_time,
        }),
    )
}

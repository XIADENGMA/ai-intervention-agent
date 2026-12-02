//! `GET /api/loops`: the loop ledger, each loop with its tasks that are still in the queue.

use axum::extract::State;
use axum::http::StatusCode;
use axum::response::Response;
use axum::routing::MethodRouter;
use serde_json::json;

use crate::web::errors;
use crate::web::limiter::Policy;
use crate::web::routes::get;
use crate::web::state::AppState;

pub(super) const PATH: &str = "/api/loops";

pub(super) fn route() -> MethodRouter<AppState> {
    get(get_loops, Policy::Per("120 per minute"))
}

/// `get_loops`. It does not sweep answered tasks first, unlike the task list.
async fn get_loops(State(state): State<AppState>) -> Response {
    let loops = state.tasks.get_loops_snapshot();
    errors::json(
        StatusCode::OK,
        &json!({
            "success": true,
            "loops": loops,
            "server_time": state.clock.unix_seconds(),
        }),
    )
}

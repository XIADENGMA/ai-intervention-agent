//! `GET /api/loops`: the loop ledger, each loop with its tasks that are still in the queue.

use std::any::Any;
use std::panic::{AssertUnwindSafe, catch_unwind};

use axum::extract::State;
use axum::http::StatusCode;
use axum::response::Response;
use axum::routing::MethodRouter;
use serde_json::json;

use crate::web::errors;
use crate::web::limiter::Policy;
use crate::web::routes::get;
use crate::web::state::AppState;
use crate::web::task_view::internal_error;

pub(super) const PATH: &str = "/api/loops";

pub(super) fn route() -> MethodRouter<AppState> {
    get(get_loops, Policy::Per("120 per minute"))
}

/// `get_loops`. It does not sweep answered tasks first, unlike the task list. A read that fails
/// answers like the task list does: the fixed `500` body, and the cause only in the log.
async fn get_loops(State(state): State<AppState>) -> Response {
    let read = catch_unwind(AssertUnwindSafe(|| {
        (state.tasks.get_loops_snapshot(), state.clock.unix_seconds())
    }));
    match read {
        Ok((loops, server_time)) => errors::json(
            StatusCode::OK,
            &json!({
                "success": true,
                "loops": loops,
                "server_time": server_time,
            }),
        ),
        Err(cause) => {
            tracing::error!(
                "reading the loop ledger failed: {}",
                cause_text(cause.as_ref())
            );
            internal_error()
        }
    }
}

fn cause_text(panic: &(dyn Any + Send)) -> &str {
    panic
        .downcast_ref::<&str>()
        .copied()
        .or_else(|| panic.downcast_ref::<String>().map(String::as_str))
        .unwrap_or("the panic has no text")
}

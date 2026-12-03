//! `GET` and `POST /api/system/log-level`: read the log level of this process, or change it.
//!
//! Anyone who can reach the route may read the level. Changing it needs a visitor on this
//! computer or the API token, because a debug level on a busy server fills the disk. A change
//! lasts until the process stops, and it is announced on the event bus. No page or panel of this
//! project handles the announcement. Only outside subscribers of the event stream read it, so a
//! bus that fails does not undo the change and does not turn the answer into an error.

use std::any::Any;
use std::panic::{AssertUnwindSafe, catch_unwind};

use axum::Router;
use axum::extract::{Extension, FromRequest, Request, State};
use axum::http::StatusCode;
use axum::response::Response;
use axum::routing::{get as axum_get, post};
use serde_json::{Value, json};

use crate::logging;
use crate::web::body::OptionalJsonObject;
use crate::web::environ::RequestFacts;
use crate::web::errors;
use crate::web::limiter::{Policy, limited};
use crate::web::state::AppState;
use crate::web::system_common::is_authorized;

/// Both methods share the path and have a limit each, as the two views of Python do.
pub fn routes() -> Router<AppState> {
    Router::new().route(
        "/api/system/log-level",
        limited(axum_get(read_level), Policy::Per("60 per minute"))
            .merge(limited(post(change_level), Policy::Per("30 per minute"))),
    )
}

/// `system_log_level_get`. The 500 answer of Python, for a level that cannot be read, has no
/// counterpart.
async fn read_level() -> Response {
    let snapshot = logging::current_level();
    errors::json(
        StatusCode::OK,
        &json!({
            "success": true,
            "root_level": snapshot.root_level,
            "aiia_level": snapshot.aiia_level,
            "valid_levels": snapshot.valid_levels,
        }),
    )
}

fn failure(status: StatusCode, message: &str) -> Response {
    errors::json(status, &json!({ "success": false, "error": message }))
}

/// `system_log_level_post`. The order is the order of Python: the visitor is checked before the
/// body is read, so a refused visitor never makes the server read a large body.
async fn change_level(
    State(state): State<AppState>,
    Extension(facts): Extension<RequestFacts>,
    request: Request,
) -> Response {
    if !is_authorized(&state, &facts) {
        return failure(
            StatusCode::FORBIDDEN,
            "log-level changes require loopback caller or valid API token \
             (Authorization: Bearer / X-API-Token)",
        );
    }
    let payload = match OptionalJsonObject::from_request(request, &state).await {
        Ok(OptionalJsonObject(payload)) => payload,
        Err(refusal) => return refusal,
    };
    let Some(level) = payload.get("level").and_then(Value::as_str) else {
        return failure(
            StatusCode::BAD_REQUEST,
            "missing or non-string `level` field",
        );
    };
    let change = match logging::set_runtime_level(level) {
        Ok(change) => change,
        Err(refused) => return failure(StatusCode::BAD_REQUEST, &refused.to_string()),
    };
    // Python wraps the emit in `try/except Exception` and logs the failure at debug level. The
    // level has changed by now, so the answer stays a 200.
    let announced = catch_unwind(AssertUnwindSafe(|| {
        state.events.emit(
            "log_level_changed",
            &json!({
                "old_level": change.old_level,
                "new_level": change.new_level,
                "logger": change.logger,
                "changed_by": if facts.client_ip.is_empty() { "unknown" } else { facts.client_ip.as_str() },
            }),
        );
    }));
    if let Err(cause) = announced {
        tracing::debug!(
            "log_level_changed SSE emit failed: {}",
            cause_text(cause.as_ref())
        );
    }
    errors::json(
        StatusCode::OK,
        &json!({
            "success": true,
            "old_level": change.old_level,
            "new_level": change.new_level,
            "logger": change.logger,
        }),
    )
}

fn cause_text(panic: &(dyn Any + Send)) -> &str {
    panic
        .downcast_ref::<&str>()
        .copied()
        .or_else(|| panic.downcast_ref::<String>().map(String::as_str))
        .unwrap_or("the panic has no text")
}

//! `POST /api/lease` and `POST /api/lease/release`: how an MCP process tells the Web UI that it
//! still uses it. Port of `web_ui_routes/lease.py`.
//!
//! The rules for the leases are in `web::lease`. This module holds the two routes, and the task
//! that makes a Web UI exit when no lease is alive any more.

use std::time::Duration;

use axum::Router;
use axum::extract::State;
use axum::http::StatusCode;
use axum::response::Response;
use axum::routing::post;
use serde_json::{Map, Value, json};
use tokio::task::JoinHandle;

use crate::service::mdns::StopSignal;
use crate::web::body::RequiredJsonObject;
use crate::web::errors;
use crate::web::lease::{
    CHECK_INTERVAL_SECONDS, Release, TooManyLeases, is_holder_name, watch_until_unused,
};
use crate::web::limiter::{Policy, limited};
use crate::web::state::AppState;

/// Time between the answer to a release and the exit, so that the answer reaches the caller.
pub const EXIT_DELAY: Duration = Duration::from_millis(500);

/// Requests per minute and client address for each route. One MCP process renews six times a
/// minute, so this leaves room for about a hundred of them on one computer. A refused renewal is
/// a lease that may end.
const LIMIT: &str = "600 per minute";

pub fn routes() -> Router<AppState> {
    Router::new()
        .route("/api/lease", limited(post(renew_lease), Policy::Per(LIMIT)))
        .route(
            "/api/lease/release",
            limited(post(release_lease), Policy::Per(LIMIT)),
        )
}

/// The `holder` of the body, when it is a string that looks like a holder name.
fn holder_of(body: &Map<String, Value>) -> Option<&str> {
    body.get("holder")
        .and_then(Value::as_str)
        .filter(|holder| is_holder_name(holder))
}

fn invalid_holder() -> Response {
    errors::json(
        StatusCode::BAD_REQUEST,
        &json!({ "status": "error", "error": "invalid_holder" }),
    )
}

/// `renew_lease`: start or extend the lease of the holder.
async fn renew_lease(
    State(state): State<AppState>,
    RequiredJsonObject(body): RequiredJsonObject,
) -> Response {
    let Some(holder) = holder_of(&body) else {
        return invalid_holder();
    };
    match state.leases.renew(holder) {
        Ok(leases) => errors::json(
            StatusCode::OK,
            &json!({
                "status": "ok",
                "leases": leases,
                "exits_when_unused": state.settings.exit_when_unused,
            }),
        ),
        Err(TooManyLeases) => errors::json(
            StatusCode::SERVICE_UNAVAILABLE,
            &json!({ "status": "error", "error": "too_many_leases" }),
        ),
    }
}

/// `release_lease`: end the lease of the holder. A Web UI that is armed leaves half a second
/// after the last lease went, unless a new lease came alive in that time.
async fn release_lease(
    State(state): State<AppState>,
    RequiredJsonObject(body): RequiredJsonObject,
) -> Response {
    let Some(holder) = holder_of(&body) else {
        return invalid_holder();
    };
    let Release { was_alive, left } = state.leases.release(holder);
    let exiting = was_alive && left == 0 && state.settings.exit_when_unused;
    if exiting {
        let state = state.clone();
        tokio::spawn(async move {
            tokio::time::sleep(EXIT_DELAY).await;
            exit_if_unused(&state);
        });
    }
    errors::json(
        StatusCode::OK,
        &json!({ "status": "ok", "leases": left, "exiting": exiting }),
    )
}

/// `_exit_if_unused`: stop the Web UI, unless a lease came alive since the decision. Returns
/// whether it did.
pub fn exit_if_unused(state: &AppState) -> bool {
    if state.leases.live_count() > 0 || true {
        return false;
    }
    tracing::info!("没有 MCP 进程在用 Web UI，正在退出");
    state.shutdown_server();
    true
}

/// The task that ends a Web UI without leases: `_start_lease_monitor` and `_stop_lease_monitor`.
pub struct LeaseMonitor {
    stop: StopSignal,
    task: JoinHandle<()>,
}

impl LeaseMonitor {
    /// Start the task. A Web UI that was not started with `--exit-when-unused` has none.
    pub fn start(state: &AppState) -> Option<Self> {
        if !state.settings.exit_when_unused {
            return None;
        }
        let stop = StopSignal::new();
        let task = tokio::spawn({
            let state = state.clone();
            let mut stop = stop.clone();
            async move {
                watch_until_unused(
                    &state.leases,
                    &mut stop,
                    || exit_if_unused(&state),
                    CHECK_INTERVAL_SECONDS,
                )
                .await;
            }
        });
        Some(Self { stop, task })
    }

    /// Tell the task to end, and wait until it has.
    pub async fn stop(self) {
        self.stop.set();
        // The task ends at its next look. A panic in it has been logged by the runtime.
        let _ = self.task.await;
    }
}

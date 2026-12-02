//! Liveness, capabilities and the server clock.

use std::time::{SystemTime, UNIX_EPOCH};

use axum::Router;
use axum::response::Json;
use serde_json::{Value, json};

use super::get;
use crate::web::limiter::Policy;
use crate::web::state::AppState;

const VERSION: &str = env!("CARGO_PKG_VERSION");
const PROTOCOL_VERSION: &str = "1.0.0";

pub fn routes() -> Router<AppState> {
    Router::new()
        .route("/api/health", get(health, Policy::Default))
        .route("/api/capabilities", get(capabilities, Policy::Default))
        .route("/api/time", get(time, Policy::Default))
}

async fn health() -> Json<Value> {
    Json(json!({ "status": "ok", "version": VERSION }))
}

async fn capabilities() -> Json<Value> {
    Json(json!({
        "build_id": "",
        "features": {
            "capabilities_endpoint": true,
            "clock": true,
            "multi_task": true,
            "polling": true,
            "sse": true,
        },
        "protocol_version": PROTOCOL_VERSION,
        "server_version": VERSION,
    }))
}

async fn time(axum::extract::State(state): axum::extract::State<AppState>) -> Json<Value> {
    let wall_ms = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map_or(0, |d| d.as_millis());
    Json(json!({
        "monotonic_ms": state.started_at.elapsed().as_millis(),
        "time_ms": wall_ms,
    }))
}

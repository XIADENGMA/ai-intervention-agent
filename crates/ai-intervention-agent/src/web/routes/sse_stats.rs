//! `GET /api/system/sse-stats`: the counters of the event bus.
//!
//! The MCP server shows them in `aiia://server/info`, and scripts and monitors read them. The
//! route is read-only and holds counts only, so it answers any client that the access list
//! lets in.

use axum::Router;
use axum::extract::State;
use axum::http::StatusCode;
use axum::response::Response;
use serde_json::{Map, Value};

use super::get;
use crate::web::errors;
use crate::web::limiter::Policy;
use crate::web::state::AppState;

pub fn routes() -> Router<AppState> {
    Router::new().route(
        "/api/system/sse-stats",
        get(sse_stats, Policy::Per("60 per minute")),
    )
}

/// `sse_stats`. The 500 answer of Python, for a snapshot that cannot be read, has no
/// counterpart: reading the counters cannot fail here.
async fn sse_stats(State(state): State<AppState>) -> Response {
    state.events.settle().await;
    errors::json(StatusCode::OK, &body(&state))
}

/// `{"success": True, **snapshot}`.
fn body(state: &AppState) -> Value {
    let mut body = Map::new();
    body.insert("success".to_owned(), Value::Bool(true));
    if let Value::Object(snapshot) = state.events.stats_snapshot().to_json() {
        body.extend(snapshot);
    }
    Value::Object(body)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_body_leads_with_success_and_holds_every_counter() {
        let state = AppState::for_tests();
        state
            .events
            .emit("task_changed", &serde_json::json!({"task_id": "t1"}));
        let body = body(&state);
        assert_eq!(body["success"], true);
        assert_eq!(body["emit_total"], 1);
        assert_eq!(body["latest_event_id"], 1);
        assert_eq!(body["emit_by_type"]["task_changed"], 1);
        assert_eq!(body["latency_ms"]["count"], 0);
        assert!(body["latency_ms"]["p50_ms"].is_null());
        // The bus reads the mode from the environment, which a test does not own.
        assert!(matches!(
            body["schema_validate_mode"].as_str(),
            Some("off" | "warn" | "strict")
        ));
        let keys: Vec<&str> = body
            .as_object()
            .expect("an object")
            .keys()
            .map(String::as_str)
            .collect();
        assert_eq!(keys.len(), 13);
        assert_eq!(keys[0], "success");
    }
}

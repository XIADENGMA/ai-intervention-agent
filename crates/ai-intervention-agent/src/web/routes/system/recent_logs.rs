//! `GET /api/system/recent-logs`: the newest WARNING and ERROR lines that the server kept.
//!
//! The lines are redacted and cut when they are kept. The route has no source gate.

use axum::Router;
use axum::extract::Extension;
use axum::response::Response;
use serde_json::json;

use crate::config::pyint::parse_int;
use crate::logging::{self, RING_ENDPOINT_DEFAULT_LIMIT, RING_MAXLEN};
use crate::pycompat;
use crate::web::environ::RequestFacts;
use crate::web::errors;
use crate::web::limiter::Policy;
use crate::web::routes::get;
use crate::web::state::AppState;

pub fn routes() -> Router<AppState> {
    Router::new().route(
        "/api/system/recent-logs",
        get(recent_logs, Policy::Per("30 per minute")),
    )
}

/// `recent_logs`. The 500 answer of Python, for a ring that cannot be read, has no counterpart.
async fn recent_logs(Extension(facts): Extension<RequestFacts>) -> Response {
    let limit = requested_limit(facts.view.query_first("limit").as_deref());
    let entries = logging::recent_logs(Some(limit));
    errors::json(
        axum::http::StatusCode::OK,
        &json!({ "success": true, "count": entries.len(), "entries": entries }),
    )
}

/// The `limit` of the query. Only a whole number from 1 to the size of the ring counts. Text that
/// is no number, zero, a negative number and a number over the ring all give the default, and
/// not the size of the ring.
fn requested_limit(raw: Option<&str>) -> i64 {
    let default = RING_ENDPOINT_DEFAULT_LIMIT as i64;
    let Some(raw) = raw.filter(|raw| !raw.is_empty()) else {
        return default;
    };
    // Python strips first, and its `strip` knows more white space than `int` does: `\x1c` to
    // `\x1f` pass the first and not the second.
    match parse_int(pycompat::strip(raw)) {
        Some(candidate) if (1..=RING_MAXLEN as i128).contains(&candidate) => {
            i64::try_from(candidate).unwrap_or(default)
        }
        _ => default,
    }
}

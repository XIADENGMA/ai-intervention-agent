//! `GET /api/system/metrics`: the figures of the server in the Prometheus text format.
//!
//! The route has no source gate. Behind the token wall it needs the API token like every other
//! route, and a scraper sends it as `Authorization: Bearer`. The values are numbers and fixed
//! words, never a path, a token or the text of an error.

use axum::Router;
use axum::extract::State;
use axum::http::{HeaderValue, StatusCode, header};
use axum::response::{IntoResponse, Response};

use crate::logging;
use crate::mcp::metrics;
use crate::process_meta::process_started_at_unix;
use crate::web::limiter::Policy;
use crate::web::prometheus::{self, Sources, TaskQueueFigures};
use crate::web::routes::get;
use crate::web::state::AppState;
use crate::web::system_common::{
    build_info, project_version, safe_token_age_seconds, uptime_seconds,
};
use crate::web::system_health::notification_summary;

/// How far back `aiia_recent_errors_5min` looks.
const RECENT_ERRORS_WINDOW_SECONDS: f64 = 300.0;

pub fn routes() -> Router<AppState> {
    Router::new().route(
        "/api/system/metrics",
        get(system_metrics, Policy::Per("120 per minute")),
    )
}

/// `system_metrics`. Python answers 200 whatever fails, and so does this: a figure that cannot be
/// read is left out of the text.
async fn system_metrics(State(state): State<AppState>) -> Response {
    state.events.settle().await;
    let mut response = (StatusCode::OK, prometheus::render(&sources(&state))).into_response();
    response.headers_mut().insert(
        header::CONTENT_TYPE,
        HeaderValue::from_static(prometheus::CONTENT_TYPE),
    );
    response
}

fn sources(state: &AppState) -> Sources {
    let now = state.clock.unix_seconds();
    let counts = state.tasks.get_task_count();
    let (recent_errors, _buffer_total) =
        logging::recent_error_stats(now - RECENT_ERRORS_WINDOW_SECONDS);
    Sources {
        uptime_seconds: Some(uptime_seconds(now, process_started_at_unix())),
        version: project_version(),
        build: Some(build_info()),
        sse: Some(state.events.stats_snapshot()),
        token_age_seconds: safe_token_age_seconds(state),
        task_queue: Some(TaskQueueFigures {
            total: counts.total,
            max_tasks: state.tasks.max_tasks(),
        }),
        recent_errors: Some(recent_errors),
        notification: notification_summary(&state.notifier.get_status(), now),
        notification_latency: state
            .notifier
            .get_provider_latency_histograms_snapshot()
            .into_iter()
            .collect(),
        tool_calls: metrics::tool_call_stats(),
        tool_latency: metrics::latency_snapshot(),
    }
}

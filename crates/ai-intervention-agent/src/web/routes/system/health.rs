//! `GET /api/system/health`: one JSON for a liveness probe or a dashboard.
//!
//! The token wall lets the route through, because a probe does not carry a token. The facts
//! about this computer in the answer (configuration path, environment overrides, commit) go to
//! a visitor on this computer or with the API token and are `null` for the rest.

use axum::Router;
use axum::extract::{Extension, State};
use axum::response::Response;

use crate::config::env::{ProcessEnv, active_web_ui_overrides};
use crate::logging;
use crate::process_meta::process_started_at_unix;
use crate::web::environ::RequestFacts;
use crate::web::errors;
use crate::web::limiter::Policy;
use crate::web::routes::get;
use crate::web::state::AppState;
use crate::web::system_common::{
    build_info, config_file_path, is_authorized, project_version, uptime_seconds,
};
use crate::web::system_health::{
    HealthInputs, HostDetails, RecentErrorsCheck, SseBusCheck, TaskQueueCheck, health_report,
    notification_summary,
};

/// How far back `recent_errors` looks.
const RECENT_ERRORS_WINDOW_SECONDS: i64 = 300;

pub fn routes() -> Router<AppState> {
    Router::new().route(
        "/api/system/health",
        get(system_health, Policy::Per("120 per minute")),
    )
}

/// `system_health`. In Python each source can raise, and then its check is `ok: false` and the
/// answer is 503. A source here is a typed call that cannot fail, so every check is `ok` and the
/// status is `healthy` or `degraded`. [`health_report`] still keeps the failed case, which the
/// vectors prove.
async fn system_health(
    State(state): State<AppState>,
    Extension(facts): Extension<RequestFacts>,
) -> Response {
    state.events.settle().await;
    let (status, body) = health_report(&inputs(&state, &facts));
    errors::json(status, &body)
}

fn inputs(state: &AppState, facts: &RequestFacts) -> HealthInputs {
    let now = state.clock.unix_seconds();
    // `ts = int(now)`, and the window is counted from that whole second.
    let ts = now as i64;
    let sse = state.events.stats_snapshot();
    let counts = state.tasks.get_task_count();
    let (errors, buffer_total) =
        logging::recent_error_stats((ts - RECENT_ERRORS_WINDOW_SECONDS) as f64);
    HealthInputs {
        now,
        sse_bus: Ok(SseBusCheck {
            subscriber_count: sse.subscriber_count as u64,
            backpressure_discards: sse.backpressure_discards,
            gap_warnings_emitted: sse.gap_warnings_emitted,
        }),
        task_queue: Ok(TaskQueueCheck {
            total: counts.total as u64,
            max_tasks: state.tasks.max_tasks() as u64,
        }),
        recent_errors: Ok(RecentErrorsCheck {
            count_last_5min: errors as u64,
            buffer_total: buffer_total as u64,
        }),
        notification: notification_summary(&state.notifier.get_status(), now),
        host: HostDetails {
            version: project_version(),
            // Python reads the clock a second time here.
            uptime_seconds: Some(uptime_seconds(
                state.clock.unix_seconds(),
                process_started_at_unix(),
            )),
            config_file_path: config_file_path(state),
            web_ui_env_overrides: Some(active_web_ui_overrides(&ProcessEnv)),
            build: Some(build_info()),
        },
        authorized: is_authorized(state, facts),
    }
}

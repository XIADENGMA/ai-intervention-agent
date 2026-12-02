//! The `/api/system/*` routes. This module lists the ones that report on the running server:
//! health, Prometheus metrics, the log level and the recent log lines. The routes that act on
//! this computer are listed next to them by the `system-host` slice.

mod health;
mod log_level;
mod metrics;
mod recent_logs;

use axum::Router;

use crate::web::state::AppState;

/// The routes that report on the running server.
pub fn observability_router() -> Router<AppState> {
    Router::new()
        .merge(health::routes())
        .merge(log_level::routes())
        .merge(metrics::routes())
        .merge(recent_logs::routes())
}

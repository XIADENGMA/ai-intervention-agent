//! The `/api/system/*` routes.
//!
//! Two groups live here. `observability_router` lists the routes that report on the running
//! server: health, Prometheus metrics, the log level and the recent log lines. `host_router`
//! lists the routes that touch this computer: opening the config file in an editor, the address
//! that other devices use, the iOS banner and the API token.

mod health;
mod host_reply;
mod ios_a2hs;
mod log_level;
mod metrics;
mod network_url;
mod open_config;
mod recent_logs;
mod token;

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

/// The system routes of this computer: the config file, the base URL, the iOS banner and the
/// API token.
pub fn host_router() -> Router<AppState> {
    Router::new()
        .merge(open_config::routes())
        .merge(network_url::routes())
        .merge(ios_a2hs::routes())
        .merge(token::routes())
}

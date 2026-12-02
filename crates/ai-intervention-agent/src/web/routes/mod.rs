//! One module per route group. Every route names its rate-limit policy.

mod auth;
mod events;
mod health;
mod pages;
mod sse_stats;
mod static_files;
mod system;

use axum::Router;
use axum::handler::Handler;
use axum::routing::{MethodRouter, get as axum_get};

use super::limiter::{Policy, limited};
use super::state::AppState;

/// All routes of the Web UI server.
pub fn router() -> Router<AppState> {
    Router::new()
        .merge(auth::routes())
        .merge(events::routes())
        .merge(health::routes())
        .merge(pages::routes())
        .merge(sse_stats::routes())
        .merge(static_files::routes())
        .merge(system::observability_router())
}

/// A GET route with its rate-limit policy.
pub(crate) fn get<H, T>(handler: H, policy: Policy) -> MethodRouter<AppState>
where
    H: Handler<T, AppState>,
    T: 'static,
{
    limited(axum_get(handler), policy)
}

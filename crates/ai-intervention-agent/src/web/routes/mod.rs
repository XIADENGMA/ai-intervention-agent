//! One module per route group. Every route names its rate-limit policy.

pub mod apidocs;
mod auth;
pub mod capabilities;
mod close;
pub mod config_api;
mod events;
mod health;
pub mod language;
mod misc;
mod pages;
mod skills;
mod sse_stats;
mod static_files;
mod tasks;
pub mod time;
mod wasm;

use axum::Router;
use axum::handler::Handler;
use axum::routing::{MethodRouter, get as axum_get};

use super::limiter::{Policy, limited, limited_if};
use super::probe::Accepts;
use super::state::AppState;

/// All routes of the Web UI server.
pub fn router() -> Router<AppState> {
    Router::new()
        .merge(auth::routes())
        .merge(events::routes())
        .merge(health::routes())
        .merge(misc::misc_router())
        .merge(pages::routes())
        .merge(sse_stats::routes())
        .merge(wasm::routes())
        .merge(static_files::routes())
        .merge(tasks::router())
}

/// A GET route with its rate-limit policy.
pub(crate) fn get<H, T>(handler: H, policy: Policy) -> MethodRouter<AppState>
where
    H: Handler<T, AppState>,
    T: 'static,
{
    limited(axum_get(handler), policy)
}

/// A GET route for a pattern that takes paths which Flask's rules do not. `accepts` says which
/// ones Flask would route.
pub(crate) fn get_if<H, T>(handler: H, policy: Policy, accepts: Accepts) -> MethodRouter<AppState>
where
    H: Handler<T, AppState>,
    T: 'static,
{
    limited_if(axum_get(handler), policy, accepts)
}

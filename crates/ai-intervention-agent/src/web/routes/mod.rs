//! One module per route group. Every route names its rate-limit policy.

mod auth;
mod health;
mod pages;
mod static_files;
mod tasks;

use axum::Router;
use axum::handler::Handler;
use axum::routing::{MethodRouter, get as axum_get};

use super::limiter::{Policy, limited};
use super::state::AppState;

/// All routes of the Web UI server.
pub fn router() -> Router<AppState> {
    Router::new()
        .merge(auth::routes())
        .merge(health::routes())
        .merge(pages::routes())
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

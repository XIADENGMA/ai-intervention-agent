//! The `/api/system/*` routes.
//!
//! The routes that touch this computer are here: opening the config file in an editor, the
//! address that other devices use, the iOS banner and the API token. They are served by
//! `host_router`.

mod host_reply;
mod ios_a2hs;
mod network_url;
mod open_config;
mod token;

use axum::Router;

use crate::web::state::AppState;

/// The system routes of this computer: the config file, the base URL, the iOS banner and the
/// API token.
pub fn host_router() -> Router<AppState> {
    Router::new()
        .merge(open_config::routes())
        .merge(network_url::routes())
        .merge(ios_a2hs::routes())
        .merge(token::routes())
}

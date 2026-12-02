//! `POST /api/system/ios-a2hs-dismiss`: remember that the iOS "Add to Home Screen" banner was
//! closed.
//!
//! A flag in the browser would not do. The "Show web page" action of the Shortcuts app does not
//! share storage with Safari, so the banner would come back on every start. The flag is kept in
//! the config as `web_ui.ios_a2hs_hint_dismissed`, and the page renders it into the banner
//! check. One close on any device hides the banner for every visit, because this is a tool for
//! one user. Any visitor may call the route: the banner shows on remote iOS devices only, and
//! the route writes one fixed boolean.

use axum::Router;
use axum::extract::State;
use axum::http::StatusCode;
use axum::response::Response;
use axum::routing::post;
use serde_json::{Value, json};

use super::host_reply::{crashed, failure, success};
use crate::config::ConfigHandle;
use crate::config::error::ConfigError;
use crate::config::pyrepr::py_truthy;
use crate::web::limiter::{Policy, limited};
use crate::web::state::AppState;
use crate::web::system_host::config_view;

/// The key of `[web_ui]` that holds the flag.
const FLAG: &str = "ios_a2hs_hint_dismissed";

pub fn routes() -> Router<AppState> {
    Router::new().route(
        "/api/system/ios-a2hs-dismiss",
        limited(post(ios_a2hs_dismiss), Policy::Per("10 per minute")),
    )
}

/// `ios_a2hs_dismiss`. The route is idempotent: a flag that is set already is not written again.
async fn ios_a2hs_dismiss(State(state): State<AppState>) -> Response {
    let config = state.config.clone();
    match tokio::task::spawn_blocking(move || dismiss(&config)).await {
        Ok(Ok(())) => success(&json!({ "success": true })),
        Ok(Err(error)) => {
            tracing::warn!("ios-a2hs-dismiss could not save the flag: {error}");
            failure(
                StatusCode::INTERNAL_SERVER_ERROR,
                "Failed to persist dismiss state",
            )
        }
        Err(error) => crashed("ios-a2hs-dismiss", &error),
    }
}

/// Set the flag when it is not set. The whole section goes back, as Python sends it, so the keys
/// that the typed config does not know stay.
fn dismiss(config: &ConfigHandle) -> Result<(), ConfigError> {
    let mut web_ui = config_view::section(config, "web_ui");
    if web_ui.get(FLAG).is_some_and(py_truthy) {
        return Ok(());
    }
    web_ui.insert(FLAG.to_owned(), Value::Bool(true));
    config.update("web_ui", &web_ui)?;
    tracing::info!("the iOS Add to Home Screen banner was closed, and the config keeps it");
    Ok(())
}

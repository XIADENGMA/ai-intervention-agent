//! `POST /api/close`: stop the server.
//!
//! The answer goes out first. The stop follows half a second later, so that the page gets the
//! message before the connection ends.

use std::time::Duration;

use axum::Router;
use axum::extract::{Extension, State};
use axum::http::StatusCode;
use axum::response::Response;
use axum::routing::post;
use serde_json::json;

use crate::i18n::get_locale_message;
use crate::web::environ::RequestFacts;
use crate::web::errors;
use crate::web::limiter::{Policy, limited};
use crate::web::state::AppState;

use super::misc::request_lang;

/// The time between the answer and the stop (`threading.Timer(0.5, ...)`).
const STOP_DELAY: Duration = Duration::from_millis(500);

pub fn routes() -> Router<AppState> {
    Router::new().route(
        "/api/close",
        limited(post(close_interface), Policy::Default),
    )
}

async fn close_interface(
    State(state): State<AppState>,
    Extension(facts): Extension<RequestFacts>,
) -> Response {
    let message = get_locale_message("server.shuttingDown", request_lang(&state, &facts), &[]);
    let stopper = state.clone();
    tokio::spawn(async move {
        tokio::time::sleep(STOP_DELAY).await;
        stopper.shutdown_server();
    });
    errors::json(
        StatusCode::OK,
        &json!({ "status": "success", "message": message }),
    )
}

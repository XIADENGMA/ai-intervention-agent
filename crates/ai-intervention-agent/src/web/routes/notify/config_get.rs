//! `GET /api/get-notification-config`: the notification section of the config.

use axum::extract::{Extension, State};
use axum::http::StatusCode;
use axum::response::Response;
use axum::routing::MethodRouter;
use serde_json::{Value, json};

use crate::web::config_persistence::read_section;
use crate::web::environ::RequestFacts;
use crate::web::errors;
use crate::web::limiter::Policy;
use crate::web::routes::get;
use crate::web::state::AppState;

use super::reply;

pub(super) const PATH: &str = "/api/get-notification-config";

pub(super) fn route() -> MethodRouter<AppState> {
    get(get_notification_config, Policy::Default)
}

/// `get_notification_config`: every key of the section as the config holds it. The page polls
/// this route, and a read changes nothing.
async fn get_notification_config(
    State(state): State<AppState>,
    Extension(facts): Extension<RequestFacts>,
) -> Response {
    let lang = reply::language(&state, &facts);
    let work = tokio::task::spawn_blocking({
        let state = state.clone();
        move || read_section(&state.config, "notification")
    })
    .await;
    match reply::joined(work, "reading the notification settings") {
        Some(section) => errors::json(
            StatusCode::OK,
            &json!({"status": "success", "config": Value::Object(section)}),
        ),
        None => reply::failure(lang, "notify.getFailed"),
    }
}

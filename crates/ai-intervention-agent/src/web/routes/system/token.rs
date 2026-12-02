//! `POST /api/system/rotate-api-token` and `GET /api/system/api-token-info`.
//!
//! Rotation makes a new random token, stores it with the time, and returns it once. The old
//! token stops working at once, because the token wall reads the config on every request. The
//! two routes take a visitor on this computer only. A token is not accepted here, so that a
//! leaked token cannot renew itself or learn its own age.

use axum::Router;
use axum::extract::{Extension, State};
use axum::http::StatusCode;
use axum::response::Response;
use axum::routing::post;
use serde_json::{Map, Value, json};

use super::host_reply::{crashed, failure, success};
use crate::tasks::pydatetime::PyDateTime;
use crate::web::environ::RequestFacts;
use crate::web::errors;
use crate::web::limiter::{Policy, limited};
use crate::web::routes::get;
use crate::web::state::AppState;
use crate::web::system_host::config_view;
use crate::web::system_host::gate::is_loopback_request;
use crate::web::system_host::token::{compute_age_seconds_from_iso, new_api_token, rotated_at_now};

pub fn routes() -> Router<AppState> {
    Router::new()
        .route(
            "/api/system/rotate-api-token",
            limited(post(rotate_api_token), Policy::Per("5 per hour")),
        )
        .route(
            "/api/system/api-token-info",
            get(api_token_info, Policy::Per("30 per minute")),
        )
}

/// `rotate_api_token`. The token is made before the file is written and shown only when the
/// write worked, so a failed write leaves the old token in force and tells nobody the new one.
async fn rotate_api_token(
    State(state): State<AppState>,
    Extension(facts): Extension<RequestFacts>,
) -> Response {
    if !is_loopback_request(&facts) {
        return failure(
            StatusCode::FORBIDDEN,
            "API token rotation requires loopback caller (127.0.0.1 / ::1). Token-based auth \
             is deliberately rejected here to prevent token-rotation-hijacking attacks.",
        );
    }
    let new_token = match new_api_token() {
        Ok(token) => token,
        Err(error) => {
            // `secrets.token_urlsafe` raises `OSError` here, and no `except` catches it.
            tracing::error!("rotate-api-token cannot make a token: {error}");
            return errors::internal_server_error();
        }
    };
    let rotated_at = rotated_at_now(state.clock.as_ref());

    let mut changes = Map::new();
    changes.insert("api_token".to_owned(), Value::String(new_token.clone()));
    changes.insert(
        "api_token_rotated_at".to_owned(),
        Value::String(rotated_at.clone()),
    );
    let config = state.config.clone();
    let written =
        tokio::task::spawn_blocking(move || config.update("network_security", &changes)).await;
    match written {
        Ok(Ok(_)) => {}
        Ok(Err(error)) => {
            tracing::error!("rotate-api-token could not write the config: {error}");
            return failure(
                StatusCode::INTERNAL_SERVER_ERROR,
                "Failed to persist new token; old token remains active. Check disk space / file \
                 permissions / config.toml writability.",
            );
        }
        Err(error) => return crashed("rotate-api-token", &error),
    }

    success(&json!({
        "success": true,
        "api_token": new_token,
        "token_length": new_token.chars().count(),
        "rotated_at": rotated_at,
    }))
}

/// `api_token_info`: whether a token is set, how long it is and how old it is. The token itself
/// is never in the answer.
async fn api_token_info(
    State(state): State<AppState>,
    Extension(facts): Extension<RequestFacts>,
) -> Response {
    if !is_loopback_request(&facts) {
        return failure(
            StatusCode::FORBIDDEN,
            "API token info endpoint requires loopback caller (127.0.0.1 / ::1). Token age is \
             sensitive metadata.",
        );
    }
    let section = config_view::network_security(&state.config);
    let now = PyDateTime::now_utc(state.clock.as_ref());
    success(&token_info(&section, &now))
}

/// The answer for a `network_security` section. A token counts only from 16 characters, which
/// is the shortest that the config accepts.
fn token_info(section: &Map<String, Value>, now: &PyDateTime) -> Value {
    let token_length = match section.get("api_token") {
        Some(Value::String(token)) => Some(token.chars().count()).filter(|length| *length >= 16),
        _ => None,
    };
    let rotated_at = section
        .get("api_token_rotated_at")
        .cloned()
        .unwrap_or_else(|| Value::String(String::new()));
    let age_seconds = compute_age_seconds_from_iso(&rotated_at, now);
    json!({
        "success": true,
        "has_token": token_length.is_some(),
        "token_length": token_length,
        "rotated_at": if rotated_at.is_string() { rotated_at } else { Value::String(String::new()) },
        "age_seconds": age_seconds,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn at(text: &str) -> PyDateTime {
        PyDateTime::from_isoformat(text).expect("a valid time")
    }

    fn info(section: Value) -> Value {
        let section = section.as_object().cloned().expect("an object");
        token_info(&section, &at("2026-01-15T00:01:00+00:00"))
    }

    #[test]
    fn a_token_of_sixteen_characters_counts_and_its_age_is_shown() {
        let body = info(json!({
            "api_token": "0123456789abcdef",
            "api_token_rotated_at": "2026-01-15T00:00:00Z",
        }));
        assert_eq!(
            body,
            json!({
                "success": true,
                "has_token": true,
                "token_length": 16,
                "rotated_at": "2026-01-15T00:00:00Z",
                "age_seconds": 60,
            })
        );
    }

    #[test]
    fn a_short_or_missing_token_has_no_length() {
        for section in [
            json!({"api_token": "0123456789abcde"}),
            json!({"api_token": ""}),
            json!({"api_token": 5}),
            json!({}),
        ] {
            let body = info(section);
            assert_eq!(body["has_token"], false);
            assert_eq!(body["token_length"], Value::Null);
            assert_eq!(body["rotated_at"], "");
            assert_eq!(body["age_seconds"], Value::Null);
        }
    }

    #[test]
    fn a_stamp_that_is_no_text_is_shown_as_empty() {
        let body = info(json!({"api_token_rotated_at": 7}));
        assert_eq!(body["rotated_at"], "");
        assert_eq!(body["age_seconds"], Value::Null);
    }
}

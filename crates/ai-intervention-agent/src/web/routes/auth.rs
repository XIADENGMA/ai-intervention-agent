//! `POST /api/session`: the sign-in of a browser that is not on this computer.
//!
//! The page sends the token that the visitor typed. A right token is answered with the session
//! cookie, which holds a keyed hash of a fixed text and not the token. The wall in `web::guard`
//! accepts that cookie in place of the token header.

use axum::Router;
use axum::extract::{Extension, State};
use axum::http::{HeaderValue, StatusCode, header};
use axum::response::Response;
use axum::routing::post;
use serde_json::json;

use crate::web::access::proxy_says_https;
use crate::web::auth::{
    SESSION_SECONDS, SIGN_IN_PATH, session_cookie_name, session_cookie_value, typed_token_matches,
};
use crate::web::body::RequiredJsonObject;
use crate::web::cookie::session_cookie_header;
use crate::web::environ::RequestFacts;
use crate::web::errors;
use crate::web::guard::{Refusal, configured_api_token, refuse, wait_for};
use crate::web::limiter::{Policy, limited};
use crate::web::state::AppState;

pub fn routes() -> Router<AppState> {
    Router::new().route(
        SIGN_IN_PATH,
        limited(post(sign_in), Policy::Per("30 per minute")),
    )
}

/// `sign_in`: turn the API token into a session cookie.
async fn sign_in(
    State(state): State<AppState>,
    Extension(facts): Extension<RequestFacts>,
    RequiredJsonObject(body): RequiredJsonObject,
) -> Response {
    let view = &facts.view;
    let configured = configured_api_token(&state);
    if configured.is_empty() {
        return refuse(
            &state,
            view,
            &facts.csp_nonce,
            Refusal::TokenNotConfigured,
            0,
        );
    }
    let client = facts.client_ip.as_str();
    let wait = wait_for(&state, client);
    if wait > 0 {
        return refuse(
            &state,
            view,
            &facts.csp_nonce,
            Refusal::TooManyAttempts,
            wait,
        );
    }
    let right = body
        .get("token")
        .and_then(|typed| typed.as_str())
        .is_some_and(|typed| typed_token_matches(&configured, typed));
    if !right {
        state.sign_in_failures.record_failure(client);
        tracing::warn!("refused the sign-in of {client}: the API token is not right");
        return refuse(&state, view, &facts.csp_nonce, Refusal::InvalidToken, 0);
    }
    state.sign_in_failures.clear(client);

    // The connection to this server is plain HTTP. A proxy on this computer that ends TLS says
    // so in `X-Forwarded-Proto`, and only then does the cookie ask for HTTPS.
    let secure = proxy_says_https(
        &facts.connection_ip,
        state.access_policy().trusted_proxy_hops(),
        view.header("x-forwarded-proto").unwrap_or(""),
    );
    let cookie = session_cookie_header(
        &session_cookie_name(state.port),
        &session_cookie_value(&configured),
        SESSION_SECONDS,
        secure,
        state.clock.unix_seconds(),
    );
    let mut response = errors::json(StatusCode::OK, &json!({ "status": "success" }));
    if let Ok(cookie) = HeaderValue::from_str(&cookie) {
        response.headers_mut().append(header::SET_COOKIE, cookie);
    }
    response
        .headers_mut()
        .insert(header::CACHE_CONTROL, HeaderValue::from_static("no-store"));
    response
}

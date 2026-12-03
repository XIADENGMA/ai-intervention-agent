//! The answer of the web layer to an `AIAgentError`.
//!
//! Locks `TestAIAgentErrorHandler` of `tests/test_web_ui_config.py`. The Python test adds four
//! routes to the app, and each raises the error with another code. Here a small router has the
//! same four routes and each returns the error, so the status and the body come from the same
//! type that the web layer uses.

use axum::Router;
use axum::body::{Body, to_bytes};
use axum::http::{Request, StatusCode};
use axum::routing::get;
use serde_json::{Value, json};
use tower::ServiceExt;

use ai_intervention_agent::web::errors::AgentError;

fn app() -> Router {
    Router::new()
        .route(
            "/test-error-404",
            get(|| async { AgentError::new("not found", Some("not_found")) }),
        )
        .route(
            "/test-error-400",
            get(|| async { AgentError::new("bad input", Some("validation")) }),
        )
        .route(
            "/test-error-504",
            get(|| async { AgentError::new("timeout", Some("timeout")) }),
        )
        .route(
            "/test-error-500",
            get(|| async { AgentError::new("internal error", None) }),
        )
}

async fn get_json(path: &str) -> (StatusCode, Value) {
    let request = Request::builder()
        .uri(path)
        .body(Body::empty())
        .expect("a request");
    let response = app().oneshot(request).await.expect("served");
    let status = response.status();
    let bytes = to_bytes(response.into_body(), usize::MAX)
        .await
        .expect("a body");
    (status, serde_json::from_slice(&bytes).expect("JSON"))
}

#[tokio::test]
async fn a_not_found_error_answers_404_with_its_code() {
    let (status, body) = get_json("/test-error-404").await;
    assert_eq!(status, StatusCode::NOT_FOUND);
    assert_eq!(body["success"], json!(false));
    assert_eq!(body["code"], json!("not_found"));
}

#[tokio::test]
async fn a_validation_error_answers_400() {
    let (status, body) = get_json("/test-error-400").await;
    assert_eq!(status, StatusCode::BAD_REQUEST);
    assert_eq!(body["code"], json!("validation"));
}

#[tokio::test]
async fn a_timeout_error_answers_504() {
    let (status, body) = get_json("/test-error-504").await;
    assert_eq!(status, StatusCode::GATEWAY_TIMEOUT);
    assert_eq!(body["code"], json!("timeout"));
}

/// An error without a code is a server error, and its body has no `code` key.
#[tokio::test]
async fn an_error_without_a_code_answers_500() {
    let (status, body) = get_json("/test-error-500").await;
    assert_eq!(status, StatusCode::INTERNAL_SERVER_ERROR);
    assert_eq!(body["success"], json!(false));
    assert!(body.get("code").is_none(), "{body}");
}

//! What the route tests of the gap-routes slice share. A recorder holds a body as base64 bytes or
//! as a nesting recipe, and a test sends it through the router the way a client on this computer
//! does.

// Every test target includes this module and uses a part of it, so each target sees the rest as
// unused. The items are all used by some target.
#![allow(dead_code)]

use std::net::SocketAddr;

use axum::Router;
use axum::body::{Body, to_bytes};
use axum::extract::ConnectInfo;
use axum::http::Request;
use base64::Engine as _;
use base64::engine::general_purpose::STANDARD as B64;
use serde_json::Value;
use tower::ServiceExt;

/// The port that the apps of these tests listen on.
pub const PORT: u16 = 8081;

pub struct Answer {
    pub status: u16,
    /// The media type of the answer, without its parameters.
    pub kind: String,
    pub text: String,
}

/// The bytes of a body, as a recorder holds them: `b64`, or `repeat` as
/// `[open, count, close, count]` for a nesting that is too long to store.
pub fn body_of(case: &Value) -> Vec<u8> {
    if let Some(encoded) = case.get("b64").and_then(Value::as_str) {
        return B64.decode(encoded).expect("base64");
    }
    let recipe = case["repeat"]
        .as_array()
        .unwrap_or_else(|| panic!("a body needs b64 or repeat: {case}"));
    let count = |index: usize| usize::try_from(recipe[index].as_u64().expect("a count"));
    let text = |index: usize| recipe[index].as_str().expect("a piece of text");
    let opens = text(0).repeat(count(1).expect("a small count"));
    let closes = text(2).repeat(count(3).expect("a small count"));
    format!("{opens}{closes}").into_bytes()
}

/// A POST from this computer. `content_type` is `None` for a request with no such header.
pub async fn post(
    app: &Router,
    target: &str,
    content_type: Option<&str>,
    accept_language: Option<&str>,
    body: Vec<u8>,
) -> Answer {
    send(app, "POST", target, content_type, accept_language, body).await
}

/// A GET from this computer.
pub async fn get(app: &Router, target: &str) -> Answer {
    send(app, "GET", target, None, None, Vec::new()).await
}

/// A request from this computer.
pub async fn send(
    app: &Router,
    method: &str,
    target: &str,
    content_type: Option<&str>,
    accept_language: Option<&str>,
    body: Vec<u8>,
) -> Answer {
    let mut builder = Request::builder()
        .method(method)
        .uri(target)
        .header("host", format!("127.0.0.1:{PORT}"));
    if let Some(value) = content_type {
        builder = builder.header("content-type", value);
    }
    if let Some(value) = accept_language {
        builder = builder.header("accept-language", value);
    }
    let mut request = builder.body(Body::from(body)).expect("request");
    request.extensions_mut().insert(ConnectInfo(SocketAddr::new(
        "127.0.0.1".parse().expect("peer address"),
        50_000,
    )));
    let response = app.clone().oneshot(request).await.expect("served");
    let (parts, body) = response.into_parts();
    let bytes = to_bytes(body, 1 << 22).await.expect("body");
    let kind = parts
        .headers
        .get("content-type")
        .and_then(|value| value.to_str().ok())
        .and_then(|value| value.split(';').next())
        .map(|value| value.trim().to_ascii_lowercase())
        .unwrap_or_default();
    Answer {
        status: parts.status.as_u16(),
        kind,
        text: String::from_utf8_lossy(&bytes).into_owned(),
    }
}

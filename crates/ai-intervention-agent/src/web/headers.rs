//! The outermost middleware: who is asking, the CSP nonce, and the headers on every reply.

use std::net::{IpAddr, Ipv4Addr, SocketAddr};

use axum::extract::{ConnectInfo, Request, State};
use axum::http::header::{self, HeaderName, HeaderValue};
use axum::middleware::Next;
use axum::response::Response;
use base64::Engine as _;
use base64::engine::general_purpose::URL_SAFE_NO_PAD;

use super::limiter::Decision;
use super::state::AppState;

/// The address the request counts under for the rate limiter and the access checks.
#[derive(Debug, Clone, Copy)]
pub struct ClientIp(pub IpAddr);

/// The CSP nonce of this request. A page that carries inline scripts reads it from here.
#[derive(Debug, Clone)]
pub struct Nonce(pub String);

const PERMISSIONS_POLICY: &str =
    "geolocation=(), microphone=(), camera=(), payment=(), usb=(), magnetometer=(), gyroscope=()";

pub async fn apply(State(state): State<AppState>, mut req: Request, next: Next) -> Response {
    let peer = req
        .extensions()
        .get::<ConnectInfo<SocketAddr>>()
        .map_or(IpAddr::V4(Ipv4Addr::LOCALHOST), |c| c.0.ip());
    let nonce = new_nonce();
    let origin = req
        .headers()
        .get(header::ORIGIN)
        .and_then(|v| v.to_str().ok())
        .map(str::to_owned);

    req.extensions_mut().insert(state.clone());
    req.extensions_mut().insert(ClientIp(peer));
    req.extensions_mut().insert(Nonce(nonce.clone()));

    let mut response = next.run(req).await;
    let decision = response.extensions().get::<Decision>().copied();
    let headers = response.headers_mut();

    set(headers, header::CONTENT_SECURITY_POLICY, &csp(&nonce));
    set(headers, header::X_FRAME_OPTIONS, "DENY");
    set(headers, header::X_CONTENT_TYPE_OPTIONS, "nosniff");
    set(headers, header::X_XSS_PROTECTION, "0");
    set(
        headers,
        header::REFERRER_POLICY,
        "strict-origin-when-cross-origin",
    );
    set(
        headers,
        HeaderName::from_static("cross-origin-opener-policy"),
        "same-origin",
    );
    set(
        headers,
        HeaderName::from_static("permissions-policy"),
        PERMISSIONS_POLICY,
    );

    if let Some(d) = decision {
        set(
            headers,
            HeaderName::from_static("x-ratelimit-limit"),
            &d.limit.to_string(),
        );
        set(
            headers,
            HeaderName::from_static("x-ratelimit-remaining"),
            &d.remaining.to_string(),
        );
        set(
            headers,
            HeaderName::from_static("x-ratelimit-reset"),
            &d.reset_at.to_string(),
        );
        if response_is_429(&response) && !response.headers().contains_key(header::RETRY_AFTER) {
            set(
                response.headers_mut(),
                header::RETRY_AFTER,
                &d.retry_after.to_string(),
            );
        }
    }

    let headers = response.headers_mut();
    if let Some(allow) = cors_allow_origin(&state, origin.as_deref()) {
        set(headers, header::ACCESS_CONTROL_ALLOW_ORIGIN, &allow);
        append_vary(headers, "Origin");
    }
    append_vary(headers, "Accept-Encoding");
    response
}

fn response_is_429(response: &Response) -> bool {
    response.status() == axum::http::StatusCode::TOO_MANY_REQUESTS
}

fn csp(nonce: &str) -> String {
    format!(
        "default-src 'self'; script-src 'self' 'nonce-{nonce}'; style-src 'self' 'unsafe-inline'; \
         img-src 'self' data: blob:; font-src 'self' data:; connect-src 'self'; worker-src 'self'; \
         frame-ancestors 'none'; base-uri 'self'; object-src 'none'"
    )
}

/// 16 random bytes in URL-safe base64, the shape of Python's `secrets.token_urlsafe(16)`.
fn new_nonce() -> String {
    let mut bytes = [0u8; 16];
    // The operating system's random source does not fail in practice. If it does, a
    // predictable nonce is worse than no page, so stop.
    getrandom::fill(&mut bytes).expect("operating system random source");
    URL_SAFE_NO_PAD.encode(bytes)
}

/// The origins a browser page may read replies from: the page itself and VS Code webviews.
fn allowed_origins(state: &AppState) -> Vec<String> {
    let mut origins = vec![
        format!("http://localhost:{}", state.port),
        format!("http://127.0.0.1:{}", state.port),
    ];
    if !matches!(state.host.as_str(), "127.0.0.1" | "localhost" | "::1") {
        origins.push(format!("http://{}:{}", state.host, state.port));
    }
    origins
}

/// `Access-Control-Allow-Origin` for a request, or `None` for no CORS headers.
///
/// A request with an `Origin` gets it echoed when it is on the list, else nothing. A request
/// without one gets the first plain origin in sorted order, as Flask-CORS answers.
fn cors_allow_origin(state: &AppState, origin: Option<&str>) -> Option<String> {
    let mut plain = allowed_origins(state);
    match origin {
        Some(origin) => (plain.iter().any(|o| o == origin)
            || origin.starts_with("vscode-webview://"))
        .then(|| origin.to_owned()),
        None => {
            plain.sort();
            plain.into_iter().next()
        }
    }
}

fn set(headers: &mut axum::http::HeaderMap, name: HeaderName, value: &str) {
    if let Ok(v) = HeaderValue::from_str(value) {
        headers.insert(name, v);
    }
}

fn append_vary(headers: &mut axum::http::HeaderMap, token: &'static str) {
    let already = headers
        .get_all(header::VARY)
        .iter()
        .filter_map(|v| v.to_str().ok())
        .any(|v| v.to_ascii_lowercase().contains(&token.to_ascii_lowercase()));
    if !already {
        headers.append(header::VARY, HeaderValue::from_static(token));
    }
}

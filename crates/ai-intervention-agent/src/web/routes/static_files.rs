//! The file routes: favicon, manifest, service worker, fonts, icons, sounds and the static tree.
//!
//! Flask finds the endpoint of a request on the decoded path, so a `%2F` is a slash and a doubled
//! slash earns a redirect. Axum matches the raw path, and its catch-all also takes a rest that
//! starts with a slash. Each pattern below only says which requests reach this module, and
//! [`has_rule`] asks [`routing::route`], which is the Flask URL map written out, whether Flask
//! would route the path as it is. [`dispatch`] then reads the endpoint from the same map. The
//! answer is a [`Sent`], and the compression hook of the Python server runs on it before it
//! becomes a response.
//!
//! The request pipeline of the web core stands in front of these routes. It answers `OPTIONS`, a
//! wrong method, a path that no rule takes, the 308 of a path with doubled slashes, an untrusted
//! host and every error page, and it sets the cache lifetime of the static prefixes, as the
//! `after_request` hook of Python does. A route here serves `GET` and `HEAD`. The Python routes
//! are exempt from the rate limit, and so are these.

use axum::Router;
use axum::extract::{Extension, Request, State};
use axum::http::request::Parts;
use axum::response::Response;
use axum::routing::{MethodRouter, get as axum_get};

use super::pages;
use crate::assets::embedded::Root;
use crate::assets::routing::{self, Endpoint, Routed};
use crate::assets::serve::{self, Ask, SendError, Sent};
use crate::assets::{compress, negotiate};
use crate::web::environ::RequestFacts;
use crate::web::errors;
use crate::web::limiter::{Policy, limited_if};
use crate::web::probe::Candidate;
use crate::web::state::AppState;

/// What the patterns below send here. `{*rest}` takes one or more characters, the way Flask's
/// path converter does, and also a rest that starts with a slash. [`routing::route`] sorts those
/// out. A folder name with nothing after it, such as `/fonts/`, has no pattern. The pipeline
/// answers it as a path without a route, which is what Flask does.
const PATTERNS: [&str; 7] = [
    "/favicon.ico",
    "/manifest.webmanifest",
    "/notification-service-worker.js",
    "/fonts/{*rest}",
    "/icons/{*rest}",
    "/sounds/{*rest}",
    "/static/{*rest}",
];

pub fn routes() -> Router<AppState> {
    PATTERNS.iter().fold(Router::new(), |router, pattern| {
        router.route(pattern, file_route(Policy::Exempt))
    })
}

/// A route that serves `GET` and `HEAD` through [`dispatch`]. It must not take another method.
/// The pipeline learns the methods of a route from the router, and a handler for `OPTIONS` would
/// hide `GET` from it.
pub(super) fn file_route(policy: Policy) -> MethodRouter<AppState> {
    limited_if(axum_get(dispatch), policy, has_rule)
}

/// Whether Flask's URL map routes the path to a file endpoint as it is. A path that only routes
/// after its slashes are merged is for the pipeline to redirect, and a path that no rule takes is
/// its 404. The patterns of axum take both.
fn has_rule(candidate: &Candidate<'_>) -> bool {
    matches!(routing::route(candidate.path, true), Routed::Found { .. })
}

async fn dispatch(
    State(state): State<AppState>,
    Extension(facts): Extension<RequestFacts>,
    request: Request,
) -> Response {
    let (parts, _body) = request.into_parts();
    respond(&state, &facts, &parts)
}

/// The answer to one request. The pipeline sends only the paths that Flask routes to a file
/// endpoint (see [`has_rule`]), so any other path is a 404 here as a guard.
pub(super) fn respond(state: &AppState, facts: &RequestFacts, parts: &Parts) -> Response {
    let view = &facts.view;
    let ask = Ask::from_request(&parts.method, &parts.headers);
    let Routed::Found { endpoint, filename } = routing::route(&view.path, true) else {
        return failure(SendError::NotFound, facts, &ask);
    };
    match endpoint_answer(state, facts, endpoint, &filename, &ask) {
        Ok(sent) => compress::after_request(sent, &ask).into_response(),
        Err(error) => failure(error, facts, &ask),
    }
}

/// The answer to a file that could not be sent. The error pages belong to the web core. A 416
/// is the page of Werkzeug and passes the compression hook like any other answer of a route.
pub(super) fn failure(error: SendError, facts: &RequestFacts, ask: &Ask) -> Response {
    let view = &facts.view;
    match error {
        SendError::NotFound => {
            errors::not_found(&view.path, view.header("accept"), &facts.csp_nonce)
        }
        SendError::RangeNotSatisfiable { length } => {
            let page = serve::range_not_satisfiable(length, ask.head);
            compress::after_request(page, ask).into_response()
        }
        SendError::Render => errors::internal_server_error(),
    }
}

fn endpoint_answer(
    state: &AppState,
    facts: &RequestFacts,
    endpoint: Endpoint,
    filename: &str,
    ask: &Ask,
) -> Result<Sent, SendError> {
    let nonce = facts.csp_nonce.as_str();
    match endpoint {
        Endpoint::Index => pages::index(state, nonce, ask),
        Endpoint::Offline => pages::offline(nonce, ask),
        Endpoint::Favicon => favicon(ask),
        Endpoint::Manifest => manifest(ask),
        Endpoint::ServiceWorker => service_worker(ask),
        Endpoint::Fonts => fonts(),
        Endpoint::Icons => icons(filename, ask),
        Endpoint::Sounds => sounds(filename, ask),
        Endpoint::Css => css(filename, ask),
        Endpoint::Js => js(filename, ask),
        Endpoint::Locales => locales(filename, ask),
        Endpoint::Lottie => lottie(filename, ask),
        Endpoint::Static => builtin_static(filename, ask),
    }
}

/// `str(filename).lower().endswith(extensions)`: the whitelist of a route.
fn has_extension(filename: &str, extensions: &[&str]) -> bool {
    let lowered = filename.to_lowercase();
    !filename.is_empty() && extensions.iter().any(|ext| lowered.ends_with(ext))
}

/// `/favicon.ico`: never cached, so that a new icon shows at once.
fn favicon(ask: &Ask) -> Result<Sent, SendError> {
    let mut sent = negotiate::send_named(Root::Icons, "", "icon.ico", None, ask)?;
    sent.set("content-type", "image/x-icon");
    sent.set("cache-control", "no-cache, no-store, must-revalidate");
    sent.set("pragma", "no-cache");
    sent.set("expires", "0");
    Ok(sent)
}

/// `/manifest.webmanifest`
fn manifest(ask: &Ask) -> Result<Sent, SendError> {
    let mut sent = negotiate::send_named(
        Root::Icons,
        "",
        "manifest.webmanifest",
        Some("application/manifest+json"),
        ask,
    )?;
    sent.set("cache-control", "public, max-age=3600");
    Ok(sent)
}

/// `/notification-service-worker.js`: it may control the whole site and is never cached.
fn service_worker(ask: &Ask) -> Result<Sent, SendError> {
    let mut sent = negotiate::send_named(
        Root::Static,
        "js",
        "notification-service-worker.js",
        None,
        ask,
    )?;
    sent.set("cache-control", "no-cache, no-store, must-revalidate");
    sent.set("service-worker-allowed", "/");
    Ok(sent)
}

/// `/fonts/<filename>`: the route lets six font extensions through and then looks in `fonts/`,
/// which the package does not have. Every font is a 404, and so is every other name.
fn fonts() -> Result<Sent, SendError> {
    Err(SendError::NotFound)
}

/// `/icons/<filename>`
fn icons(filename: &str, ask: &Ask) -> Result<Sent, SendError> {
    let extensions = [
        ".png",
        ".ico",
        ".svg",
        ".webmanifest",
        ".jpg",
        ".jpeg",
        ".gif",
    ];
    if !has_extension(filename, &extensions) {
        return Err(SendError::NotFound);
    }
    negotiate::send_named(Root::Icons, "", filename, None, ask)
}

/// `/sounds/<filename>`
fn sounds(filename: &str, ask: &Ask) -> Result<Sent, SendError> {
    if !has_extension(filename, &[".mp3", ".wav", ".ogg"]) {
        return Err(SendError::NotFound);
    }
    negotiate::send_named(Root::Sounds, "", filename, None, ask)
}

/// `/static/css/<filename>`: the `.min` file when there is one, or a precompressed copy. The
/// route sets a lifetime of a year for a `?v=` URL and a day for the rest, and the cache hook
/// of the pipeline sets the same value over it.
fn css(filename: &str, ask: &Ask) -> Result<Sent, SendError> {
    let actual = negotiate::get_minified_file(Root::Static, "css", filename, ".css");
    negotiate::send_with_optional_gzip(Root::Static, "css", &actual, Some("text/css"), ask)
}

/// `/static/js/<filename>`
fn js(filename: &str, ask: &Ask) -> Result<Sent, SendError> {
    let actual = negotiate::get_minified_file(Root::Static, "js", filename, ".js");
    negotiate::send_with_optional_gzip(
        Root::Static,
        "js",
        &actual,
        Some("application/javascript"),
        ask,
    )
}

/// `/static/locales/<filename>`
fn locales(filename: &str, ask: &Ask) -> Result<Sent, SendError> {
    if !has_extension(filename, &[".json"]) {
        return Err(SendError::NotFound);
    }
    negotiate::send_with_optional_gzip(
        Root::Static,
        "locales",
        filename,
        Some("application/json"),
        ask,
    )
}

/// `/static/lottie/<filename>`
fn lottie(filename: &str, ask: &Ask) -> Result<Sent, SendError> {
    if !has_extension(filename, &[".json"]) {
        return Err(SendError::NotFound);
    }
    negotiate::send_with_optional_gzip(
        Root::Static,
        "lottie",
        filename,
        Some("application/json"),
        ask,
    )
}

/// `/static/<path:filename>`: Flask's own endpoint takes what the routes above leave.
fn builtin_static(filename: &str, ask: &Ask) -> Result<Sent, SendError> {
    let file = serve::find(Root::Static, "", filename).ok_or(SendError::NotFound)?;
    let mut sent = serve::send_file(&file, None, ask)?;
    sent.endpoint_static = true;
    Ok(sent)
}

#[cfg(test)]
mod tests {
    use std::net::SocketAddr;
    use std::sync::Arc;

    use axum::body::to_bytes;
    use axum::http::{Method, StatusCode, header};

    use super::*;
    use crate::config::Config;
    use crate::web::environ::RequestView;

    fn state() -> AppState {
        AppState::for_tests_on("127.0.0.1", 18765, Config::default())
    }

    /// What the pipeline hands to a route for `method` and `target`.
    fn request(method: &str, target: &str, accept: Option<&str>) -> (RequestFacts, Parts) {
        let mut builder = Request::builder()
            .method(Method::from_bytes(method.as_bytes()).expect("method"))
            .uri(target);
        if let Some(accept) = accept {
            builder = builder.header(header::ACCEPT, accept);
        }
        let (parts, ()) = builder.body(()).expect("request").into_parts();
        let view = RequestView::new(
            &parts.method,
            &parts.uri,
            &parts.headers,
            SocketAddr::from(([127, 0, 0, 1], 5000)),
        )
        .expect("a request target");
        let facts = RequestFacts {
            view: Arc::new(view),
            client_ip: "127.0.0.1".to_owned(),
            connection_ip: "127.0.0.1".to_owned(),
            visitor_is_hidden: false,
            csp_nonce: "N".to_owned(),
            limiter_key: "127.0.0.1".to_owned(),
        };
        (facts, parts)
    }

    fn content_type(response: &Response) -> &str {
        response
            .headers()
            .get(header::CONTENT_TYPE)
            .and_then(|value| value.to_str().ok())
            .unwrap_or("")
    }

    #[test]
    fn a_missing_file_gets_the_not_found_page_of_the_web_core() {
        let (facts, _) = request("GET", "/static/nope.css", None);
        let response = failure(SendError::NotFound, &facts, &Ask::default());
        assert_eq!(response.status(), StatusCode::NOT_FOUND);
        assert!(content_type(&response).starts_with("text/html"));
    }

    #[test]
    fn a_client_that_asks_for_json_gets_the_json_error() {
        let (facts, _) = request("GET", "/static/nope.css", Some("application/json"));
        let response = failure(SendError::NotFound, &facts, &Ask::default());
        assert_eq!(response.status(), StatusCode::NOT_FOUND);
        assert!(content_type(&response).starts_with("application/json"));
    }

    #[test]
    fn a_range_beyond_the_file_is_the_416_page_with_the_length() {
        let (facts, _) = request("GET", "/static/css/main.css", None);
        let response = failure(
            SendError::RangeNotSatisfiable { length: 10 },
            &facts,
            &Ask::default(),
        );
        assert_eq!(response.status(), StatusCode::RANGE_NOT_SATISFIABLE);
        assert_eq!(response.headers()[header::CONTENT_RANGE], "bytes */10");
    }

    #[test]
    fn a_template_that_failed_is_the_500_page() {
        let (facts, _) = request("GET", "/", None);
        let response = failure(SendError::Render, &facts, &Ask::default());
        assert_eq!(response.status(), StatusCode::INTERNAL_SERVER_ERROR);
    }

    #[test]
    fn a_path_that_no_rule_takes_is_a_404() {
        let (facts, parts) = request("GET", "/static/", None);
        let response = respond(&state(), &facts, &parts);
        assert_eq!(response.status(), StatusCode::NOT_FOUND);
    }

    #[tokio::test]
    async fn a_head_request_keeps_the_length_of_the_page_and_loses_the_body() {
        let target = "/static/css/main.css";
        let (facts, parts) = request("GET", target, None);
        let get = respond(&state(), &facts, &parts);
        let length = get.headers()[header::CONTENT_LENGTH].clone();
        let page = to_bytes(get.into_body(), usize::MAX).await.expect("body");
        assert_eq!(page.len().to_string(), length.to_str().expect("text"));

        let (facts, parts) = request("HEAD", target, None);
        let head = respond(&state(), &facts, &parts);
        assert_eq!(head.headers()[header::CONTENT_LENGTH], length);
        let body = to_bytes(head.into_body(), usize::MAX).await.expect("body");
        assert!(body.is_empty());
    }
}

//! The file routes: favicon, manifest, service worker, fonts, icons, sounds and the static tree.
//!
//! Flask finds the endpoint of a request on the decoded path, so a `%2F` is a slash and a doubled
//! slash earns a redirect. Axum matches the raw path. Each pattern below only says which requests
//! reach this module. [`dispatch`] then decodes the path and asks [`routing::route`], which is the
//! Flask URL map written out, what the request means. The answer is a [`Sent`]. The cache hook and
//! the compression hook of the Python server run on it before it becomes a response.
//!
//! A miss gives a bare 404 and a wrong method a bare 405 with an `Allow` header. The error pages
//! belong to the web core. The Python routes are exempt from the rate limit, and so are these.

use axum::Router;
use axum::body::Bytes;
use axum::extract::{Request, State};
use axum::http::request::Parts;
use axum::http::{HeaderMap, Method, StatusCode, header};
use axum::response::Response;
use axum::routing::{MethodRouter, get as axum_get};

use super::pages;
use crate::assets::embedded::Root;
use crate::assets::routing::{self, Endpoint, Routed};
use crate::assets::serve::{self, Ask, SendError, Sent};
use crate::assets::{cache, compress, negotiate};
use crate::web::headers::Nonce;
use crate::web::limiter::{Policy, limited};
use crate::web::state::AppState;

/// What the patterns below send here. `{*rest}` takes one or more characters, the way Flask's
/// path converter does.
///
/// The last three are a folder name with nothing after it. No rule matches them and the answer is
/// a 404, but the cache hook of the Python server still covers their prefix and keeps that 404 out
/// of the browser cache. The `/static/` folder has no such hook, so its bare form is left to the
/// web core.
const PATTERNS: [&str; 10] = [
    "/favicon.ico",
    "/manifest.webmanifest",
    "/notification-service-worker.js",
    "/fonts/{*rest}",
    "/icons/{*rest}",
    "/sounds/{*rest}",
    "/static/{*rest}",
    "/fonts/",
    "/icons/",
    "/sounds/",
];

/// The methods that Flask lists for every rule: `GET`, plus the two it adds.
const ALLOW: &str = "GET, HEAD, OPTIONS";

pub fn routes() -> Router<AppState> {
    PATTERNS.iter().fold(Router::new(), |router, pattern| {
        router.route(pattern, file_route(Policy::Exempt))
    })
}

/// A route that sends every method to [`dispatch`]. `GET` and `HEAD` are served, `OPTIONS` gets the
/// automatic answer and the rest get 405. The limit applies to the three methods that a rule has.
pub(super) fn file_route(policy: Policy) -> MethodRouter<AppState> {
    limited(axum_get(dispatch).options(dispatch), policy).fallback(dispatch)
}

async fn dispatch(State(state): State<AppState>, request: Request) -> Response {
    let (parts, _body) = request.into_parts();
    respond(&state, &parts)
}

/// The answer to one request.
fn respond(state: &AppState, parts: &Parts) -> Response {
    let ask = Ask::from_request(&parts.method, &parts.headers);
    let path_info = routing::path_info(parts.uri.path());
    let query = parts.uri.query().unwrap_or("");
    let method_ok = matches!(parts.method, Method::GET | Method::HEAD | Method::OPTIONS);
    // `request.path`: the decoded path with one leading slash. The cache hook reads it.
    let path = format!("/{}", path_info.trim_start_matches('/'));

    let sent = match routing::route(&path_info, method_ok) {
        Routed::Found { endpoint, filename } => {
            if parts.method == Method::OPTIONS {
                options(&ask)
            } else {
                endpoint_answer(state, parts, endpoint, &filename, &ask, query)
            }
        }
        Routed::Redirect { path: target } => redirect(state, parts, &ask, &target, query),
        Routed::NotFound => bare(StatusCode::NOT_FOUND, &ask),
        Routed::MethodNotAllowed => {
            let mut sent = bare(StatusCode::METHOD_NOT_ALLOWED, &ask);
            sent.set("allow", ALLOW);
            sent
        }
    };
    finish(sent, &ask, &path, cache::query_has_version(query))
}

/// The hooks that run after a view: the cache lifetime, then compression.
fn finish(mut sent: Sent, ask: &Ask, path: &str, versioned: bool) -> Response {
    cache::apply(&mut sent.headers, sent.status, path, versioned);
    compress::after_request(sent, ask).into_response()
}

/// An answer with no body and no headers. The web core turns a 404 or a 405 like this into its
/// error page.
pub(super) fn bare(status: StatusCode, ask: &Ask) -> Sent {
    Sent {
        status,
        headers: HeaderMap::new(),
        body: Bytes::new(),
        head: ask.head,
        streamed: false,
        endpoint_static: false,
    }
}

/// Flask's automatic answer to `OPTIONS`: 200, an `Allow` header and an empty page.
fn options(ask: &Ask) -> Sent {
    let mut sent = bare(StatusCode::OK, ask);
    sent.set("allow", ALLOW);
    sent.set("content-type", "text/html; charset=utf-8");
    sent.set("content-length", "0");
    sent
}

/// Werkzeug's 308 to the path with its doubled slashes merged.
fn redirect(state: &AppState, parts: &Parts, ask: &Ask, target: &str, query: &str) -> Sent {
    let host = serve::header_text(&parts.headers, &header::HOST);
    let fallback = format!("{}:{}", state.host, state.port);
    let (url, location) = routing::redirect_location(host.as_deref(), &fallback, target, query);
    let page = routing::redirect_page(&url);
    let mut sent = bare(StatusCode::PERMANENT_REDIRECT, ask);
    sent.set("content-type", "text/html; charset=utf-8");
    sent.set("location", &location);
    sent.set("content-length", &page.len().to_string());
    sent.body = Bytes::from(page);
    sent
}

fn endpoint_answer(
    state: &AppState,
    parts: &Parts,
    endpoint: Endpoint,
    filename: &str,
    ask: &Ask,
    query: &str,
) -> Sent {
    let versioned = cache::query_has_version(query);
    let nonce = parts
        .extensions
        .get::<Nonce>()
        .map_or("", |nonce| nonce.0.as_str());
    let sent = match endpoint {
        Endpoint::Index => return pages::index(state, nonce, ask),
        Endpoint::Offline => return pages::offline(nonce, ask),
        Endpoint::Favicon => favicon(ask),
        Endpoint::Manifest => manifest(ask),
        Endpoint::ServiceWorker => service_worker(ask),
        Endpoint::Fonts => fonts(),
        Endpoint::Icons => icons(filename, ask),
        Endpoint::Sounds => sounds(filename, ask),
        Endpoint::Css => css(filename, ask, versioned),
        Endpoint::Js => js(filename, ask, versioned),
        Endpoint::Locales => locales(filename, ask, versioned),
        Endpoint::Lottie => lottie(filename, ask),
        Endpoint::Static => builtin_static(filename, ask),
    };
    match sent {
        Ok(sent) => sent,
        Err(SendError::NotFound) => bare(StatusCode::NOT_FOUND, ask),
        Err(SendError::RangeNotSatisfiable { length }) => {
            serve::range_not_satisfiable(length, ask.head)
        }
    }
}

/// `str(filename).lower().endswith(extensions)`: the whitelist of a route.
fn has_extension(filename: &str, extensions: &[&str]) -> bool {
    let lowered = filename.to_lowercase();
    !filename.is_empty() && extensions.iter().any(|ext| lowered.ends_with(ext))
}

/// The lifetime that a route sets itself: a year for a versioned URL, a day for the rest.
fn lifetime(versioned: bool) -> &'static str {
    if versioned {
        "public, max-age=31536000, immutable"
    } else {
        "public, max-age=86400"
    }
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

/// `/static/css/<filename>`: the `.min` file when there is one, or a precompressed copy.
fn css(filename: &str, ask: &Ask, versioned: bool) -> Result<Sent, SendError> {
    let actual = negotiate::get_minified_file(Root::Static, "css", filename, ".css");
    let mut sent =
        negotiate::send_with_optional_gzip(Root::Static, "css", &actual, Some("text/css"), ask)?;
    sent.set("cache-control", lifetime(versioned));
    Ok(sent)
}

/// `/static/js/<filename>`
fn js(filename: &str, ask: &Ask, versioned: bool) -> Result<Sent, SendError> {
    let actual = negotiate::get_minified_file(Root::Static, "js", filename, ".js");
    let mut sent = negotiate::send_with_optional_gzip(
        Root::Static,
        "js",
        &actual,
        Some("application/javascript"),
        ask,
    )?;
    sent.set("cache-control", lifetime(versioned));
    Ok(sent)
}

/// `/static/locales/<filename>`
fn locales(filename: &str, ask: &Ask, versioned: bool) -> Result<Sent, SendError> {
    if !has_extension(filename, &[".json"]) {
        return Err(SendError::NotFound);
    }
    let mut sent = negotiate::send_with_optional_gzip(
        Root::Static,
        "locales",
        filename,
        Some("application/json"),
        ask,
    )?;
    sent.set("cache-control", lifetime(versioned));
    Ok(sent)
}

/// `/static/lottie/<filename>`: the cache hook sets the lifetime.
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

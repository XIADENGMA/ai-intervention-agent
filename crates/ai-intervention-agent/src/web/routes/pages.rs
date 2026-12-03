//! The main page at `/` and the offline page at `/offline.html`.
//!
//! Both are templates. `/` follows the default rate limit and `/offline.html` is exempt, as in
//! the Python server. The routes share the dispatcher of the file routes, so a wrong method, an
//! `OPTIONS` request and a `HEAD` request are answered the same way for every route.
//!
//! `/` is the WebAssembly page. A server that holds no build of it answers a plain page that says
//! to run `cargo xtask build-ui`.

use axum::Router;
use axum::body::Bytes;
use axum::http::StatusCode;

use super::static_files::file_route;
use crate::assets::serve::{Ask, SendError, Sent};
use crate::assets::template::{self, Index};
use crate::web::limiter::Policy;
use crate::web::state::AppState;
use crate::web::wasm_ui;

pub fn routes() -> Router<AppState> {
    Router::new()
        .route("/", file_route(Policy::Default))
        .route("/offline.html", file_route(Policy::Exempt))
}

/// `index()`: `web_ui.html` with the language and the banner state from the settings, and the
/// version of the build for the loader. The answer carries the mark that gives it the CSP for a
/// module. A server with no build answers the plain page instead, with status 503.
pub(super) fn index(state: &AppState, nonce: &str, ask: &Ask) -> Result<Sent, SendError> {
    let ui = &state.settings.wasm_ui;
    let Some(version) = ui.version() else {
        return Ok(not_built(ui.problem().unwrap_or_default(), ask));
    };
    let config = state.config.snapshot();
    let mut sent = page(
        template::render_index(&Index {
            nonce,
            language: &config.web_ui.language,
            ios_a2hs_dismissed: config.web_ui.ios_a2hs_hint_dismissed,
            wasm_version: version,
        }),
        ask,
    )?;
    sent.wasm_page = true;
    Ok(sent)
}

/// The plain page of a server that has no build. A browser must not keep it: the next build
/// replaces it.
fn not_built(problem: &str, ask: &Ask) -> Sent {
    let html = wasm_ui::missing_page(problem);
    let mut sent = Sent::new(StatusCode::SERVICE_UNAVAILABLE, ask.head);
    sent.set("content-type", "text/html; charset=utf-8");
    sent.set("content-length", &html.len().to_string());
    sent.set("cache-control", "no-store");
    sent.body = Bytes::from(html);
    sent
}

/// `serve_offline_html()`: the page that the service worker shows when the server is away. It may
/// be cached for ten minutes.
pub(super) fn offline(nonce: &str, ask: &Ask) -> Result<Sent, SendError> {
    let mut sent = page(template::render_offline(nonce), ask)?;
    sent.set("cache-control", "public, max-age=600");
    Ok(sent)
}

/// A rendered page as an answer held in memory. A template that fails is a 500, which the web
/// core dresses as its error page.
fn page(rendered: Result<String, minijinja::Error>, ask: &Ask) -> Result<Sent, SendError> {
    let html = rendered.map_err(|error| {
        tracing::error!(%error, "a page template failed to render");
        SendError::Render
    })?;
    let mut sent = Sent::new(StatusCode::OK, ask.head);
    sent.set("content-type", "text/html; charset=utf-8");
    sent.set("content-length", &html.len().to_string());
    sent.body = Bytes::from(html);
    Ok(sent)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_template_that_fails_is_a_render_error() {
        let broken = minijinja::Error::new(minijinja::ErrorKind::InvalidOperation, "broken");
        assert!(matches!(
            page(Err(broken), &Ask::default()),
            Err(SendError::Render)
        ));
    }

    #[test]
    fn a_server_with_no_build_answers_a_plain_page_that_says_what_to_run() {
        let sent = not_built("no build was loaded", &Ask::default());
        assert_eq!(sent.status, StatusCode::SERVICE_UNAVAILABLE);
        assert_eq!(sent.headers["content-type"], "text/html; charset=utf-8");
        assert_eq!(sent.headers["cache-control"], "no-store");
        assert_eq!(sent.headers["content-length"], sent.body.len().to_string());
        let html = String::from_utf8(sent.body.to_vec()).expect("text");
        assert!(html.contains("cargo xtask build-ui"));
        assert!(!sent.wasm_page, "the plain page needs no module in its CSP");
    }

    #[test]
    fn the_offline_page_may_be_cached_for_ten_minutes() {
        let sent = offline("N", &Ask::default()).expect("the offline page");
        assert_eq!(sent.status, StatusCode::OK);
        assert_eq!(sent.headers["cache-control"], "public, max-age=600");
        assert_eq!(sent.headers["content-type"], "text/html; charset=utf-8");
        assert_eq!(sent.headers["content-length"], sent.body.len().to_string());
    }
}

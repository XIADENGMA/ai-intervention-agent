//! The headers that the request layer puts on every answer.
//!
//! Python registers them as `after_request` hooks. They run in reverse order of registration:
//! the security headers and the cache policy first, then the rate-limit headers, then
//! `Vary: Accept-Encoding` of Flask-Compress, and the CORS headers last. The pipeline calls the
//! functions here in that order.

use std::net::IpAddr;

use axum::http::{HeaderName, HeaderValue, StatusCode, header};
use axum::response::Response;
use base64::Engine as _;
use base64::engine::general_purpose::URL_SAFE_NO_PAD;

use super::environ::RequestView;
use super::limiter::Decision;

/// The address the request counts under: the visitor behind a proxy on this computer, else the
/// peer. Handlers that need the text as Python has it read `RequestFacts` instead.
#[derive(Debug, Clone, Copy)]
pub struct ClientIp(pub IpAddr);

/// The CSP nonce of this request. A page that carries inline scripts reads it from here.
#[derive(Debug, Clone)]
pub struct Nonce(pub String);

const PERMISSIONS_POLICY: &str =
    "geolocation=(), microphone=(), camera=(), payment=(), usb=(), magnetometer=(), gyroscope=()";

const CSP_PREFIX: &str = "default-src 'self'; script-src 'self' 'nonce-";
/// The prefix of the answer that is the WebAssembly page. The token lets the browser compile the
/// module. It does not let any script call `eval`.
const CSP_PREFIX_WASM: &str = "default-src 'self'; script-src 'self' 'wasm-unsafe-eval' 'nonce-";
const CSP_SUFFIX: &str = "'; style-src 'self' 'unsafe-inline'; img-src 'self' data: blob:; \
                          font-src 'self' data:; connect-src 'self'; worker-src 'self'; \
                          frame-ancestors 'none'; base-uri 'self'; object-src 'none'";

/// `_build_csp_header`. An empty nonce is what a refused request gets, because the nonce is made
/// after the access check passed.
pub fn csp(nonce: &str) -> String {
    csp_for(nonce, false)
}

/// [`csp`], and for the WebAssembly page the same header with `'wasm-unsafe-eval'` after `'self'`
/// in `script-src`. Nothing else in the header changes.
pub fn csp_for(nonce: &str, wasm_page: bool) -> String {
    let prefix = if wasm_page {
        CSP_PREFIX_WASM
    } else {
        CSP_PREFIX
    };
    format!("{prefix}{nonce}{CSP_SUFFIX}")
}

/// 16 random bytes in URL-safe base64 without padding: `secrets.token_urlsafe(16)`.
pub fn new_nonce() -> String {
    let mut bytes = [0u8; 16];
    // A server that cannot read random bytes has no safe nonce to give. Stopping is better than
    // a guessable value.
    getrandom::fill(&mut bytes).expect("the operating system random source failed");
    URL_SAFE_NO_PAD.encode(bytes)
}

fn set(response: &mut Response, name: HeaderName, value: &str) {
    if let Ok(value) = HeaderValue::from_str(value) {
        response.headers_mut().insert(name, value);
    }
}

/// `add_security_headers`: the fixed set, and the cache policy of the static paths.
pub fn add_security_headers(response: &mut Response, nonce: &str, view: &RequestView) {
    add_security_headers_for(response, nonce, view, false);
}

/// [`add_security_headers`] for an answer that may be the WebAssembly page. Only that answer needs
/// the token. For every other answer it is the same function.
pub fn add_security_headers_for(
    response: &mut Response,
    nonce: &str,
    view: &RequestView,
    wasm_page: bool,
) {
    set(
        response,
        header::CONTENT_SECURITY_POLICY,
        &csp_for(nonce, wasm_page),
    );
    set(response, header::X_FRAME_OPTIONS, "DENY");
    set(response, header::X_CONTENT_TYPE_OPTIONS, "nosniff");
    set(response, header::X_XSS_PROTECTION, "0");
    set(
        response,
        header::REFERRER_POLICY,
        "strict-origin-when-cross-origin",
    );
    set(
        response,
        HeaderName::from_static("cross-origin-opener-policy"),
        "same-origin",
    );
    set(
        response,
        HeaderName::from_static("permissions-policy"),
        PERMISSIONS_POLICY,
    );
    if let Some(policy) = cache_policy(view) {
        // The long lifetimes are for files that were served. A browser keeps an error with the
        // same header for a day, or for a year with a `?v=` URL.
        let value = if response.status().as_u16() < 400 {
            policy
        } else {
            "no-store"
        };
        set(response, header::CACHE_CONTROL, value);
    }
}

/// The `Cache-Control` of a static path, or `None` for any other path.
fn cache_policy(view: &RequestView) -> Option<&'static str> {
    let path = view.path.as_str();
    if ["/static/js/", "/static/css/", "/static/locales/"]
        .iter()
        .any(|prefix| path.starts_with(prefix))
    {
        let versioned = view.query_first("v").is_some_and(|v| !v.is_empty());
        return Some(if versioned {
            "public, max-age=31536000, immutable"
        } else {
            "public, max-age=86400"
        });
    }
    if path.starts_with("/static/lottie/") || path.starts_with("/fonts/") {
        return Some("public, max-age=2592000, immutable");
    }
    if path.starts_with("/sounds/") || (path.starts_with("/icons/") && !path.ends_with(".ico")) {
        return Some("public, max-age=604800");
    }
    None
}

/// `_aiia_add_rate_limit_headers`. A `Retry-After` that another layer set stays.
pub fn add_rate_limit_headers(response: &mut Response, decision: Option<Decision>) {
    let Some(decision) = decision else {
        return;
    };
    set(
        response,
        HeaderName::from_static("x-ratelimit-limit"),
        &decision.limit.to_string(),
    );
    set(
        response,
        HeaderName::from_static("x-ratelimit-remaining"),
        &decision.remaining.to_string(),
    );
    set(
        response,
        HeaderName::from_static("x-ratelimit-reset"),
        &decision.reset_at.to_string(),
    );
    if response.status() == StatusCode::TOO_MANY_REQUESTS
        && !response.headers().contains_key(header::RETRY_AFTER)
    {
        set(
            response,
            header::RETRY_AFTER,
            &decision.retry_after.to_string(),
        );
    }
}

/// The `Vary` part of Flask-Compress: `Accept-Encoding` joins the first `Vary` header, and that
/// one header replaces all of them. Compressing the body is not done here.
pub fn add_vary_accept_encoding(response: &mut Response) {
    let current = response
        .headers()
        .get(header::VARY)
        .and_then(|value| value.to_str().ok())
        .unwrap_or("")
        .to_owned();
    if current.is_empty() {
        set(response, header::VARY, "Accept-Encoding");
    } else if !current.to_lowercase().contains("accept-encoding") {
        set(
            response,
            header::VARY,
            &format!("{current}, Accept-Encoding"),
        );
    }
}

/// Flask-CORS adds its headers as new lines. `Vary: Origin` is a line of its own.
pub fn add_cors_headers(response: &mut Response, headers: Vec<(&'static str, String)>) {
    for (name, value) in headers {
        if let (Ok(name), Ok(value)) = (
            HeaderName::from_bytes(name.as_bytes()),
            HeaderValue::from_str(&value),
        ) {
            response.headers_mut().append(name, value);
        }
    }
}

#[cfg(test)]
mod tests {
    use axum::http::{HeaderMap, Method, Uri};
    use axum::response::IntoResponse;

    use super::*;

    fn view(target: &str) -> RequestView {
        RequestView::new(
            &Method::GET,
            &target.parse::<Uri>().expect("uri"),
            &HeaderMap::new(),
            "127.0.0.1:1".parse().expect("peer"),
        )
        .expect("view")
    }

    fn response(status: StatusCode) -> Response {
        status.into_response()
    }

    fn text<'a>(response: &'a Response, name: &str) -> Option<&'a str> {
        response.headers().get(name).and_then(|v| v.to_str().ok())
    }

    #[test]
    fn the_csp_names_the_nonce_and_an_empty_nonce_stays_a_valid_text() {
        assert!(csp("abc").starts_with("default-src 'self'; script-src 'self' 'nonce-abc'; "));
        assert!(csp("").contains("'nonce-'; style-src"));
        assert!(csp("x").ends_with("base-uri 'self'; object-src 'none'"));
    }

    /// The header as the Python server sends it, written out in full so that a change of the
    /// constants cannot change this expectation with it.
    const OLD_CSP: &str = "default-src 'self'; script-src 'self' 'nonce-abc'; style-src 'self' \
                           'unsafe-inline'; img-src 'self' data: blob:; font-src 'self' data:; \
                           connect-src 'self'; worker-src 'self'; frame-ancestors 'none'; \
                           base-uri 'self'; object-src 'none'";

    #[test]
    fn an_answer_that_is_not_the_page_has_the_old_header_byte_for_byte() {
        assert_eq!(csp("abc"), OLD_CSP);
        assert_eq!(csp_for("abc", false), OLD_CSP);
    }

    #[test]
    fn the_wasm_page_gets_the_module_token_and_nothing_else() {
        let on = csp_for("abc", true);
        assert!(
            on.starts_with(
                "default-src 'self'; script-src 'self' 'wasm-unsafe-eval' 'nonce-abc'; style-src"
            ),
            "{on}"
        );
        assert_eq!(on.replace(" 'wasm-unsafe-eval'", ""), OLD_CSP);
        assert!(
            !on.contains("'unsafe-eval'"),
            "a script may compile a module and may not call eval"
        );
    }

    #[test]
    fn the_mark_picks_the_header_for_every_status_and_the_old_signature_means_no_mark() {
        for status in [
            StatusCode::OK,
            StatusCode::NOT_MODIFIED,
            StatusCode::NOT_FOUND,
            StatusCode::TOO_MANY_REQUESTS,
        ] {
            let mut on = response(status);
            add_security_headers_for(&mut on, "abc", &view("/static/js/wasm/boot.js"), true);
            assert_eq!(
                text(&on, "content-security-policy"),
                Some(csp_for("abc", true).as_str()),
                "{status}"
            );
            let mut off = response(status);
            add_security_headers_for(&mut off, "abc", &view("/static/js/wasm/boot.js"), false);
            assert_eq!(
                text(&off, "content-security-policy"),
                Some(OLD_CSP),
                "{status}"
            );
            let mut old = response(status);
            add_security_headers(&mut old, "abc", &view("/static/js/wasm/boot.js"));
            assert_eq!(text(&old, "content-security-policy"), Some(OLD_CSP));
        }
    }

    #[test]
    fn the_mark_changes_nothing_but_that_header() {
        let mut on = response(StatusCode::OK);
        add_security_headers_for(&mut on, "abc", &view("/static/js/wasm/app.js?v=1"), true);
        let mut off = response(StatusCode::OK);
        add_security_headers_for(&mut off, "abc", &view("/static/js/wasm/app.js?v=1"), false);
        let mut names: Vec<_> = on.headers().keys().map(|name| name.as_str()).collect();
        let mut others: Vec<_> = off.headers().keys().map(|name| name.as_str()).collect();
        names.sort_unstable();
        others.sort_unstable();
        assert_eq!(names, others);
        for name in names
            .into_iter()
            .filter(|n| *n != "content-security-policy")
        {
            assert_eq!(text(&on, name), text(&off, name), "{name}");
        }
    }

    #[test]
    fn a_nonce_is_22_url_safe_characters() {
        let nonce = new_nonce();
        assert_eq!(nonce.len(), 22);
        assert!(
            nonce
                .bytes()
                .all(|b| b.is_ascii_alphanumeric() || b == b'-' || b == b'_')
        );
        assert_ne!(nonce, new_nonce());
    }

    #[test]
    fn static_paths_get_a_cache_policy_and_an_error_gets_none() {
        let mut ok = response(StatusCode::OK);
        add_security_headers(&mut ok, "n", &view("/static/js/code-highlight.js?v=3"));
        assert_eq!(
            text(&ok, "cache-control"),
            Some("public, max-age=31536000, immutable")
        );
        let mut plain = response(StatusCode::OK);
        add_security_headers(&mut plain, "n", &view("/static/css/a.css?v="));
        assert_eq!(text(&plain, "cache-control"), Some("public, max-age=86400"));
        let mut missing = response(StatusCode::NOT_FOUND);
        add_security_headers(&mut missing, "n", &view("/fonts/a.woff2"));
        assert_eq!(text(&missing, "cache-control"), Some("no-store"));
        let mut icon = response(StatusCode::OK);
        add_security_headers(&mut icon, "n", &view("/icons/a.png"));
        assert_eq!(text(&icon, "cache-control"), Some("public, max-age=604800"));
        let mut favicon = response(StatusCode::OK);
        add_security_headers(&mut favicon, "n", &view("/icons/a.ico"));
        assert_eq!(text(&favicon, "cache-control"), None);
        let mut api = response(StatusCode::OK);
        add_security_headers(&mut api, "n", &view("/api/health"));
        assert_eq!(text(&api, "cache-control"), None);
        assert_eq!(text(&api, "x-frame-options"), Some("DENY"));
    }

    #[test]
    fn a_refusal_keeps_its_retry_after() {
        let decision = Decision {
            allowed: false,
            limit: 10,
            remaining: 0,
            reset_at: 100,
            retry_after: 3,
        };
        let mut limited = response(StatusCode::TOO_MANY_REQUESTS);
        add_rate_limit_headers(&mut limited, Some(decision));
        assert_eq!(text(&limited, "retry-after"), Some("3"));
        assert_eq!(text(&limited, "x-ratelimit-limit"), Some("10"));
        let mut wall = response(StatusCode::TOO_MANY_REQUESTS);
        wall.headers_mut()
            .insert(header::RETRY_AFTER, HeaderValue::from_static("42"));
        add_rate_limit_headers(&mut wall, Some(decision));
        assert_eq!(text(&wall, "retry-after"), Some("42"));
        let mut none = response(StatusCode::OK);
        add_rate_limit_headers(&mut none, None);
        assert_eq!(text(&none, "x-ratelimit-limit"), None);
    }

    #[test]
    fn vary_joins_accept_encoding_once() {
        let mut empty = response(StatusCode::OK);
        add_vary_accept_encoding(&mut empty);
        assert_eq!(text(&empty, "vary"), Some("Accept-Encoding"));
        let mut cookie = response(StatusCode::OK);
        cookie
            .headers_mut()
            .insert(header::VARY, HeaderValue::from_static("Cookie"));
        add_vary_accept_encoding(&mut cookie);
        assert_eq!(text(&cookie, "vary"), Some("Cookie, Accept-Encoding"));
        add_vary_accept_encoding(&mut cookie);
        assert_eq!(text(&cookie, "vary"), Some("Cookie, Accept-Encoding"));
    }

    #[test]
    fn cors_headers_are_added_as_lines() {
        let mut answer = response(StatusCode::OK);
        add_vary_accept_encoding(&mut answer);
        add_cors_headers(
            &mut answer,
            vec![
                ("Access-Control-Allow-Origin", "http://a".to_owned()),
                ("Vary", "Origin".to_owned()),
            ],
        );
        let varies: Vec<_> = answer.headers().get_all("vary").iter().collect();
        assert_eq!(varies.len(), 2);
        assert_eq!(
            text(&answer, "access-control-allow-origin"),
            Some("http://a")
        );
    }
}

//! The checks that run before a route: the access list, the cross-origin check and the token
//! wall. Port of the `before_request` hooks of `web_ui_security.py` and `web_ui_routes/auth.py`.
//!
//! Each check answers `None` to let the request through, or the response that refuses it.

use std::sync::atomic::{AtomicBool, Ordering};

use axum::http::{HeaderValue, StatusCode, header};
use axum::response::Response;
use serde_json::json;

use super::access::{
    bind_host_is_loopback, bind_host_is_wildcard, carries_forwarding_headers, is_loopback_address,
};
use super::auth::{
    credentials_match, extract_presented_token, is_public_path, session_cookie_matches,
    session_cookie_name, token_matches,
};
use super::environ::{RequestFacts, RequestView};
use super::errors;
use super::hosts::{UntrustedHost, is_network_card_address};
use super::origin::{allowed_write_origins, is_cross_origin_write, may_change_state};
use super::pages::{ErrorPage, SignInPage, render_sign_in};
use super::state::AppState;

/// Why the wall refuses a client. The names are the `error` values of the JSON answer.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Refusal {
    TokenRequired,
    InvalidToken,
    TooManyAttempts,
    TokenNotConfigured,
}

impl Refusal {
    pub fn code(self) -> &'static str {
        match self {
            Self::TokenRequired => "token_required",
            Self::InvalidToken => "invalid_token",
            Self::TooManyAttempts => "too_many_attempts",
            Self::TokenNotConfigured => "token_not_configured",
        }
    }

    fn status(self) -> StatusCode {
        match self {
            Self::TooManyAttempts => StatusCode::TOO_MANY_REQUESTS,
            _ => StatusCode::UNAUTHORIZED,
        }
    }
}

const TOKEN_REQUIRED: &str = "This Web UI listens beyond this computer, so it needs the API token. \
    Send it in the header 'Authorization: Bearer <token>' or 'X-API-Token: <token>', \
    or sign in on the page.";
const INVALID_TOKEN: &str = "The API token is not right.";
const TOO_MANY_ATTEMPTS: &str = "Too many wrong tokens from this address. Wait {wait} seconds.";

// A Web UI that listens on every address answers on `127.0.0.1`, so this computer can make the
// token with the route. A Web UI that listens on one address does not answer there, so the token
// goes into the file.
const NOT_SET_ON_EVERY_ADDRESS: &str = "This Web UI listens beyond this computer, but \
    network_security.api_token is not set, so it refuses every client except this computer. \
    On this computer, run: curl -X POST http://127.0.0.1:{port}/api/system/rotate-api-token";
const NOT_SET_ON_ONE_ADDRESS: &str = "This Web UI listens on {host}, but \
    network_security.api_token is not set, so it refuses every client. That includes the MCP \
    server on this computer, which connects to {host}. Set api_token under [network_security] \
    in config.toml to a text of at least 16 characters. The change applies within about 2 \
    seconds.";

/// `refuse`: the answer to a client that may not pass. A browser that asks for a page gets the
/// sign-in page. Anything else gets JSON. `TooManyAttempts` is a 429 with `Retry-After`, the rest
/// are 401 with `WWW-Authenticate`. Neither is cached.
pub fn refuse(
    state: &AppState,
    view: &RequestView,
    csp_nonce: &str,
    refusal: Refusal,
    wait_seconds: u64,
) -> Response {
    let on_every_address = bind_host_is_wildcard(&state.host);
    let status = refusal.status();
    let mut response =
        if matches!(view.method.as_str(), "GET" | "HEAD") && !view.path.starts_with("/api/") {
            errors::html(
                status,
                render_sign_in(&SignInPage {
                    token_configured: refusal != Refusal::TokenNotConfigured,
                    can_make_token_here: on_every_address,
                    port: state.port,
                    wait_seconds,
                    csp_nonce,
                }),
            )
        } else {
            let template = match refusal {
                Refusal::TokenRequired => TOKEN_REQUIRED,
                Refusal::InvalidToken => INVALID_TOKEN,
                Refusal::TooManyAttempts => TOO_MANY_ATTEMPTS,
                Refusal::TokenNotConfigured if on_every_address => NOT_SET_ON_EVERY_ADDRESS,
                Refusal::TokenNotConfigured => NOT_SET_ON_ONE_ADDRESS,
            };
            let message = template
                .replace("{host}", &state.host)
                .replace("{port}", &state.port.to_string())
                .replace("{wait}", &wait_seconds.to_string());
            errors::json(
                status,
                &json!({ "success": false, "error": refusal.code(), "message": message }),
            )
        };
    let headers = response.headers_mut();
    headers.insert(header::CACHE_CONTROL, HeaderValue::from_static("no-store"));
    if status == StatusCode::UNAUTHORIZED {
        headers.insert(
            header::WWW_AUTHENTICATE,
            HeaderValue::from_static("Bearer realm=\"ai-intervention-agent\""),
        );
    }
    if wait_seconds > 0
        && let Ok(value) = HeaderValue::from_str(&wait_seconds.to_string())
    {
        headers.insert(header::RETRY_AFTER, value);
    }
    response
}

/// Logs a line once per process. Python's `warning_once` keeps one line per key.
pub(super) fn first_time(flag: &AtomicBool) -> bool {
    !flag.swap(true, Ordering::Relaxed)
}

/// `abort(403)` of the access check: the Werkzeug page of a refused client.
pub fn forbidden() -> Response {
    errors::error_page(ErrorPage::Forbidden, None)
}

/// `reject_cross_origin_writes`: a page of another origin may not cause a write. A `Host` that
/// the Web UI does not answer to is a 400 here, as `request.host` raises before the check.
pub fn reject_cross_origin_writes(
    state: &AppState,
    view: &RequestView,
    host: &Result<String, UntrustedHost>,
) -> Option<Response> {
    if !may_change_state(&view.method, &view.path) {
        return None;
    }
    let host = match host {
        Ok(host) => host,
        Err(untrusted) => {
            return Some(errors::error_page(
                ErrorPage::BadRequest,
                Some(&untrusted.description()),
            ));
        }
    };
    let origin = view.header("origin");
    let fetch_site = view.header("sec-fetch-site");
    let configured = state.config.snapshot().web_ui.external_base_url.clone();
    let allowed = allowed_write_origins(
        &state.host,
        state.port,
        &[
            state.settings.external_base_url.as_str(),
            configured.as_str(),
        ],
    );
    if !is_cross_origin_write(&view.method, origin, fetch_site, host, &allowed, &view.path) {
        return None;
    }
    tracing::warn!(
        "refused a cross-origin write: {} {} (Origin={:?}, Host={host:?}, Sec-Fetch-Site={:?}); \
         behind a reverse proxy that rewrites Host, set web_ui.external_base_url",
        view.method,
        view.path,
        origin.unwrap_or("").chars().take(200).collect::<String>(),
        fetch_site.unwrap_or(""),
    );
    Some(errors::json_text(
        StatusCode::FORBIDDEN,
        CROSS_ORIGIN_REFUSAL.to_owned(),
    ))
}

/// The body of the refusal. Python writes it with `json.dumps`, not `jsonify`: the keys keep their
/// order, `, ` and `: ` separate the items, and no line break follows.
const CROSS_ORIGIN_REFUSAL: &str = "{\"success\": false, \"error\": \"cross_origin_write_blocked\", \
    \"message\": \"State-changing requests must come from the Web UI's own origin. Behind a \
    reverse proxy that rewrites Host, set web_ui.external_base_url to the public address.\"}";

/// `_remote_clients_need_token`: does this Web UI listen beyond this computer?
pub fn remote_clients_need_token(state: &AppState) -> bool {
    !bind_host_is_loopback(&state.host)
}

/// How serious a line of the start-up notice is.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum NoticeLevel {
    Info,
    Warning,
}

/// `_check_token_wall_at_startup`, without the logging: what to tell the operator, once, about
/// the token wall. `None` when the Web UI listens on this computer only. The texts are English,
/// where Python writes Chinese log lines; no client reads them.
pub fn token_wall_notice(
    host: &str,
    port: u16,
    token_is_set: bool,
) -> Option<(NoticeLevel, String)> {
    if bind_host_is_loopback(host) {
        return None;
    }
    let on_every_address = bind_host_is_wildcard(host);
    if token_is_set {
        let also = if on_every_address {
            " (opening it as ai.local or by an address of a network card of this computer \
             counts as local)"
        } else {
            ""
        };
        return Some((
            NoticeLevel::Info,
            format!(
                "the Web UI listens on {host}, so a visitor from beyond this computer must show \
                 network_security.api_token first{also}"
            ),
        ));
    }
    let fix = if on_every_address {
        format!(
            "To let other devices in, run on this computer: \
             curl -X POST http://127.0.0.1:{port}/api/system/rotate-api-token"
        )
    } else {
        format!(
            "The MCP server on this computer connects to {host}, so it is refused too. Set \
             api_token under [network_security] in config.toml to a text of at least 16 \
             characters. The change applies within about 2 seconds."
        )
    };
    Some((
        NoticeLevel::Warning,
        format!(
            "the Web UI listens on {host}, which is more than this computer, but \
             network_security.api_token is not set. Every device except this computer gets a \
             401. {fix}"
        ),
    ))
}

/// Write the notice of [`token_wall_notice`] to the log, as Python does when the Web UI is built.
pub fn announce_token_wall(state: &AppState) {
    let token_is_set = !configured_api_token(state).is_empty();
    match token_wall_notice(&state.host, state.port, token_is_set) {
        Some((NoticeLevel::Info, text)) => tracing::info!("{text}"),
        Some((NoticeLevel::Warning, text)) => tracing::warn!("{text}"),
        None => {}
    }
}

/// `_client_is_on_this_computer`: is the client of this request a person or a program on this
/// computer? A loopback address says so. On a Web UI that listens on every address an address of
/// one of this computer's network cards says so too, unless the request is a visitor of a proxy.
pub fn client_is_on_this_computer(
    state: &AppState,
    view: &RequestView,
    facts: &RequestFacts,
    client: &str,
) -> bool {
    if facts.visitor_is_hidden {
        return false;
    }
    if is_loopback_address(client) {
        return true;
    }
    if !bind_host_is_wildcard(&state.host) {
        return false;
    }
    if !is_loopback_address(&facts.connection_ip) && carries_forwarding_headers(view.header_names())
    {
        return false;
    }
    is_network_card_address(client, state.cards.as_ref())
}

/// `_configured_api_token`: `network_security.api_token`, or `""` when it is not set.
pub fn configured_api_token(state: &AppState) -> String {
    state.config.snapshot().network_security.api_token.clone()
}

/// `_wait_for`: whole seconds that `client` must wait after too many wrong tokens.
pub fn wait_for(state: &AppState, client: &str) -> u64 {
    state.sign_in_failures.wait_seconds(client).ceil() as u64
}

/// The token and the session cookie that a request shows.
fn presented(view: &RequestView, port: u16) -> (String, String) {
    let token = extract_presented_token(view.header("authorization"), view.header("x-api-token"));
    (token, view.cookie(&session_cookie_name(port)))
}

/// `_check_remote_client`: `None` lets the request through.
pub fn check_remote_client(
    state: &AppState,
    view: &RequestView,
    facts: &RequestFacts,
    client: &str,
) -> Option<Response> {
    static NO_TOKEN_LOGGED: AtomicBool = AtomicBool::new(false);
    let refusal = |kind, wait| Some(refuse(state, view, &facts.csp_nonce, kind, wait));
    let configured = configured_api_token(state);
    if configured.is_empty() {
        if first_time(&NO_TOKEN_LOGGED) {
            tracing::warn!(
                "refused {client}: the Web UI listens beyond this computer, but \
                 network_security.api_token is not set"
            );
        }
        return refusal(Refusal::TokenNotConfigured, 0);
    }
    let wait = wait_for(state, client);
    if wait > 0 {
        return refusal(Refusal::TooManyAttempts, wait);
    }
    let (token, cookie) = presented(view, state.port);
    if !token.is_empty() && token_matches(&configured, &token) {
        state.sign_in_failures.clear(client);
        return None;
    }
    if session_cookie_matches(&configured, &cookie) {
        return None;
    }
    if token.is_empty() {
        tracing::debug!("refused {client}: no token ({} {})", view.method, view.path);
        return refusal(Refusal::TokenRequired, 0);
    }
    state.sign_in_failures.record_failure(client);
    tracing::warn!(
        "refused {client}: the API token is not right ({} {})",
        view.method,
        view.path
    );
    refusal(Refusal::InvalidToken, 0)
}

/// `require_token_from_remote_clients`, the hook of the wall. Public paths and `OPTIONS` pass.
pub fn token_wall(state: &AppState, view: &RequestView, facts: &RequestFacts) -> Option<Response> {
    if view.method == "OPTIONS" || !remote_clients_need_token(state) {
        return None;
    }
    let client = facts.client_ip.as_str();
    if is_public_path(&view.path) || client_is_on_this_computer(state, view, facts, client) {
        return None;
    }
    check_remote_client(state, view, facts, client)
}

/// What a stream that stays open needs to ask the wall again before each send.
pub struct StreamGuard {
    state: AppState,
    header_token: String,
    cookie: String,
}

impl StreamGuard {
    /// Does what the client showed when the stream started match the token that is configured
    /// now? A rotated token ends the stream.
    pub fn may_continue(&self) -> bool {
        let configured = configured_api_token(&self.state);
        !configured.is_empty() && credentials_match(&configured, &self.header_token, &self.cookie)
    }
}

/// `_open_stream_guard`: for a stream that stays open. `None` when the wall does not apply to this
/// client. The hook checks the token once when a request starts, and a stream lasts for hours.
pub fn open_stream_guard(
    state: &AppState,
    view: &RequestView,
    facts: &RequestFacts,
) -> Option<StreamGuard> {
    if !remote_clients_need_token(state)
        || client_is_on_this_computer(state, view, facts, &facts.client_ip)
    {
        return None;
    }
    let (header_token, cookie) = presented(view, state.port);
    Some(StreamGuard {
        state: state.clone(),
        header_token,
        cookie,
    })
}

#[cfg(test)]
mod tests {
    use std::net::SocketAddr;
    use std::sync::Arc;

    use axum::http::{HeaderMap, Method, Uri};

    use crate::clock::ManualClock;
    use crate::config::{Config, ConfigHandle};
    use crate::notify::manager::NotificationManager;
    use crate::notify::settings::SettingsHandle;
    use crate::tasks::{DEFAULT_MAX_TASKS, TaskQueue};
    use crate::web::hosts::FixedCards;
    use crate::web::state::WebSettings;

    use super::*;

    const TOKEN: &str = "0123456789abcdef-token";

    fn state(host: &str, token: &str, cards: &[&str]) -> AppState {
        let mut config = Config::default();
        config.network_security.api_token = token.to_owned();
        let clock = Arc::new(ManualClock::new(1_000.0));
        AppState::with_parts(
            host.to_owned(),
            8081,
            Arc::new(ConfigHandle::new(config)),
            WebSettings::default(),
            clock.clone(),
            Arc::new(FixedCards(cards.iter().map(|c| (*c).to_owned()).collect())),
            Arc::new(TaskQueue::new(DEFAULT_MAX_TASKS, None, clock.clone())),
            Arc::new(NotificationManager::new(
                SettingsHandle::default(),
                clock,
                None,
            )),
        )
    }

    fn request(
        method: &str,
        target: &str,
        headers: &[(&str, &str)],
        client: &str,
    ) -> (RequestView, RequestFacts) {
        let mut map = HeaderMap::new();
        for (name, value) in headers {
            map.append(
                axum::http::HeaderName::from_bytes(name.as_bytes()).expect("name"),
                HeaderValue::from_str(value).expect("value"),
            );
        }
        let view = RequestView::new(
            &Method::from_bytes(method.as_bytes()).expect("method"),
            &target.parse::<Uri>().expect("uri"),
            &map,
            SocketAddr::new(client.parse().expect("ip"), 5000),
        )
        .expect("view");
        let facts = RequestFacts {
            view: Arc::new(view.clone()),
            client_ip: client.to_owned(),
            connection_ip: client.to_owned(),
            visitor_is_hidden: false,
            csp_nonce: "N".to_owned(),
            limiter_key: client.to_owned(),
        };
        (view, facts)
    }

    fn answer(
        state: &AppState,
        method: &str,
        target: &str,
        headers: &[(&str, &str)],
    ) -> Option<u16> {
        let (view, facts) = request(method, target, headers, "10.0.0.9");
        token_wall(state, &view, &facts).map(|response| response.status().as_u16())
    }

    #[test]
    fn the_start_up_notice_depends_on_the_bind_address_and_the_token() {
        let notice = |host, token_is_set| token_wall_notice(host, 8081, token_is_set);
        assert_eq!(notice("127.0.0.1", true), None);
        assert_eq!(notice("localhost", false), None);
        assert_eq!(notice("::1", false), None);

        let (level, text) = notice("0.0.0.0", true).expect("a notice");
        assert_eq!(level, NoticeLevel::Info);
        assert!(
            text.contains("0.0.0.0") && text.contains("ai.local"),
            "{text}"
        );

        let (level, text) = notice("192.168.1.5", true).expect("a notice");
        assert_eq!(level, NoticeLevel::Info);
        assert!(!text.contains("ai.local"), "{text}");

        let (level, text) = notice("0.0.0.0", false).expect("a notice");
        assert_eq!(level, NoticeLevel::Warning);
        assert!(
            text.contains("curl -X POST http://127.0.0.1:8081/api/system/rotate-api-token"),
            "{text}"
        );

        let (level, text) = notice("192.168.1.5", false).expect("a notice");
        assert_eq!(level, NoticeLevel::Warning);
        assert!(
            text.contains("config.toml") && text.contains("192.168.1.5"),
            "{text}"
        );
        assert!(!text.contains("curl"), "{text}");
    }

    #[test]
    fn a_loopback_bind_needs_no_token() {
        let local = state("127.0.0.1", TOKEN, &[]);
        assert_eq!(answer(&local, "GET", "/api/tasks", &[]), None);
    }

    #[test]
    fn a_wide_bind_asks_a_client_from_outside_for_the_token() {
        let wide = state("0.0.0.0", TOKEN, &[]);
        assert_eq!(answer(&wide, "GET", "/api/tasks", &[]), Some(401));
        assert_eq!(
            answer(&wide, "GET", "/api/tasks", &[("x-api-token", TOKEN)]),
            None
        );
        let bearer = format!("Bearer {TOKEN}");
        assert_eq!(
            answer(&wide, "GET", "/api/tasks", &[("authorization", &bearer)]),
            None
        );
        assert_eq!(
            answer(&wide, "GET", "/api/tasks", &[("x-api-token", "wrong")]),
            Some(401)
        );
        assert_eq!(answer(&wide, "OPTIONS", "/api/tasks", &[]), None);
        assert_eq!(answer(&wide, "GET", "/api/health", &[]), None);
        assert_eq!(
            answer(&wide, "GET", "/static/js/code-highlight.js", &[]),
            None
        );
    }

    #[test]
    fn the_session_cookie_passes_the_wall() {
        let wide = state("0.0.0.0", TOKEN, &[]);
        let cookie = format!(
            "{}={}",
            session_cookie_name(8081),
            super::super::auth::session_cookie_value(TOKEN)
        );
        assert_eq!(
            answer(&wide, "GET", "/api/tasks", &[("cookie", &cookie)]),
            None
        );
        assert_eq!(
            answer(
                &wide,
                "GET",
                "/api/tasks",
                &[("cookie", "aiia_session_8081=nope")]
            ),
            Some(401)
        );
    }

    #[test]
    fn ten_wrong_tokens_lock_a_client_out() {
        let wide = state("0.0.0.0", TOKEN, &[]);
        for _ in 0..10 {
            assert_eq!(
                answer(&wide, "GET", "/api/tasks", &[("x-api-token", "wrong")]),
                Some(401)
            );
        }
        assert_eq!(
            answer(&wide, "GET", "/api/tasks", &[("x-api-token", TOKEN)]),
            Some(429)
        );
    }

    #[test]
    fn no_token_set_refuses_every_client_from_outside() {
        let wide = state("0.0.0.0", "", &[]);
        assert_eq!(answer(&wide, "GET", "/api/tasks", &[]), Some(401));
    }

    #[test]
    fn a_card_address_counts_as_this_computer_on_a_wide_bind_only() {
        let wide = state("0.0.0.0", TOKEN, &["10.0.0.9"]);
        assert_eq!(answer(&wide, "GET", "/api/tasks", &[]), None);
        // A proxy header means that the address belongs to a visitor of a proxy.
        assert_eq!(
            answer(
                &wide,
                "GET",
                "/api/tasks",
                &[("x-forwarded-for", "1.2.3.4")]
            ),
            Some(401)
        );
        let one = state("10.0.0.9", TOKEN, &["10.0.0.9"]);
        assert_eq!(answer(&one, "GET", "/api/tasks", &[]), Some(401));
    }

    #[test]
    fn a_hidden_visitor_is_never_this_computer() {
        let wide = state("0.0.0.0", TOKEN, &[]);
        let (view, mut facts) = request("GET", "/api/tasks", &[], "127.0.0.1");
        assert!(client_is_on_this_computer(
            &wide,
            &view,
            &facts,
            "127.0.0.1"
        ));
        facts.visitor_is_hidden = true;
        assert!(!client_is_on_this_computer(
            &wide,
            &view,
            &facts,
            "127.0.0.1"
        ));
    }

    #[test]
    fn a_browser_gets_the_page_and_a_script_gets_json() {
        let wide = state("0.0.0.0", TOKEN, &[]);
        let (page_view, facts) = request("GET", "/", &[], "10.0.0.9");
        let page = refuse(
            &wide,
            &page_view,
            &facts.csp_nonce,
            Refusal::TokenRequired,
            0,
        );
        assert_eq!(page.status(), StatusCode::UNAUTHORIZED);
        assert_eq!(
            page.headers()
                .get(header::CONTENT_TYPE)
                .and_then(|v| v.to_str().ok()),
            Some("text/html; charset=utf-8")
        );
        let (api_view, _) = request("GET", "/api/x", &[], "10.0.0.9");
        let api = refuse(&wide, &api_view, "N", Refusal::TooManyAttempts, 7);
        assert_eq!(api.status(), StatusCode::TOO_MANY_REQUESTS);
        assert_eq!(
            api.headers()
                .get(header::RETRY_AFTER)
                .map(HeaderValue::as_bytes),
            Some(&b"7"[..])
        );
        assert!(api.headers().get(header::WWW_AUTHENTICATE).is_none());
    }

    #[test]
    fn a_stream_guard_follows_the_token() {
        let wide = state("0.0.0.0", TOKEN, &[]);
        let (view, facts) = request("GET", "/api/events", &[("x-api-token", TOKEN)], "10.0.0.9");
        let guard = open_stream_guard(&wide, &view, &facts).expect("guarded");
        assert!(guard.may_continue());
        let mut config = Config::default();
        config.network_security.api_token = "a-different-token-0123".to_owned();
        wide.config.replace(config);
        assert!(!guard.may_continue());
        let (local_view, local_facts) = request("GET", "/api/events", &[], "127.0.0.1");
        assert!(open_stream_guard(&wide, &local_view, &local_facts).is_none());
    }

    #[test]
    fn a_cross_origin_write_is_refused_with_the_python_text() {
        let local = state("127.0.0.1", "", &[]);
        let host = Ok("127.0.0.1:8081".to_owned());
        let (view, _) = request(
            "POST",
            "/api/session",
            &[("origin", "http://evil.test")],
            "127.0.0.1",
        );
        let refused = reject_cross_origin_writes(&local, &view, &host).expect("refused");
        assert_eq!(refused.status(), StatusCode::FORBIDDEN);
        let (own, _) = request(
            "POST",
            "/api/session",
            &[("origin", "http://127.0.0.1:8081")],
            "127.0.0.1",
        );
        assert!(reject_cross_origin_writes(&local, &own, &host).is_none());
        let (read, _) = request(
            "GET",
            "/api/tasks",
            &[("origin", "http://evil.test")],
            "127.0.0.1",
        );
        assert!(reject_cross_origin_writes(&local, &read, &host).is_none());
        let untrusted = Err(UntrustedHost("evil.test".to_owned()));
        let bad = reject_cross_origin_writes(&local, &view, &untrusted).expect("400");
        assert_eq!(bad.status(), StatusCode::BAD_REQUEST);
    }
}

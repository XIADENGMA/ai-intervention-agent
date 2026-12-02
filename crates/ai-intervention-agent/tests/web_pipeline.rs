//! The request pipeline end to end, in process: the hooks before a route, the routing errors and
//! the hooks after it. The goldens compare the same behavior with Python. These tests run fast and
//! say which hook broke.

use std::net::SocketAddr;
use std::sync::Arc;

use ai_intervention_agent::clock::ManualClock;
use ai_intervention_agent::config::{Config, ConfigHandle};
use ai_intervention_agent::notify::manager::NotificationManager;
use ai_intervention_agent::notify::settings::SettingsHandle;
use ai_intervention_agent::tasks::{DEFAULT_MAX_TASKS, TaskQueue};
use ai_intervention_agent::web::hosts::FixedCards;
use ai_intervention_agent::web::state::WebSettings;
use ai_intervention_agent::web::{self, AppState};
use axum::Router;
use axum::body::{Body, to_bytes};
use axum::extract::ConnectInfo;
use axum::http::{HeaderMap, Request};
use serde_json::Value;
use tower::ServiceExt;

const TOKEN: &str = "0123456789abcdef-token";
const PORT: u16 = 8081;

struct Rig {
    app: Router,
    config: Arc<ConfigHandle>,
}

struct Reply {
    status: u16,
    headers: HeaderMap,
    body: String,
}

impl Reply {
    fn header(&self, name: &str) -> &str {
        self.headers
            .get(name)
            .and_then(|value| value.to_str().ok())
            .unwrap_or("")
    }

    fn json(&self) -> Value {
        serde_json::from_str(&self.body).expect("a JSON body")
    }
}

impl Rig {
    fn new(host: &str, tweak: impl FnOnce(&mut Config)) -> Self {
        let mut config = Config::default();
        tweak(&mut config);
        let config = Arc::new(ConfigHandle::new(config));
        let clock = Arc::new(ManualClock::new(1_700_000_000.5));
        let state = AppState::with_parts(
            host.to_owned(),
            PORT,
            Arc::clone(&config),
            WebSettings::default(),
            clock.clone(),
            Arc::new(FixedCards::default()),
            Arc::new(TaskQueue::new(DEFAULT_MAX_TASKS, None, clock.clone())),
            Arc::new(NotificationManager::new(
                SettingsHandle::default(),
                clock,
                None,
            )),
        );
        Self {
            app: web::app(state),
            config,
        }
    }

    /// Publish a changed configuration, as the config layer does when the file changes.
    fn change_config(&self, tweak: impl FnOnce(&mut Config)) {
        let mut config = Config::clone(&self.config.snapshot());
        tweak(&mut config);
        self.config.replace(config);
    }

    async fn send(
        &self,
        method: &str,
        target: &str,
        peer: &str,
        headers: &[(&str, &str)],
        body: &str,
    ) -> Reply {
        let mut builder = Request::builder().method(method).uri(target);
        if !headers.iter().any(|(name, _)| *name == "host") {
            builder = builder.header("host", format!("127.0.0.1:{PORT}"));
        }
        for (name, value) in headers {
            builder = builder.header(*name, *value);
        }
        let mut request = builder.body(Body::from(body.to_owned())).expect("request");
        request.extensions_mut().insert(ConnectInfo(SocketAddr::new(
            peer.parse().expect("peer address"),
            50_000,
        )));
        let response = self.app.clone().oneshot(request).await.expect("served");
        let (parts, body) = response.into_parts();
        let bytes = to_bytes(body, 1 << 22).await.expect("body");
        Reply {
            status: parts.status.as_u16(),
            headers: parts.headers,
            body: String::from_utf8_lossy(&bytes).into_owned(),
        }
    }

    async fn get(&self, target: &str) -> Reply {
        self.send("GET", target, "127.0.0.1", &[], "").await
    }
}

fn wide(config: &mut Config) {
    config.network_security.api_token = TOKEN.to_owned();
}

#[tokio::test]
async fn a_plain_get_gets_every_header_of_the_hooks() {
    let rig = Rig::new("127.0.0.1", |_| {});
    let reply = rig.get("/api/health").await;
    assert_eq!(reply.status, 200);
    let csp = reply.header("content-security-policy");
    assert!(csp.contains("'nonce-"), "{csp}");
    assert!(!csp.contains("'nonce-'"), "a served request has a nonce");
    assert_eq!(reply.header("x-frame-options"), "DENY");
    assert_eq!(reply.header("x-ratelimit-limit"), "10");
    assert_eq!(reply.header("x-ratelimit-remaining"), "9");
    assert_eq!(
        reply.header("access-control-allow-origin"),
        "http://127.0.0.1:8081"
    );
    let varies: Vec<&str> = reply
        .headers
        .get_all("vary")
        .iter()
        .filter_map(|v| v.to_str().ok())
        .collect();
    assert_eq!(varies, ["Accept-Encoding", "Origin"]);
}

#[tokio::test]
async fn a_change_of_the_configuration_reaches_the_next_request() {
    let rig = Rig::new("0.0.0.0", wide);
    let from = |headers: Vec<(&'static str, &'static str)>| {
        let rig = &rig;
        async move {
            rig.send("GET", "/api/capabilities", "192.168.1.20", &headers, "")
                .await
        }
    };
    let host = ("host", "127.0.0.1:8081");
    assert_eq!(from(vec![host, ("x-api-token", TOKEN)]).await.status, 200);

    // The token is read for each request, so the old one stops at once.
    rig.change_config(|config| {
        config.network_security.api_token = "another-token-0123456789".to_owned();
    });
    let refused = from(vec![host, ("x-api-token", TOKEN)]).await;
    assert_eq!(refused.status, 401);
    assert_eq!(refused.json()["error"], "invalid_token");

    // The access list is read again after a change, as the config callback of Python does.
    rig.change_config(|config| {
        config.network_security.api_token = TOKEN.to_owned();
        config.network_security.blocked_ips = vec!["192.168.1.20".to_owned()];
    });
    let blocked = from(vec![host, ("x-api-token", TOKEN)]).await;
    assert_eq!(blocked.status, 403);
    rig.change_config(|config| config.network_security.blocked_ips.clear());
    assert_eq!(from(vec![host, ("x-api-token", TOKEN)]).await.status, 200);
}

#[tokio::test]
async fn a_missing_path_is_a_page_or_json() {
    let rig = Rig::new("127.0.0.1", |_| {});
    let page = rig
        .send("GET", "/nope", "127.0.0.1", &[("accept", "text/html")], "")
        .await;
    assert_eq!(page.status, 404);
    assert!(page.header("content-type").starts_with("text/html"));
    assert!(page.body.contains("/nope"));
    let api = rig.get("/api/nope").await;
    assert_eq!(api.status, 404);
    assert_eq!(
        api.json(),
        serde_json::json!({"success": false, "error": "not_found"})
    );
    // No endpoint matched, so the default limit does not count the request.
    assert_eq!(api.header("x-ratelimit-limit"), "");
}

#[tokio::test]
async fn a_wrong_method_lists_what_the_route_takes() {
    let rig = Rig::new("127.0.0.1", |_| {});
    let reply = rig
        .send("DELETE", "/api/health", "127.0.0.1", &[], "")
        .await;
    assert_eq!(reply.status, 405);
    assert_eq!(reply.header("allow"), "GET, HEAD, OPTIONS");
    assert_eq!(
        reply.json(),
        serde_json::json!({"success": false, "error": "method_not_allowed"})
    );
    let trace = rig.send("TRACE", "/api/health", "127.0.0.1", &[], "").await;
    assert_eq!(trace.status, 405);
}

#[tokio::test]
async fn options_is_answered_by_the_pipeline_and_head_by_the_get_route() {
    let rig = Rig::new("127.0.0.1", |_| {});
    let options = rig
        .send("OPTIONS", "/api/health", "127.0.0.1", &[], "")
        .await;
    assert_eq!(options.status, 200);
    assert_eq!(options.body, "");
    assert_eq!(options.header("allow"), "GET, HEAD, OPTIONS");
    // An answer to `OPTIONS` counts against the limit too.
    assert_eq!(options.header("x-ratelimit-limit"), "10");
    let head = rig.send("HEAD", "/api/health", "127.0.0.1", &[], "").await;
    assert_eq!(head.status, 200);
    assert_eq!(head.body, "");
}

#[tokio::test]
async fn a_preflight_gets_the_cors_headers() {
    let rig = Rig::new("127.0.0.1", |_| {});
    let reply = rig
        .send(
            "OPTIONS",
            "/api/health",
            "127.0.0.1",
            &[
                ("origin", "http://localhost:8081"),
                ("access-control-request-method", "POST"),
                (
                    "access-control-request-headers",
                    "content-type, x-api-token",
                ),
            ],
            "",
        )
        .await;
    assert_eq!(
        reply.header("access-control-allow-origin"),
        "http://localhost:8081"
    );
    assert_eq!(
        reply.header("access-control-allow-headers"),
        "content-type, x-api-token"
    );
    assert!(
        reply
            .header("access-control-allow-methods")
            .contains("POST")
    );
}

#[tokio::test]
async fn a_blocked_client_gets_the_403_page_without_a_nonce() {
    let rig = Rig::new("127.0.0.1", |config| {
        config.network_security.blocked_ips = vec!["10.0.0.5".to_owned()];
    });
    let reply = rig
        .send(
            "GET",
            "/api/health",
            "127.0.0.1",
            &[("x-forwarded-for", "10.0.0.5")],
            "",
        )
        .await;
    assert_eq!(reply.status, 403);
    assert!(reply.body.contains("<title>403 Forbidden</title>"));
    assert!(reply.header("content-security-policy").contains("'nonce-'"));
    // The default limiter runs first, so it counted the refused request.
    assert_eq!(reply.header("x-ratelimit-limit"), "10");
}

#[tokio::test]
async fn a_host_that_is_not_trusted_is_a_400() {
    let rig = Rig::new("127.0.0.1", |_| {});
    let reply = rig
        .send(
            "GET",
            "/api/health",
            "127.0.0.1",
            &[("host", "evil.test")],
            "",
        )
        .await;
    assert_eq!(reply.status, 400);
    assert!(
        reply
            .body
            .contains("Host &#39;evil.test&#39; is not trusted.")
    );
    // The write check asks for the host before anything else, so it also gives a 400.
    let write = rig
        .send(
            "POST",
            "/api/session",
            "127.0.0.1",
            &[("host", "evil.test")],
            "{}",
        )
        .await;
    assert_eq!(write.status, 400);
}

#[tokio::test]
async fn slashes_in_a_row_are_merged_with_a_redirect_when_the_merged_path_has_a_route() {
    let rig = Rig::new("127.0.0.1", |_| {});
    let redirected = rig.get("/api//health?x=1").await;
    assert_eq!(redirected.status, 308);
    assert_eq!(
        redirected.header("location"),
        "http://127.0.0.1:8081/api/health?x=1"
    );
    assert!(redirected.body.contains("<title>Redirecting...</title>"));
    assert_eq!(
        redirected.header("x-ratelimit-limit"),
        "",
        "a redirect has no endpoint, so the default limit does not count it"
    );
    let wrong_method = rig
        .send("POST", "/api//health", "127.0.0.1", &[], "{}")
        .await;
    assert_eq!(wrong_method.status, 405);
    assert_eq!(wrong_method.header("allow"), "GET, HEAD, OPTIONS");
    assert_eq!(rig.get("/api//nope").await.status, 404);
}

#[tokio::test]
async fn the_eleventh_request_in_a_second_is_a_429() {
    let rig = Rig::new("127.0.0.1", |_| {});
    for _ in 0..10 {
        assert_eq!(rig.get("/api/health").await.status, 200);
    }
    let refused = rig.get("/api/health").await;
    assert_eq!(refused.status, 429);
    assert_eq!(
        refused.json(),
        serde_json::json!({"error": "rate_limit_exceeded"})
    );
    assert_eq!(refused.header("retry-after"), "1");
    assert_eq!(refused.header("x-ratelimit-remaining"), "0");
    // Another route has counters of its own.
    assert_eq!(rig.get("/api/time").await.status, 200);
}

#[tokio::test]
async fn the_wall_asks_a_client_from_outside_for_the_token() {
    let rig = Rig::new("0.0.0.0", wide);
    let capabilities = |headers: Vec<(&'static str, &'static str)>| {
        let rig = &rig;
        async move {
            rig.send("GET", "/api/capabilities", "10.0.0.9", &headers, "")
                .await
        }
    };
    let host = ("host", "127.0.0.1:8081");
    let refused = capabilities(vec![host]).await;
    assert_eq!(refused.status, 401);
    assert_eq!(refused.json()["error"], "token_required");
    assert_eq!(
        refused.header("www-authenticate"),
        "Bearer realm=\"ai-intervention-agent\""
    );
    assert_eq!(refused.header("cache-control"), "no-store");
    let wrong = capabilities(vec![host, ("x-api-token", "wrong")]).await;
    assert_eq!(wrong.json()["error"], "invalid_token");
    let right = capabilities(vec![host, ("x-api-token", TOKEN)]).await;
    assert_eq!(right.status, 200);
    let health = rig.send("GET", "/api/health", "10.0.0.9", &[], "").await;
    assert_eq!(health.status, 200, "the health route is public");
    let page = rig
        .send(
            "GET",
            "/missing",
            "10.0.0.9",
            &[("accept", "text/html")],
            "",
        )
        .await;
    assert_eq!(page.status, 401, "the wall comes before the 404");
    assert!(page.body.contains("<html"));
}

#[tokio::test]
async fn a_right_token_on_the_sign_in_route_gives_a_cookie_that_passes_the_wall() {
    let rig = Rig::new("0.0.0.0", wide);
    let body = format!("{{\"token\": \"{TOKEN}\"}}");
    let signed = rig
        .send(
            "POST",
            "/api/session",
            "10.0.0.9",
            &[("content-type", "application/json")],
            &body,
        )
        .await;
    assert_eq!(signed.status, 200);
    assert_eq!(signed.body, "{\"status\":\"success\"}\n");
    let cookie = signed.header("set-cookie");
    assert!(cookie.starts_with("aiia_session_8081="), "{cookie}");
    assert!(cookie.contains("HttpOnly"));
    assert!(cookie.contains("SameSite=Lax"));
    assert!(!cookie.contains("Secure"));
    let pair = cookie.split(';').next().expect("name=value").to_owned();
    let through = rig
        .send(
            "GET",
            "/api/capabilities",
            "10.0.0.9",
            &[("cookie", &pair)],
            "",
        )
        .await;
    assert_eq!(through.status, 200);
}

#[tokio::test]
async fn the_session_cookie_is_secure_when_the_proxy_speaks_https() {
    let rig = Rig::new("0.0.0.0", wide);
    let body = format!("{{\"token\": \"{TOKEN}\"}}");
    let sign_in = |proto: &'static str| {
        let rig = &rig;
        let body = body.clone();
        async move {
            rig.send(
                "POST",
                "/api/session",
                "127.0.0.1",
                &[
                    ("content-type", "application/json"),
                    ("x-forwarded-for", "10.0.0.9"),
                    ("x-forwarded-proto", proto),
                ],
                &body,
            )
            .await
        }
    };
    let behind_https = sign_in("https").await;
    let cookie = behind_https.header("set-cookie");
    assert!(cookie.contains("; Secure"), "{cookie}");
    assert!(cookie.contains("Max-Age=2592000"), "{cookie}");
    assert!(cookie.contains("Path=/"), "{cookie}");
    assert_eq!(behind_https.header("cache-control"), "no-store");
    let behind_http = sign_in("http").await;
    assert!(!behind_http.header("set-cookie").contains("Secure"));
}

#[tokio::test]
async fn a_wrong_token_on_the_sign_in_route_is_counted_and_a_flood_must_wait() {
    let rig = Rig::new("0.0.0.0", wide);
    let json = [("content-type", "application/json")];
    for _ in 0..10 {
        let wrong = rig
            .send(
                "POST",
                "/api/session",
                "10.0.0.9",
                &json,
                "{\"token\": \"nope\"}",
            )
            .await;
        assert_eq!(wrong.status, 401);
        assert_eq!(wrong.json()["error"], "invalid_token");
    }
    let waiting = rig
        .send(
            "POST",
            "/api/session",
            "10.0.0.9",
            &json,
            "{\"token\": \"nope\"}",
        )
        .await;
    assert_eq!(waiting.status, 429);
    assert_eq!(waiting.json()["error"], "too_many_attempts");
    assert_eq!(waiting.header("retry-after"), "60");
}

#[tokio::test]
async fn the_sign_in_route_checks_its_body() {
    let rig = Rig::new("0.0.0.0", wide);
    let json = [("content-type", "application/json")];
    let not_json = rig
        .send("POST", "/api/session", "10.0.0.9", &[], "{\"token\": 1}")
        .await;
    assert_eq!(not_json.status, 400);
    assert_eq!(not_json.json()["error"], "invalid_json");
    let list = rig
        .send("POST", "/api/session", "10.0.0.9", &json, "[1]")
        .await;
    assert_eq!(list.status, 400);
    assert_eq!(list.json()["error"], "invalid_body");
    let deep = format!("{}1{}", "[".repeat(40), "]".repeat(40));
    let nested = rig
        .send("POST", "/api/session", "10.0.0.9", &json, &deep)
        .await;
    assert_eq!(nested.json()["error"], "invalid_json");
    let large = rig
        .send(
            "POST",
            "/api/session",
            "10.0.0.9",
            &[
                ("content-type", "application/json"),
                ("content-length", "200000000"),
            ],
            "",
        )
        .await;
    assert_eq!(large.status, 413);
    assert_eq!(large.json()["error"], "payload_too_large");
}

#[tokio::test]
async fn a_write_from_another_origin_is_refused_before_the_route() {
    let rig = Rig::new("127.0.0.1", |_| {});
    let refused = rig
        .send(
            "POST",
            "/api/session",
            "127.0.0.1",
            &[
                ("origin", "http://evil.test"),
                ("content-type", "application/json"),
            ],
            "{}",
        )
        .await;
    assert_eq!(refused.status, 403);
    assert_eq!(refused.json()["error"], "cross_origin_write_blocked");
    let own = rig
        .send(
            "POST",
            "/api/session",
            "127.0.0.1",
            &[
                ("origin", "http://127.0.0.1:8081"),
                ("content-type", "application/json"),
            ],
            "{}",
        )
        .await;
    assert_eq!(own.status, 401, "the route runs and finds no token set");
}

#[tokio::test]
async fn a_proxy_header_sets_the_client_when_the_proxy_is_on_this_computer() {
    let rig = Rig::new("127.0.0.1", |config| {
        config.network_security.allowed_networks = vec!["127.0.0.0/8".to_owned()];
    });
    let outside = rig
        .send(
            "GET",
            "/api/health",
            "127.0.0.1",
            &[("x-forwarded-for", "8.8.8.8")],
            "",
        )
        .await;
    assert_eq!(
        outside.status, 403,
        "the visitor is not in the allowed networks"
    );
    let inside = rig
        .send(
            "GET",
            "/api/health",
            "127.0.0.1",
            &[("x-forwarded-for", "127.0.0.2")],
            "",
        )
        .await;
    assert_eq!(inside.status, 200);
    let spoof = rig
        .send(
            "GET",
            "/api/health",
            "10.0.0.9",
            &[("x-forwarded-for", "127.0.0.1")],
            "",
        )
        .await;
    assert_eq!(
        spoof.status, 403,
        "a client that is not a local proxy cannot name the visitor"
    );
}

/// Decision D1. Python accepts `NaN`, `Infinity` and integers of any size in a JSON body.
/// `serde_json` cannot hold them, so the Rust server answers `invalid_json`. No scenario can
/// show this, because a golden file records what Python did.
#[tokio::test]
async fn json_that_serde_cannot_hold_is_invalid_json() {
    let rig = Rig::new("127.0.0.1", wide);
    for body in [
        r#"{"a": NaN}"#,
        r#"{"a": Infinity}"#,
        r#"{"a": -Infinity}"#,
        r#"{"a": 1e999}"#,
        r#"{"a": 123456789012345678901234567890}"#,
    ] {
        let reply = rig
            .send(
                "POST",
                "/api/session",
                "127.0.0.1",
                &[("content-type", "application/json")],
                body,
            )
            .await;
        assert_eq!(reply.status, 400, "{body}");
        assert_eq!(reply.json()["error"], "invalid_json", "{body}");
    }
    let reply = rig
        .send(
            "POST",
            "/api/session",
            "127.0.0.1",
            &[("content-type", "application/json")],
            r#"{"a": 18446744073709551615, "token": "x"}"#,
        )
        .await;
    assert_eq!(reply.status, 401, "an integer of 64 bits is still fine");
}

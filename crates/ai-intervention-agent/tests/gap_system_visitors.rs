//! Who may call the routes that only this computer, or a holder of the API token, may call:
//! the tests r850, r189 and r788 at the level of the crate.
//!
//! The Python tests patch `_get_client_ip`, `get_config` and `update_network_security_config`
//! and call a Flask test client. Here the whole app answers on a real config file, and a visitor
//! is a peer address with the headers that a proxy adds. The fixed values of the Python tests are
//! in `contract/vectors/gap_system_token.json`, which a recorder made with the real Python
//! helpers and routes. Their helper-level replay is in `vectors_gap_system_token.rs`. Each test
//! below names the Python tests that it locks.
//!
//! Locks, by the name of the Python test:
//!
//! - r850: `test_only_a_visitor_that_is_this_machine_gets_in`,
//!   `test_a_remote_visitor_is_told_nothing_and_nothing_is_rotated`,
//!   `test_a_token_is_still_a_way_in_for_the_routes_that_take_one`,
//!   `test_a_refused_visitor_is_known_to_whoever_logs_it`,
//!   `test_the_deployment_guides_name_the_routes_and_what_to_do`
//! - r189: `test_config_manager_get_all_filters_network_security`,
//!   `test_token_substring_in_sensitive_key_list`,
//!   `test_post_log_level_non_loopback_with_valid_token_returns_200`,
//!   `test_post_log_level_non_loopback_without_token_returns_403`,
//!   `test_post_log_level_non_loopback_with_wrong_token_returns_403`
//! - r788: `test_a_peer_with_a_non_ascii_token_header_gets_403_not_500`
//!
//! A client that sends a header value as bytes is what r788 is about, and `Rig::send` takes text.
//! The test below sends the bytes through the app itself.

#![cfg(unix)]

mod gap_system_support;
#[path = "system_host_support/rig.rs"]
mod rig;
mod system_host_support;

use std::collections::BTreeMap;
use std::net::SocketAddr;
use std::path::Path;
use std::sync::{Arc, Mutex};

use ai_intervention_agent::config::redact::SENSITIVE_KEY_SUBSTRINGS;
use aiia_contract::vectors::{self, Replay};
use axum::body::{Body, to_bytes};
use axum::extract::ConnectInfo;
use axum::http::{HeaderValue, Request};
use gap_system_support::turn;
use rig::{Rig, Setup};
use serde_json::{Map, Value, json};
use tower::ServiceExt;
use tracing::field::{Field, Visit};
use tracing::{Event, Level, Subscriber};
use tracing_subscriber::Layer;
use tracing_subscriber::layer::{Context, SubscriberExt};

const LOG_LEVEL: &str = "/api/system/log-level";

fn vector() -> Value {
    vectors::load("gap_system_token").expect("load vectors")
}

fn cases<'a>(data: &'a Value, name: &str) -> &'a [Value] {
    data[name]
        .as_array()
        .unwrap_or_else(|| panic!("vector set {name} is missing"))
}

fn text(value: &Value) -> &str {
    value.as_str().expect("a text")
}

/// The `[network_security]` section of a config file: the token, the networks that may connect
/// and, when a case sets it, how many proxy hops the visitor address is read through.
fn network_text(token: &str, allowed: &[&str], hops: Option<i64>) -> String {
    let list: Vec<String> = allowed.iter().map(|net| format!("\"{net}\"")).collect();
    let mut config = format!(
        "[network_security]\napi_token = \"{token}\"\nallowed_networks = [{}]\n",
        list.join(", ")
    );
    if let Some(hops) = hops {
        config.push_str(&format!("trusted_proxy_hops = {hops}\n"));
    }
    config
}

fn allowed_networks(data: &Value) -> Vec<&str> {
    data["allowed"]
        .as_array()
        .expect("the allowed networks")
        .iter()
        .map(text)
        .collect()
}

/// An app whose config file is the one of r850: the token of that test, the three networks and
/// the proxy hops of the case.
fn rig_850(data: &Value, hops: Option<i64>) -> Rig {
    Setup {
        config_text: network_text(text(&data["token_850"]), &allowed_networks(data), hops),
        ..Setup::default()
    }
    .build()
}

/// Make the token of the config the one that the test knows, so that a rotation of an earlier
/// case does not change what the next one is judged on.
fn reset_token(rig: &Rig, token: &str) {
    let mut change = Map::new();
    change.insert("api_token".to_owned(), json!(token));
    change.insert("api_token_rotated_at".to_owned(), json!(""));
    rig.state
        .config
        .update("network_security", &change)
        .expect("reset the token");
}

/// Send one gate row of the vector and return what the Python recorder keeps for it: the status,
/// how many times the token was rewritten, and the answer.
async fn visit(rig: &Rig, row: &Value, token: &str) -> (u16, i64, Value) {
    // The limits are per hour and per minute. A clock that moves on keeps every visit alone.
    rig.clock.advance(3601.0);
    reset_token(rig, token);
    let mut headers: Vec<(&str, String)> = Vec::new();
    if let Some(forwarded) = row["forwarded_for"].as_str() {
        headers.push(("x-forwarded-for", forwarded.to_owned()));
    }
    if row["token"].as_bool() == Some(true) {
        headers.push(("authorization", format!("Bearer {token}")));
    }
    let headers: Vec<(&str, &str)> = headers
        .iter()
        .map(|(name, value)| (*name, value.as_str()))
        .collect();
    let body = if row["body"].is_null() {
        String::new()
    } else {
        row["body"].to_string()
    };
    let reply = rig
        .send(
            text(&row["method"]),
            text(&row["path"]),
            text(&row["peer"]),
            &headers,
            &body,
        )
        .await;
    let rewrites = i64::from(rig.state.config.snapshot().network_security.api_token != token);
    let answer = serde_json::from_str(&reply.body).unwrap_or(Value::Null);
    (reply.status, rewrites, answer)
}

/// Run the rows that `wanted` picks on one app for each number of proxy hops and compare them with
/// Python.
async fn replay_gates(wanted: impl Fn(&Value) -> bool, name: &str) -> usize {
    let data = vector();
    let token = text(&data["token_850"]).to_owned();
    let mut rigs: BTreeMap<Option<i64>, Rig> = BTreeMap::new();
    let mut replay = Replay::new();
    let mut count = 0;
    for row in cases(&data, "gates").iter().filter(|row| wanted(row)) {
        count += 1;
        let hops = row["hops"].as_i64();
        let rig = rigs.entry(hops).or_insert_with(|| rig_850(&data, hops));
        let (status, rewrites, answer) = visit(rig, row, &token).await;
        replay.check("status", row, &json!(status), &row["status"]);
        replay.check("rewrites", row, &json!(rewrites), &row["rewrites"]);
        if let Some(wanted_answer) = row.get("answer") {
            replay.check("answer", row, &answer, wanted_answer);
        }
    }
    replay.finish(name);
    count
}

#[tokio::test]
async fn only_a_visitor_that_is_this_machine_gets_in() {
    // `test_only_a_visitor_that_is_this_machine_gets_in`: eleven visitors, five routes.
    let rows = replay_gates(
        |row| row["token"] == json!(false) && row.get("answer").is_none(),
        "gap_system_token gates",
    )
    .await;
    // The remote rotation is also a row without the token. It is the next test.
    assert_eq!(rows, 55, "eleven visitors for five routes");
}

#[tokio::test]
async fn a_remote_visitor_is_told_nothing_and_nothing_is_rotated() {
    // `test_a_remote_visitor_is_told_nothing_and_nothing_is_rotated`
    let rows = replay_gates(
        |row| row.get("answer").is_some(),
        "gap_system_token remote rotation",
    )
    .await;
    assert_eq!(rows, 1);

    let data = vector();
    let row = cases(&data, "gates")
        .iter()
        .find(|row| row.get("answer").is_some())
        .expect("the remote rotation");
    let rig = rig_850(&data, None);
    let (status, rewrites, answer) = visit(&rig, row, text(&data["token_850"])).await;
    assert_eq!(status, 403);
    assert_eq!(answer["success"], json!(false));
    for key in ["api_token", "token_length", "rotated_at"] {
        assert!(answer.get(key).is_none(), "{key} must not be in {answer}");
    }
    assert_eq!(rewrites, 0, "nothing is rotated");
}

#[tokio::test]
async fn a_token_is_still_a_way_in_for_the_routes_that_take_one() {
    // `test_a_token_is_still_a_way_in_for_the_routes_that_take_one`: the log-level and the
    // open-config routes take the token, the rotation and the token info do not.
    let rows = replay_gates(
        |row| row["token"] == json!(true),
        "gap_system_token token rows",
    )
    .await;
    assert_eq!(rows, 5, "one row for each route");
}

#[derive(Clone, Default)]
struct Lines(Arc<Mutex<Vec<(Level, String)>>>);

struct Capture(Lines);

struct Message(String);

impl Visit for Message {
    fn record_debug(&mut self, field: &Field, value: &dyn std::fmt::Debug) {
        if field.name() == "message" {
            self.0 = format!("{value:?}");
        }
    }
}

impl<S: Subscriber> Layer<S> for Capture {
    fn on_event(&self, event: &Event<'_>, _context: Context<'_, S>) {
        let mut message = Message(String::new());
        event.record(&mut message);
        self.0
            .0
            .lock()
            .expect("log lock")
            .push((*event.metadata().level(), message.0));
    }
}

#[tokio::test]
async fn a_refused_visitor_is_known_to_whoever_logs_it() {
    // `test_a_refused_visitor_is_known_to_whoever_logs_it`. The Python test reads the address
    // that the hook kept for a refused request. What a reader of the log gets is the line that
    // the refusal writes, so the line must hold the address of the visitor that was turned away.
    let data = vector();
    let refused = &data["visitors"]["refused"];
    let peer = text(&refused["peer"]);
    let rig = rig_850(&data, None);

    let lines = Lines::default();
    let subscriber = tracing_subscriber::registry().with(Capture(lines.clone()));
    let _default = tracing::subscriber::set_default(subscriber);
    let reply = rig.send("GET", "/api/health", peer, &[], "").await;

    assert_eq!(reply.status, 403);
    let seen = std::mem::take(&mut *lines.0.lock().expect("log lock"));
    assert!(
        seen.iter()
            .any(|(level, line)| *level == Level::WARN && line.contains(peer)),
        "a warning must name {peer}: {seen:?}"
    );
}

#[test]
fn the_deployment_guides_name_the_routes_and_what_to_do() {
    // `test_the_deployment_guides_name_the_routes_and_what_to_do`
    let docs = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../docs");
    for name in ["deployment.md", "deployment.zh-CN.md"] {
        let guide = std::fs::read_to_string(docs.join(name)).expect("a deployment guide");
        for route in [
            "/api/system/rotate-api-token",
            "/api/system/api-token-info",
            "/api/system/log-level",
            "/api/system/open-config-file",
        ] {
            assert!(guide.contains(route), "{name} must name {route}");
        }
        assert!(
            guide.contains("curl http://127.0.0.1:8080/api/system/"),
            "{name} must show the curl call"
        );
    }
}

#[tokio::test]
async fn config_get_all_does_not_list_network_security() {
    // `test_config_manager_get_all_filters_network_security`. The sections are the ones that
    // Python lists while a token is set.
    let data = vector();
    let rig = Setup {
        config_text: Setup::with_token(rig::TOKEN),
        ..Setup::default()
    }
    .build();
    let manager = rig.state.config.manager().expect("a config manager");
    let everything = manager.get_all();
    assert!(
        !everything.contains_key("network_security"),
        "get_all must not list network_security, which holds the token"
    );
    let mut sections: Vec<&str> = everything.keys().map(String::as_str).collect();
    sections.sort_unstable();
    let wanted: Vec<&str> = data["redaction"]["sections"]
        .as_array()
        .expect("the sections")
        .iter()
        .map(text)
        .collect();
    assert_eq!(sections, wanted);
    assert!(
        !serde_json::to_string(&everything)
            .expect("json")
            .contains(rig::TOKEN),
        "the token must not be in what get_all returns"
    );
}

#[test]
fn the_sensitive_key_list_holds_token() {
    // `test_token_substring_in_sensitive_key_list`. The list is the one of Python, in its order.
    let data = vector();
    let wanted: Vec<&str> = data["redaction"]["sensitive_key_parts"]
        .as_array()
        .expect("the key parts")
        .iter()
        .map(text)
        .collect();
    assert_eq!(SENSITIVE_KEY_SUBSTRINGS.to_vec(), wanted);
    assert!(
        SENSITIVE_KEY_SUBSTRINGS
            .iter()
            .any(|part| part.contains("token"))
    );
}

const API_TOKEN: &str = "test-r189-token-abcdefghijklmnopqrst-32chars";
const NETWORK_PEER: &str = "192.168.1.5";

/// An app that has the token of r189, and a visitor on the local network.
fn rig_189() -> Rig {
    Setup {
        config_text: Setup::with_token(API_TOKEN),
        ..Setup::default()
    }
    .build()
}

#[tokio::test]
async fn a_visitor_from_the_network_with_the_token_may_change_the_log_level() {
    // `test_post_log_level_non_loopback_with_valid_token_returns_200`
    let _turn = turn().await;
    let rig = rig_189();
    let bearer = format!("Bearer {API_TOKEN}");
    let reply = rig
        .send(
            "POST",
            LOG_LEVEL,
            NETWORK_PEER,
            &[("authorization", &bearer)],
            r#"{"level":"INFO"}"#,
        )
        .await;
    assert_eq!(reply.status, 200, "{}", reply.body);
    assert_eq!(reply.json()["success"], json!(true));
}

#[tokio::test]
async fn a_visitor_from_the_network_without_the_token_may_not_change_the_log_level() {
    // `test_post_log_level_non_loopback_without_token_returns_403`
    let _turn = turn().await;
    let rig = rig_189();
    let reply = rig
        .send("POST", LOG_LEVEL, NETWORK_PEER, &[], r#"{"level":"INFO"}"#)
        .await;
    assert_eq!(reply.status, 403, "{}", reply.body);
}

#[tokio::test]
async fn a_visitor_from_the_network_with_a_wrong_token_may_not_change_the_log_level() {
    // `test_post_log_level_non_loopback_with_wrong_token_returns_403`
    let _turn = turn().await;
    let rig = rig_189();
    let reply = rig
        .send(
            "POST",
            LOG_LEVEL,
            NETWORK_PEER,
            &[(
                "authorization",
                "Bearer wrong-token-with-enough-length-but-fake",
            )],
            r#"{"level":"INFO"}"#,
        )
        .await;
    assert_eq!(reply.status, 403, "{}", reply.body);
}

/// The request of `Rig::send`, with header values that are bytes. A client can send any byte in a
/// header value, and `Rig::send` takes text.
async fn send_bytes(
    rig: &Rig,
    peer: &str,
    headers: &[(&str, Vec<u8>)],
    body: &str,
) -> (u16, Value) {
    let mut builder = Request::builder()
        .method("POST")
        .uri(LOG_LEVEL)
        .header("host", format!("127.0.0.1:{}", rig::PORT))
        .header("content-type", "application/json");
    for (name, value) in headers {
        builder = builder.header(
            *name,
            HeaderValue::from_bytes(value).expect("a header value that a client can send"),
        );
    }
    let mut request = builder.body(Body::from(body.to_owned())).expect("request");
    request.extensions_mut().insert(ConnectInfo(SocketAddr::new(
        peer.parse().expect("peer address"),
        50_000,
    )));
    let response = rig.app.clone().oneshot(request).await.expect("served");
    let (parts, body) = response.into_parts();
    let bytes = to_bytes(body, 1 << 22).await.expect("body");
    (
        parts.status.as_u16(),
        serde_json::from_slice(&bytes).unwrap_or(Value::Null),
    )
}

/// The bytes that a client sends for a header value that WSGI shows as `shown`. A server hands
/// over one character for each byte, so a text that has a character above U+00FF cannot come from
/// a server. The test client of Flask can still produce one. The nearest request that a real
/// client can send for it is the UTF-8 bytes of the same text.
fn bytes_on_the_wire(shown: &str) -> Vec<u8> {
    shown
        .chars()
        .map(|c| u8::try_from(u32::from(c)).ok())
        .collect::<Option<Vec<u8>>>()
        .unwrap_or_else(|| shown.as_bytes().to_vec())
}

#[tokio::test]
async fn a_peer_with_a_non_ascii_token_header_gets_403_not_500() {
    // `test_a_peer_with_a_non_ascii_token_header_gets_403_not_500`, for the four header sets.
    let _turn = turn().await;
    let data = vector();
    let rig = Setup {
        config_text: network_text(
            "a-very-long-ascii-token-0123456789",
            &["192.168.0.0/16", "127.0.0.0/8"],
            None,
        ),
        ..Setup::default()
    }
    .build();
    let mut replay = Replay::new();
    for case in cases(&data, "non_ascii_route") {
        let headers: Vec<(&str, Vec<u8>)> = case["headers"]
            .as_object()
            .expect("the headers")
            .iter()
            .map(|(name, value)| (name.as_str(), bytes_on_the_wire(text(value))))
            .collect();
        rig.clock.advance(61.0);
        let (status, answer) =
            send_bytes(&rig, "192.168.1.9", &headers, r#"{"level":"WARNING"}"#).await;
        replay.check("status", case, &json!(status), &case["status"]);
        replay.check("body", case, &answer, &case["body"]);
        assert_eq!(answer["success"], json!(false));
    }
    replay.finish("gap_system_token non_ascii_route");
}

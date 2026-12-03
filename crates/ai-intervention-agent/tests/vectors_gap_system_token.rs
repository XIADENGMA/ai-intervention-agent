//! Replays `contract/vectors/gap_system_token.json`: the literal calls of the token tests
//! r189, r788 and r850, run on Python with the fixed values of the tests.
//!
//! - `configured`: r189 `test_returns_empty_when_unset`, `test_returns_token_when_configured`.
//! - `extract`: r189 `TestExtractRequestApiToken` (five tests).
//! - `api_authorized`: r189 `TestIsApiTokenAuthorized` (five tests) and r788 `TestTheComparison`
//!   (`test_ascii_tokens_behave_as_before`, the unicode tests, the characters outside latin-1).
//! - `authorized`: r189 `TestIsAuthorized` (five tests).
//! - `validate`: r189 `TestConfigValidation` (five tests).
//! - `visitors`: r850 `test_the_routes_and_the_access_control_see_the_same_visitor`,
//!   `test_a_refused_visitor_is_known_to_whoever_logs_it` (the address and the verdict) and
//!   `test_no_answer_is_not_this_machine`.
//!
//! The Rust port keeps the three checks twice: `web::system_common` for the routes of the log level
//! and the health, and `web::system_host::gate` for the routes of the token and of the config file.
//! Python has one copy. Every case runs on both.
//!
//! A header value in the vector is what WSGI hands over: one character for each byte that the
//! client sent. A value that has a character above U+00FF cannot come from a server, so it
//! cannot be a header here. The test client of Flask can still produce one, and Python answers
//! `False`. For such a value the replay calls the functions that the route is made of
//! (`extract_presented_token` and `token_matches`) with the text itself.

use std::net::SocketAddr;
use std::sync::Arc;

use ai_intervention_agent::config::{Config, NetworkSecurityConfig, netsec};
use ai_intervention_agent::web::AppState;
use ai_intervention_agent::web::access::{
    AccessPolicy, carries_forwarding_headers, proxy_hides_the_visitor, request_client_ip,
};
use ai_intervention_agent::web::auth::{extract_presented_token, token_matches};
use ai_intervention_agent::web::environ::{RequestFacts, RequestView};
use ai_intervention_agent::web::guard::configured_api_token;
use ai_intervention_agent::web::system_common::{
    is_api_token_authorized, is_authorized, is_loopback_request,
};
use ai_intervention_agent::web::system_host::gate;
use aiia_contract::vectors::{self, Replay};
use axum::http::{HeaderMap, HeaderName, HeaderValue, Method, Uri};
use serde_json::{Map, Value, json};

fn cases<'a>(data: &'a Value, name: &str) -> &'a [Value] {
    data[name]
        .as_array()
        .unwrap_or_else(|| panic!("vector set {name} is missing"))
}

fn text(case: &Value, key: &str) -> String {
    case[key].as_str().expect("text").to_owned()
}

/// A state whose configuration holds `token` exactly as given, with no cleaning. A test can then
/// hold a token that the configuration layer would drop, as the Python tests do when they patch
/// the helper.
fn state_with_token(token: &str) -> AppState {
    let mut config = Config::default();
    config.network_security.api_token = token.to_owned();
    AppState::for_tests_on("127.0.0.1", 8081, config)
}

/// The bytes that a client sent for a header value that WSGI shows as `text`. `None` for a text
/// that no byte string gives.
fn wire(text: &str) -> Option<Vec<u8>> {
    text.chars()
        .map(|c| u8::try_from(u32::from(c)).ok())
        .collect()
}

/// The headers of a case on the wire, or `None` when one value has no bytes.
fn wire_headers(headers: &Map<String, Value>) -> Option<Vec<(String, Vec<u8>)>> {
    headers
        .iter()
        .map(|(name, value)| Some((name.clone(), wire(value.as_str()?)?)))
        .collect()
}

fn view_of(headers: &[(String, Vec<u8>)], peer: &str) -> RequestView {
    let mut map = HeaderMap::new();
    for (name, value) in headers {
        map.append(
            HeaderName::from_bytes(name.as_bytes()).expect("a header name"),
            HeaderValue::from_bytes(value).expect("a header value"),
        );
    }
    RequestView::new(
        &Method::GET,
        &"/".parse::<Uri>().expect("uri"),
        &map,
        SocketAddr::new(peer.parse().expect("peer address"), 50_000),
    )
    .expect("a view")
}

fn facts_of(view: RequestView, client_ip: &str, hidden: bool) -> RequestFacts {
    RequestFacts {
        view: Arc::new(view),
        client_ip: client_ip.to_owned(),
        connection_ip: "127.0.0.1".to_owned(),
        visitor_is_hidden: hidden,
        csp_nonce: String::new(),
        limiter_key: client_ip.to_owned(),
    }
}

#[test]
fn the_configured_token_is_empty_when_unset_and_the_text_when_set() {
    let data = vectors::load("gap_system_token").expect("load vectors");
    let mut replay = Replay::new();
    for case in cases(&data, "configured") {
        let token = case["section"]["api_token"].as_str().unwrap_or("");
        let got = configured_api_token(&state_with_token(token));
        replay.check("configured_api_token", case, &json!(got), &case["out"]);
    }
    replay.finish("gap_system_token configured");
}

#[test]
fn the_presented_token_is_the_bearer_value_first_and_then_the_token_header() {
    let data = vectors::load("gap_system_token").expect("load vectors");
    let mut replay = Replay::new();
    for case in cases(&data, "extract") {
        let headers = case["headers"].as_object().expect("headers");
        let got = extract_presented_token(
            headers.get("Authorization").and_then(Value::as_str),
            headers.get("X-API-Token").and_then(Value::as_str),
        );
        replay.check("extract_presented_token", case, &json!(got), &case["out"]);
    }
    replay.finish("gap_system_token extract");
}

#[test]
fn a_request_is_authorized_by_the_api_token_alone_by_its_bytes() {
    let data = vectors::load("gap_system_token").expect("load vectors");
    let mut replay = Replay::new();
    let mut on_the_wire = 0;
    for case in cases(&data, "api_authorized") {
        let configured = text(case, "configured");
        let state = state_with_token(&configured);
        let headers = case["headers"].as_object().expect("headers");
        // The two functions that the check is made of, with the text as Python saw it.
        let presented = extract_presented_token(
            headers.get("Authorization").and_then(Value::as_str),
            headers.get("X-API-Token").and_then(Value::as_str),
        );
        let by_parts = token_matches(&configured_api_token(&state), &presented);
        replay.check("token_matches", case, &json!(by_parts), &case["out"]);
        // The check itself, on a request, for every value that a client can send.
        if let Some(sent) = wire_headers(headers) {
            on_the_wire += 1;
            let view = view_of(&sent, "192.168.1.5");
            let got = is_api_token_authorized(&state, &view);
            replay.check("is_api_token_authorized", case, &json!(got), &case["out"]);
            let facts = facts_of(view, "192.168.1.5", false);
            let got = gate::is_api_token_authorized(&state, &facts);
            replay.check(
                "gate::is_api_token_authorized",
                case,
                &json!(got),
                &case["out"],
            );
        }
    }
    assert!(on_the_wire > 15, "most of the cases must run on a request");
    replay.finish("gap_system_token api_authorized");
}

#[test]
fn this_computer_or_the_token_authorizes_and_a_wrong_token_does_not_lock_this_computer_out() {
    let data = vectors::load("gap_system_token").expect("load vectors");
    let mut replay = Replay::new();
    for case in cases(&data, "authorized") {
        let state = state_with_token(&text(case, "configured"));
        let headers = wire_headers(case["headers"].as_object().expect("headers"))
            .expect("the headers of these cases are latin-1");
        let client = text(case, "client_ip");
        let facts = facts_of(view_of(&headers, "127.0.0.1"), &client, false);
        let got = is_authorized(&state, &facts);
        replay.check("is_authorized", case, &json!(got), &case["out"]);
        let got = gate::is_authorized(&state, &facts);
        replay.check("gate::is_authorized", case, &json!(got), &case["out"]);
    }
    replay.finish("gap_system_token authorized");
}

#[test]
fn the_configuration_keeps_a_token_of_16_to_256_characters_without_white_space() {
    let data = vectors::load("gap_system_token").expect("load vectors");
    let mut replay = Replay::new();
    for case in cases(&data, "validate") {
        let checked = netsec::validate_network_security(&json!({"api_token": case["in"]}));
        replay.check(
            "validate_network_security",
            case,
            &checked["api_token"],
            &case["out"],
        );
    }
    replay.finish("gap_system_token validate");
}

fn policy_of(allowed: &Value, hops: Option<i64>) -> AccessPolicy {
    AccessPolicy::from_config(&NetworkSecurityConfig {
        allowed_networks: allowed
            .as_array()
            .expect("allowed networks")
            .iter()
            .map(|entry| entry.as_str().expect("network").to_owned())
            .collect(),
        trusted_proxy_hops: hops.unwrap_or(1),
        ..NetworkSecurityConfig::default()
    })
}

#[test]
fn the_access_list_and_the_routes_see_the_same_visitor() {
    let data = vectors::load("gap_system_token").expect("load vectors");
    let mut replay = Replay::new();
    for row in cases(&data["visitors"], "rows") {
        let policy = policy_of(&data["allowed"], row["hops"].as_i64());
        let hops = policy.trusted_proxy_hops();
        let peer = text(row, "peer");
        let forwarded = row["forwarded_for"].as_str();
        let client = request_client_ip(&peer, forwarded.unwrap_or(""), hops);
        replay.check("client address", row, &json!(client), &row["client"]);
        // `preprocess_request` let the visitor in, so the access list allows the address.
        replay.check(
            "the access list lets the visitor in",
            row,
            &json!(policy.is_ip_allowed(&client)),
            &json!(true),
        );
        let names: Vec<&str> = forwarded.map(|_| "x-forwarded-for").into_iter().collect();
        let hidden = proxy_hides_the_visitor(
            &peer,
            hops,
            carries_forwarding_headers(names),
            forwarded.unwrap_or(""),
        );
        replay.check("visitor is hidden", row, &json!(hidden), &row["hidden"]);
        let facts = facts_of(view_of(&[], &peer), &client, hidden);
        replay.check(
            "visitor is this computer",
            row,
            &json!(is_loopback_request(&facts)),
            &row["local"],
        );
        replay.check(
            "gate: visitor is this computer",
            row,
            &json!(gate::is_loopback_request(&facts)),
            &row["local"],
        );
    }
    replay.finish("gap_system_token visitors");
}

#[test]
fn a_refused_visitor_is_refused_with_its_address_known() {
    let data = vectors::load("gap_system_token").expect("load vectors");
    let refused = &data["visitors"]["refused"];
    let policy = policy_of(&data["allowed"], None);
    let peer = text(refused, "peer");
    let client = request_client_ip(&peer, "", policy.trusted_proxy_hops());
    assert_eq!(json!(client), refused["client"], "the address that is kept");
    assert_eq!(
        json!(!policy.is_ip_allowed(&client)),
        refused["raised"],
        "Python raised Forbidden, so the access list refuses the address"
    );
}

#[test]
fn a_request_that_no_hook_saw_is_not_this_computer() {
    let data = vectors::load("gap_system_token").expect("load vectors");
    let mut replay = Replay::new();
    let state = state_with_token(data["token_850"].as_str().expect("token"));
    for case in cases(&data["visitors"], "without_hook") {
        let headers: Vec<(String, Vec<u8>)> = case["token"]
            .as_str()
            .map(|token| {
                vec![(
                    "Authorization".to_owned(),
                    format!("Bearer {token}").into_bytes(),
                )]
            })
            .unwrap_or_default();
        let facts = facts_of(view_of(&headers, "127.0.0.1"), "", false);
        replay.check("client", case, &json!(facts.client_ip), &case["client"]);
        replay.check(
            "loopback",
            case,
            &json!(is_loopback_request(&facts)),
            &case["loopback"],
        );
        replay.check(
            "authorized",
            case,
            &json!(is_authorized(&state, &facts)),
            &case["authorized"],
        );
        replay.check(
            "gate: loopback",
            case,
            &json!(gate::is_loopback_request(&facts)),
            &case["loopback"],
        );
        replay.check(
            "gate: authorized",
            case,
            &json!(gate::is_authorized(&state, &facts)),
            &case["authorized"],
        );
    }
    replay.finish("gap_system_token without_hook");
}

//! Replays `contract/vectors/web_guard.json.gz`, recorded from the token wall mixin: who counts as
//! this computer and the guard of a stream that stays open.

use std::collections::HashMap;
use std::net::SocketAddr;
use std::sync::Arc;

use ai_intervention_agent::clock::ManualClock;
use ai_intervention_agent::config::{Config, ConfigHandle};
use ai_intervention_agent::notify::manager::NotificationManager;
use ai_intervention_agent::notify::settings::SettingsHandle;
use ai_intervention_agent::tasks::{DEFAULT_MAX_TASKS, TaskQueue};
use ai_intervention_agent::web::AppState;
use ai_intervention_agent::web::environ::{RequestFacts, RequestView};
use ai_intervention_agent::web::guard::{
    client_is_on_this_computer, open_stream_guard, remote_clients_need_token,
};
use ai_intervention_agent::web::hosts::FixedCards;
use ai_intervention_agent::web::state::WebSettings;
use aiia_contract::vectors::{self, Replay};
use axum::http::{HeaderMap, HeaderName, HeaderValue, Method, Uri};
use serde_json::{Value, json};

const PORT: u16 = 8081;

fn cases<'a>(data: &'a Value, name: &str) -> &'a [Value] {
    data[name]
        .as_array()
        .unwrap_or_else(|| panic!("vector set {name} is missing"))
}

fn texts(value: &Value) -> Vec<String> {
    value
        .as_array()
        .expect("a list")
        .iter()
        .map(|item| item.as_str().expect("text").to_owned())
        .collect()
}

fn config_with(token: &str) -> Config {
    let mut config = Config::default();
    config.network_security.api_token = token.to_owned();
    config
}

fn state(host: &str, cards: Vec<String>, token: &str) -> AppState {
    let clock = Arc::new(ManualClock::new(1_000.0));
    AppState::with_parts(
        host.to_owned(),
        PORT,
        Arc::new(ConfigHandle::new(config_with(token))),
        WebSettings::default(),
        clock.clone(),
        Arc::new(FixedCards(cards)),
        Arc::new(TaskQueue::new(DEFAULT_MAX_TASKS, None, clock.clone())),
        Arc::new(NotificationManager::new(
            SettingsHandle::default(),
            clock,
            None,
        )),
    )
}

/// One state for each bind address and set of cards. Building one is the slow part of a case.
#[derive(Default)]
struct States(HashMap<(String, Vec<String>), AppState>);

impl States {
    fn get(&mut self, case: &Value, token: &str) -> &AppState {
        let host = case["host"].as_str().expect("host").to_owned();
        let cards = texts(&case["cards"]);
        let state = self
            .0
            .entry((host.clone(), cards.clone()))
            .or_insert_with(|| state(&host, cards, token));
        state.config.replace(config_with(token));
        state
    }
}

/// The request as the hook sees it: the header names, the facts of the hook and the client.
fn request(case: &Value, headers: &[(String, String)]) -> (RequestView, RequestFacts) {
    let mut map = HeaderMap::new();
    for name in texts(&case["header_names"]) {
        map.append(
            HeaderName::from_bytes(name.as_bytes()).expect("header name"),
            HeaderValue::from_static("x"),
        );
    }
    // A header of the case replaces a bare name of the same kind, as a dict does in the recorder.
    for (name, value) in headers {
        map.insert(
            HeaderName::from_bytes(name.as_bytes()).expect("header name"),
            HeaderValue::from_str(value).expect("header value"),
        );
    }
    let view = RequestView::new(
        &Method::GET,
        &"/x".parse::<Uri>().expect("uri"),
        &map,
        SocketAddr::from(([127, 0, 0, 1], 5000)),
    )
    .expect("view");
    let facts = RequestFacts {
        view: Arc::new(view.clone()),
        client_ip: case["client"].as_str().expect("client").to_owned(),
        connection_ip: case["connection_ip"]
            .as_str()
            .expect("connection")
            .to_owned(),
        visitor_is_hidden: case["visitor_is_hidden"].as_bool().expect("hidden"),
        csp_nonce: String::new(),
        limiter_key: String::new(),
    };
    (view, facts)
}

#[test]
fn this_computer_is_what_python_said_for_every_bind_and_visitor() {
    let data = vectors::load("web_guard").expect("load vectors");
    let mut replay = Replay::new();
    let mut states = States::default();
    for case in cases(&data, "this_computer") {
        let state = states.get(case, &"t".repeat(20));
        let (view, facts) = request(case, &[]);
        let got = client_is_on_this_computer(state, &view, &facts, &facts.client_ip);
        replay.check(
            "_client_is_on_this_computer",
            case,
            &json!(got),
            &case["out"],
        );
    }
    replay.finish("web_guard this_computer");
}

#[test]
fn a_stream_guard_follows_the_token_as_python_does() {
    let data = vectors::load("web_guard").expect("load vectors");
    let mut replay = Replay::new();
    let mut states = States::default();
    for case in cases(&data, "stream_guard") {
        let state = states.get(case, case["start_token"].as_str().expect("token"));
        let headers: Vec<(String, String)> = case["headers"]
            .as_object()
            .expect("headers")
            .iter()
            .map(|(name, value)| (name.clone(), value.as_str().expect("value").to_owned()))
            .collect();
        let (view, facts) = request(case, &headers);
        let got = match open_stream_guard(state, &view, &facts) {
            None => Value::Null,
            Some(guard) => {
                let mut checks = vec![guard.may_continue()];
                for token in texts(&case["changes"]) {
                    state.config.replace(config_with(&token));
                    checks.push(guard.may_continue());
                }
                json!(checks)
            }
        };
        replay.check("_open_stream_guard", case, &got, &case["out"]);
    }
    replay.finish("web_guard stream_guard");
}

#[test]
fn only_a_loopback_bind_keeps_the_wall_away() {
    let data = vectors::load("web_guard").expect("load vectors");
    let mut replay = Replay::new();
    for case in cases(&data, "remote_clients") {
        let state = state(case["host"].as_str().expect("host"), Vec::new(), "");
        let got = json!(remote_clients_need_token(&state));
        replay.check("_remote_clients_need_token", case, &got, &case["out"]);
    }
    replay.finish("web_guard remote_clients");
}

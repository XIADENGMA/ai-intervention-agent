//! The open health route behind the token wall, as its Python test calls it.
//!
//! `test_the_open_health_route_keeps_this_computers_details_back.py` builds a Web UI that listens
//! on `0.0.0.0` and has an API token. It sends `GET /api/system/health` from many addresses with
//! many header sets and reads three fields: `config_file_path`, `web_ui_env_overrides` and
//! `build`. The visits and what Python answered are in `contract/vectors/gap_system_health_wall.json`,
//! which a recorder made with the real Flask app. Here the whole app answers on a real config
//! file, so the access list, the token wall and the route run as they do on a server.
//!
//! The first test replays every visit and compares what a monitor and a stranger can read. It
//! also covers the rows that the Python test leaves out. Each test after it names the Python
//! tests that it locks and makes the same assertions on the answer of Rust.
//!
//! Locks, by the name of the Python test:
//!
//! - `TestWhoSeesTheDetails`: `test_a_program_on_this_computer_sees_them[127.0.0.1]` and `[::1]`,
//!   `test_another_device_without_the_token_does_not`,
//!   `test_another_device_with_the_token_does[bearer]` and `[x-api-token]`,
//!   `test_a_wrong_token_does_not_help`,
//!   `test_a_visitor_of_a_local_proxy_without_the_token_does_not`,
//!   `test_a_visitor_that_a_local_proxy_does_not_name_does_not`,
//!   `test_a_visitor_of_a_local_proxy_with_the_token_does`,
//!   `test_a_web_ui_with_no_token_set_shows_them_to_this_computer_only`,
//!   `test_a_web_ui_on_loopback_shows_them_to_this_computer`
//! - `TestMonitorsLoseNothing`:
//!   `test_the_status_code_and_the_checks_are_the_same_for_everybody`,
//!   `test_the_route_stays_open_to_a_device_with_no_token`,
//!   `test_the_other_routes_are_still_behind_the_wall`,
//!   `test_the_answer_has_every_field_for_everybody`
//! - `TestNoPathReachesAStranger`:
//!   `test_the_text_of_the_answer_holds_no_part_of_the_config_path`,
//!   `test_the_text_of_the_answer_holds_no_commit_for_a_stranger`
//!
//! The scenarios `gap_system_health_wall` and `gap_system_health_wall_no_token` run the same
//! visits against the real binary.

#![cfg(unix)]

mod gap_system_support;
#[path = "system_host_support/rig.rs"]
mod rig;
mod system_host_support;

use std::sync::Arc;

use ai_intervention_agent::notify::manager::NotificationManager;
use ai_intervention_agent::notify::settings::SettingsHandle;
use ai_intervention_agent::tasks::{DEFAULT_MAX_TASKS, TaskQueue};
use ai_intervention_agent::web::hosts::FixedCards;
use ai_intervention_agent::web::state::WebSettings;
use ai_intervention_agent::web::{self, AppState};
use aiia_contract::vectors::{self, Replay};
use gap_system_support::{in_order, sorted_keys, turn};
use rig::{PORT, Reply, Rig, Setup};
use serde_json::{Map, Value, json};

const HEALTH: &str = "/api/system/health";
const DETAILS: [&str; 3] = ["config_file_path", "web_ui_env_overrides", "build"];

/// The name that the Python test sends in `Host`. The Web UI trusts it as its mDNS name.
const HOST_HEADER: &str = "ai.local:8081";

/// The keys of a row that hold what Python answered. The other keys describe the visit.
const ANSWER_KEYS: [&str; 7] = [
    "status",
    "keys",
    "details",
    "rest",
    "build_keys",
    "leaks",
    "body",
];

fn vector() -> Value {
    vectors::load("gap_system_health_wall").expect("load vectors")
}

fn rows(data: &Value) -> &[Value] {
    data["rows"].as_array().expect("the rows")
}

fn row<'a>(data: &'a Value, id: &str) -> &'a Value {
    rows(data)
        .iter()
        .find(|row| row["id"] == id)
        .unwrap_or_else(|| panic!("row {id} is missing from the vector"))
}

fn text(value: &Value) -> &str {
    value.as_str().expect("a text")
}

/// The Web UI of a row: the address it listens on, the token in its config file and the network
/// cards of its computer.
fn rig_of(row: &Value) -> Rig {
    let token = text(&row["token"]);
    let base = Setup {
        host: text(&row["host"]),
        config_text: if token.is_empty() {
            String::new()
        } else {
            Setup::with_token(token)
        },
        ..Setup::default()
    }
    .build();
    let cards: Vec<String> = row["cards"]
        .as_array()
        .expect("the cards")
        .iter()
        .map(|card| text(card).to_owned())
        .collect();
    if cards.is_empty() {
        return base;
    }
    // `Setup` gives the computer no card. A visitor that comes from the address of a card is on
    // this computer for the wall, and the row asks what the health route says to it.
    let state = AppState::with_parts(
        text(&row["host"]).to_owned(),
        PORT,
        Arc::clone(&base.state.config),
        WebSettings::default(),
        base.clock.clone(),
        Arc::new(FixedCards(cards)),
        Arc::new(TaskQueue::new(DEFAULT_MAX_TASKS, None, base.clock.clone())),
        Arc::new(NotificationManager::new(
            SettingsHandle::default(),
            base.clock.clone(),
            None,
        )),
    );
    // A rig that drops stops its config manager, so its fields are set one by one, not moved.
    let mut rig = base;
    rig.app = web::app(state.clone());
    rig.state = state;
    rig
}

/// Send one visit. A minute separates two visits of a rig, so that no rate limit sees both.
async fn send(rig: &Rig, peer: &str, headers: &[(String, String)], path: &str) -> Reply {
    rig.clock.advance(61.0);
    let mut sent: Vec<(&str, &str)> = vec![("host", HOST_HEADER)];
    sent.extend(
        headers
            .iter()
            .map(|(name, value)| (name.as_str(), value.as_str())),
    );
    rig.send("GET", path, peer, &sent, "").await
}

async fn visit(rig: &Rig, row: &Value) -> Reply {
    let headers: Vec<(String, String)> = row["headers"]
        .as_object()
        .expect("the headers")
        .iter()
        .map(|(name, value)| (name.to_lowercase(), text(value).to_owned()))
        .collect();
    send(rig, text(&row["peer"]), &headers, text(&row["path"])).await
}

/// The config path that a program on this computer reads, which the leak checks look for.
async fn local_path(rig: &Rig) -> String {
    let reply = send(rig, "127.0.0.1", &[], HEALTH).await;
    reply.json()["config_file_path"]
        .as_str()
        .expect("this computer sees the config path")
        .to_owned()
}

/// What the visit of a row answered, with the config path that this computer sees on the same app.
async fn ask(data: &Value, id: &str) -> (Reply, String) {
    let row = row(data, id);
    let rig = rig_of(row);
    let local = local_path(&rig).await;
    (visit(&rig, row).await, local)
}

fn kind(value: &Value) -> &'static str {
    match value {
        Value::Null => "null",
        Value::String(_) => "text",
        Value::Object(_) => "object",
        Value::Bool(_) => "bool",
        Value::Array(_) => "list",
        Value::Number(number) if number.is_f64() => "float",
        Value::Number(_) => "int",
    }
}

/// What a monitor reads of a health answer.
fn rest_of(body: &Value) -> Value {
    let checks = body["checks"]
        .as_object()
        .map(sorted_keys)
        .unwrap_or_default();
    json!({
        "status": body["status"],
        "checks": checks,
        "version": body["version"],
        "has_uptime": !body["uptime_seconds"].is_null(),
    })
}

/// What the recorder keeps of an answer.
fn summarize(reply: &Reply, local_path: &str) -> Value {
    let body: Value = serde_json::from_str(&reply.body).unwrap_or(Value::Null);
    let mut out = Map::new();
    out.insert("status".to_owned(), json!(reply.status));
    let Some(object) = body.as_object().filter(|map| map.contains_key("checks")) else {
        out.insert("body".to_owned(), body);
        return Value::Object(out);
    };
    out.insert("keys".to_owned(), json!(sorted_keys(object)));
    let details: Map<String, Value> = DETAILS
        .iter()
        .map(|name| {
            let shown = object.get(*name).map_or("missing", kind);
            ((*name).to_owned(), json!(shown))
        })
        .collect();
    out.insert("details".to_owned(), Value::Object(details));
    out.insert("rest".to_owned(), rest_of(&body));
    let build_keys = match object.get("build") {
        Some(Value::Object(build)) => json!(sorted_keys(build)),
        _ => Value::Null,
    };
    out.insert("build_keys".to_owned(), build_keys);
    out.insert(
        "leaks".to_owned(),
        json!({
            "config_path": !local_path.is_empty() && reply.body.contains(local_path),
            "config_toml": reply.body.contains("config.toml"),
            "git_commit_key": reply.body.contains("git_commit"),
        }),
    );
    Value::Object(out)
}

fn recorded(row: &Value) -> Value {
    Value::Object(
        ANSWER_KEYS
            .iter()
            .filter_map(|key| {
                row.get(*key)
                    .map(|value| ((*key).to_owned(), value.clone()))
            })
            .collect(),
    )
}

fn assert_shows_the_details(id: &str, reply: &Reply) {
    let body = reply.json();
    assert!(
        body["config_file_path"].is_string(),
        "{id}: config_file_path is not a text: {body}"
    );
    assert!(
        body["web_ui_env_overrides"].is_object(),
        "{id}: web_ui_env_overrides is not an object: {body}"
    );
    assert!(
        body["build"].is_object(),
        "{id}: build is not an object: {body}"
    );
}

fn assert_hides_the_details(id: &str, reply: &Reply) {
    let body = reply.json();
    for name in DETAILS {
        assert_eq!(
            body.get(name),
            Some(&Value::Null),
            "{id}: {name} must be present and null: {body}"
        );
    }
}

#[tokio::test]
async fn every_visit_gets_the_answer_that_python_gave() {
    let _turn = turn().await;
    let data = vector();
    // The answer names the version of the program, which is the number of this build here and
    // the number of the Python release in the recording.
    let mut replay = Replay::of_this_version();
    for row in rows(&data) {
        let rig = rig_of(row);
        let local = local_path(&rig).await;
        let reply = visit(&rig, row).await;
        let label = format!("{}: {}", text(&row["id"]), text(&row["test"]));
        let visit = json!({
            "host": row["host"],
            "token": row["token"],
            "cards": row["cards"],
            "peer": row["peer"],
            "headers": row["headers"],
            "path": row["path"],
        });
        replay.check(
            &label,
            &visit,
            &in_order(&summarize(&reply, &local)),
            &in_order(&recorded(row)),
        );
    }
    replay.finish("gap_system_health_wall");
}

#[tokio::test]
async fn a_program_on_this_computer_sees_them() {
    let _turn = turn().await;
    let data = vector();
    // `test_a_program_on_this_computer_sees_them[127.0.0.1]` and `[::1]`
    for id in ["local_ipv4", "local_ipv6"] {
        let (reply, _) = ask(&data, id).await;
        assert_shows_the_details(id, &reply);
    }
}

#[tokio::test]
async fn another_device_without_the_token_does_not() {
    let _turn = turn().await;
    let (reply, _) = ask(&vector(), "lan_no_token").await;
    assert_eq!(reply.status, 200);
    assert_hides_the_details("lan_no_token", &reply);
}

#[tokio::test]
async fn another_device_with_the_token_does() {
    let _turn = turn().await;
    let data = vector();
    // `test_another_device_with_the_token_does[bearer]` and `[x-api-token]`
    for id in ["lan_bearer", "lan_x_api_token"] {
        let (reply, _) = ask(&data, id).await;
        assert_shows_the_details(id, &reply);
    }
}

#[tokio::test]
async fn a_wrong_token_does_not_help() {
    let _turn = turn().await;
    let (reply, _) = ask(&vector(), "lan_wrong_token").await;
    assert_eq!(reply.status, 200);
    assert_hides_the_details("lan_wrong_token", &reply);
}

#[tokio::test]
async fn a_visitor_of_a_local_proxy_without_the_token_does_not() {
    let _turn = turn().await;
    let (reply, _) = ask(&vector(), "proxy_visitor_no_token").await;
    assert_hides_the_details("proxy_visitor_no_token", &reply);
}

#[tokio::test]
async fn a_visitor_that_a_local_proxy_does_not_name_does_not() {
    let _turn = turn().await;
    let (reply, _) = ask(&vector(), "proxy_visitor_not_named").await;
    assert_hides_the_details("proxy_visitor_not_named", &reply);
}

#[tokio::test]
async fn a_visitor_of_a_local_proxy_with_the_token_does() {
    let _turn = turn().await;
    let (reply, _) = ask(&vector(), "proxy_visitor_with_token").await;
    assert!(reply.json()["config_file_path"].is_string());
}

#[tokio::test]
async fn a_web_ui_with_no_token_set_shows_them_to_this_computer_only() {
    let _turn = turn().await;
    let data = vector();
    let (local, _) = ask(&data, "no_token_local").await;
    let (stranger, _) = ask(&data, "no_token_lan").await;
    assert!(local.json()["config_file_path"].is_string());
    assert_hides_the_details("no_token_lan", &stranger);
}

#[tokio::test]
async fn a_web_ui_on_loopback_shows_them_to_this_computer() {
    let _turn = turn().await;
    let (reply, _) = ask(&vector(), "loopback_web_ui_local").await;
    assert!(reply.json()["config_file_path"].is_string());
}

#[tokio::test]
async fn the_status_code_and_the_checks_are_the_same_for_everybody() {
    let _turn = turn().await;
    let data = vector();
    let (inside, _) = ask(&data, "local_ipv4").await;
    let (outside, _) = ask(&data, "lan_no_token").await;
    assert_eq!(inside.status, 200);
    assert_eq!(outside.status, 200);
    assert_eq!(rest_of(&inside.json()), rest_of(&outside.json()));
}

#[tokio::test]
async fn the_route_stays_open_to_a_device_with_no_token() {
    let _turn = turn().await;
    // Not a 401: monitors ask before they have a token.
    let (reply, _) = ask(&vector(), "lan_no_token").await;
    assert_eq!(reply.status, 200);
}

#[tokio::test]
async fn the_other_routes_are_still_behind_the_wall() {
    let _turn = turn().await;
    let (reply, _) = ask(&vector(), "other_route_lan").await;
    assert_eq!(reply.status, 401);
}

#[tokio::test]
async fn the_answer_has_every_field_for_everybody() {
    let _turn = turn().await;
    let data = vector();
    let (inside, _) = ask(&data, "local_ipv4").await;
    let (outside, _) = ask(&data, "lan_no_token").await;
    let keys = |reply: &Reply| {
        let body = reply.json();
        sorted_keys(body.as_object().expect("an object"))
            .into_iter()
            .cloned()
            .collect::<Vec<String>>()
    };
    assert_eq!(keys(&inside), keys(&outside));
}

#[tokio::test]
async fn the_text_of_the_answer_holds_no_part_of_the_config_path() {
    let _turn = turn().await;
    let (reply, path) = ask(&vector(), "lan_no_token").await;
    assert!(!path.is_empty());
    assert!(!reply.body.contains(&path));
    assert!(!reply.body.contains("config.toml"));
}

#[tokio::test]
async fn the_text_of_the_answer_holds_no_commit_for_a_stranger() {
    let _turn = turn().await;
    let data = vector();
    let (local, _) = ask(&data, "local_ipv4").await;
    let local = local.json();
    let commit = local["build"]["git_commit"].as_str().unwrap_or_default();
    let (reply, _) = ask(&data, "lan_no_token").await;
    assert!(!reply.body.contains("git_commit"));
    if !commit.is_empty() && commit != "unknown" {
        assert!(!reply.body.contains(commit));
    }
}

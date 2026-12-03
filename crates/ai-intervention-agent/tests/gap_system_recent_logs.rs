//! The recent-logs route and the limit of the ring, as `test_recent_logs_endpoint_r52b.py` calls
//! them.
//!
//! Most of the Python tests read the source of the route for its path, its method, its limit and
//! its call of `get_recent_logs`. Three of them call `get_recent_logs(limit=N)` on a ring of 150
//! lines. The vector `gap_system_recent_logs` holds the helper with the limits of the test and
//! the real route on the same ring, with the answers that Python gave. The first three tests
//! replay it. Each test after them names the Python tests that it locks and makes the same
//! assertions on the answer of Rust. The ring belongs to the process, so every test takes a turn
//! that empties it.
//!
//! Locks, by the name of the Python test:
//!
//! - `TestRouteShape`: `test_route_path_registered`, `test_route_method_is_get`,
//!   `test_handler_calls_get_recent_logs`. `test_rate_limit_present` is locked in
//!   `gap_system_token_routes.rs`, by the 30 calls a minute that Python allows.
//! - `TestNotLoopbackGated`: `test_no_loopback_check`
//! - `TestGetRecentLogsAPISupportsLimit`: `test_limit_50_returns_50`,
//!   `test_limit_at_buffer_max_returns_all_entries`,
//!   `test_limit_greater_than_buffer_returns_all_entries`
//!
//! Not locked, and `n/a`: `test_endpoint_has_swagger_docstring` reads the docstring of the view
//! for the words `tags:` and `responses:`.

#![cfg(unix)]

mod gap_system_support;
#[path = "system_host_support/rig.rs"]
mod rig;
mod system_host_support;

use ai_intervention_agent::logging::{self, RING_MAXLEN, WARNING};
use aiia_contract::vectors::{self, Replay};
use gap_system_support::{in_order, sorted_keys, turn};
use rig::{Reply, Rig, Setup};
use serde_json::{Map, Value, json};

const PATH: &str = "/api/system/recent-logs";
const LOOPBACK: &str = "127.0.0.1";
const NETWORK: &str = "192.168.1.5";

fn vector() -> Value {
    vectors::load("gap_system_recent_logs").expect("load vectors")
}

/// The ring of the Python test: `msg-0` to `msg-149`, level WARNING, logger `src`.
fn fill_ring(data: &Value) {
    logging::clear_recent_logs();
    let lines = data["lines"].as_u64().expect("the number of lines");
    for i in 0..lines {
        logging::global().record_to_ring(WARNING, "src", &format!("msg-{i}"));
    }
}

fn text(value: &Value) -> &str {
    value.as_str().expect("a text")
}

fn without(value: &Value, key: &str) -> Value {
    let mut map = value.as_object().cloned().unwrap_or_default();
    map.shift_remove(key);
    Value::Object(map)
}

fn messages(reply: &Reply) -> Vec<String> {
    reply.json()["entries"]
        .as_array()
        .expect("entries")
        .iter()
        .map(|entry| entry["message"].as_str().expect("a text").to_owned())
        .collect()
}

async fn get(rig: &Rig, peer: &str, query: &str) -> Reply {
    rig.send("GET", &format!("{PATH}{query}"), peer, &[], "")
        .await
}

/// What the recorder keeps of a call of the route.
fn summarize(row: &Value, reply: &Reply) -> Value {
    let mut out = Map::new();
    for key in ["method", "peer", "query"] {
        out.insert(key.to_owned(), row[key].clone());
    }
    out.insert("status".to_owned(), json!(reply.status));
    let body: Value = serde_json::from_str(&reply.body).unwrap_or(Value::Null);
    if reply.status != 200 {
        let allow = reply
            .headers
            .get("allow")
            .and_then(|value| value.to_str().ok());
        out.insert("allow".to_owned(), json!(allow));
        out.insert("body".to_owned(), body);
        return Value::Object(out);
    }
    let entries = body["entries"].as_array().cloned().unwrap_or_default();
    out.insert("count".to_owned(), body["count"].clone());
    out.insert(
        "entries_match_count".to_owned(),
        json!(body["count"].as_u64() == Some(entries.len() as u64)),
    );
    let message_of = |entry: Option<&Value>| entry.map_or(Value::Null, |e| e["message"].clone());
    out.insert("first".to_owned(), message_of(entries.first()));
    out.insert("last".to_owned(), message_of(entries.last()));
    out.insert(
        "keys".to_owned(),
        json!(sorted_keys(body.as_object().expect("an object"))),
    );
    out.insert(
        "entry".to_owned(),
        entries
            .first()
            .map_or(Value::Null, |entry| without(entry, "ts_unix")),
    );
    out.insert("success".to_owned(), body["success"].clone());
    Value::Object(out)
}

#[tokio::test]
async fn every_helper_limit_gives_the_lines_that_python_gave() {
    let _turn = turn().await;
    let data = vector();
    assert_eq!(data["ring_maxlen"], json!(RING_MAXLEN));
    let mut replay = Replay::new();
    for row in data["helper"].as_array().expect("helper rows") {
        fill_ring(&data);
        let entries = logging::recent_logs(row["limit"].as_i64());
        let values: Vec<Value> = entries.iter().map(|entry| json!(entry)).collect();
        let first = values.first().cloned().unwrap_or(Value::Null);
        let got = json!({
            "limit": row["limit"],
            "count": values.len(),
            "messages": values.iter().map(|v| v["message"].clone()).collect::<Vec<_>>(),
            "keys": sorted_keys(first.as_object().expect("an entry")),
            "first": without(&first, "ts_unix"),
            "time_is_int": values.iter().all(|v| v["ts_unix"].is_i64()),
        });
        replay.check("helper", row, &got, &without(row, "test"));
    }
    replay.finish("gap_system_recent_logs helper");
}

#[tokio::test]
async fn every_route_call_gives_the_answer_that_python_gave() {
    let _turn = turn().await;
    let data = vector();
    let mut replay = Replay::new();
    for row in data["routes"].as_array().expect("route rows") {
        fill_ring(&data);
        let rig = Setup::default().build();
        let (method, query) = (text(&row["method"]), text(&row["query"]));
        let peer = text(&row["peer"]);
        let reply = rig
            .send(method, &format!("{PATH}{query}"), peer, &[], "")
            .await;
        let label = format!("{method} {query:?} from {peer}: {}", text(&row["why"]));
        replay.check(
            &label,
            row,
            &in_order(&summarize(row, &reply)),
            &in_order(&without(row, "why")),
        );
    }
    replay.finish("gap_system_recent_logs routes");
}

// TestRouteShape

#[tokio::test]
async fn the_route_is_registered_and_its_handler_reads_the_ring() {
    let _turn = turn().await;
    // `test_route_path_registered` and `test_handler_calls_get_recent_logs`: Python reads the
    // source. The route answers, and what it answers comes from the ring.
    fill_ring(&vector());
    let rig = Setup::default().build();
    let reply = get(&rig, LOOPBACK, "").await;
    assert_eq!(reply.status, 200);
    let lines = messages(&reply);
    assert_eq!(lines.len(), 50);
    assert_eq!(lines.first().map(String::as_str), Some("msg-100"));
    assert_eq!(lines.last().map(String::as_str), Some("msg-149"));
}

#[tokio::test]
async fn the_route_takes_get_and_nothing_else() {
    let _turn = turn().await;
    // `test_route_method_is_get`
    let rig = Setup::default().build();
    for method in ["POST", "PUT", "DELETE"] {
        let reply = rig.send(method, PATH, LOOPBACK, &[], "").await;
        assert_eq!(reply.status, 405, "{method}");
    }
    assert_eq!(get(&rig, LOOPBACK, "").await.status, 200);
}

// TestNotLoopbackGated

#[tokio::test]
async fn a_visitor_from_the_network_may_read_the_lines() {
    let _turn = turn().await;
    // `test_no_loopback_check`: Python reads the source for the name of the gate. The visible
    // behavior is that a visitor from the network gets the lines.
    fill_ring(&vector());
    let rig = Setup::default().build();
    let reply = get(&rig, NETWORK, "").await;
    assert_eq!(reply.status, 200);
    assert_eq!(messages(&reply).len(), 50);
}

// TestGetRecentLogsAPISupportsLimit

#[tokio::test]
async fn a_limit_of_50_gives_the_newest_50_lines() {
    let _turn = turn().await;
    // `test_limit_50_returns_50`
    fill_ring(&vector());
    let entries = logging::recent_logs(Some(50));
    assert_eq!(entries.len(), 50);
    assert_eq!(entries[0].message, "msg-100");
    assert_eq!(entries[49].message, "msg-149");
}

#[tokio::test]
async fn a_limit_at_the_size_of_the_ring_gives_every_line() {
    let _turn = turn().await;
    // `test_limit_at_buffer_max_returns_all_entries`: the ring holds 150 lines of 200.
    fill_ring(&vector());
    let limit = i64::try_from(RING_MAXLEN).expect("the size fits");
    assert_eq!(logging::recent_logs(Some(limit)).len(), 150);
}

#[tokio::test]
async fn a_limit_above_the_lines_in_the_ring_gives_all_of_them() {
    let _turn = turn().await;
    // `test_limit_greater_than_buffer_returns_all_entries`
    fill_ring(&vector());
    assert_eq!(logging::recent_logs(Some(999)).len(), 150);
}

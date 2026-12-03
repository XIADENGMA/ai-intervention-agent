//! Replays `contract/vectors/tasks_gap_ids.json`, recorded from the Python task id code.
//!
//! Locks `tests/test_task_id_url_safe_r780.py`: the prefix that a working directory name gives,
//! the facts the tests check on the whole id (no character that breaks a URL, `quote` leaves it
//! alone, ASCII, ends in a UUID), the fallback to `task`, unique ids, and the path that the MCP
//! process asks the Web UI for (`TestPythonUrlsEncodeTheTaskId`).

use std::collections::HashSet;
use std::sync::{Arc, Mutex, PoisonError};
use std::time::Duration;

use ai_intervention_agent::mcp::taskid::generate;
use ai_intervention_agent::mcp::web_client::{Target, WebClient};
use ai_intervention_agent::notify::urls::quote_component;
use aiia_contract::vectors::{self, Replay};
use axum::Json;
use axum::Router;
use axum::http::{Method, Uri};
use serde_json::{Value, json};

const UNSAFE: &str = "#?%/\\\"'<>&+;=[]{}()|^`~*!@$,: \t\r\n\0\x1b";

fn uuid_tail(id: &str) -> Option<&str> {
    let bytes = id.as_bytes();
    let start = id.len().checked_sub(36)?;
    if !id.is_char_boundary(start) || bytes.get(start.checked_sub(1)?) != Some(&b'-') {
        return None;
    }
    let tail = &id[start..];
    let shape = [8_usize, 4, 4, 4, 12];
    let groups: Vec<&str> = tail.split('-').collect();
    let hex = |group: &str| {
        group
            .bytes()
            .all(|byte| byte.is_ascii_digit() || (b'a'..=b'f').contains(&byte))
    };
    let ok = groups.len() == shape.len()
        && groups
            .iter()
            .zip(shape)
            .all(|(group, size)| group.len() == size && hex(group));
    ok.then_some(&id[..start - 1])
}

fn facts_of(id: &str) -> Value {
    json!({
        "prefix": uuid_tail(id),
        "unsafe_free": !id.chars().any(|c| UNSAFE.contains(c)),
        "quote_same": quote_component(id) == id,
        "ascii": id.is_ascii(),
    })
}

fn with_head(head: (&str, &Value), facts: Value) -> Value {
    let mut out = serde_json::Map::new();
    out.insert(head.0.to_owned(), head.1.clone());
    if let Value::Object(map) = facts {
        out.extend(map);
    }
    Value::Object(out)
}

#[test]
fn the_prefix_and_the_whole_id_are_what_python_makes() {
    let data = vectors::load("tasks_gap_ids").expect("load vectors");
    let mut replay = Replay::new();
    for case in data["prefixes"].as_array().expect("prefixes") {
        let name = case["name"].as_str().expect("name");
        let id = generate(Some(name));
        let got = with_head(("name", &json!(name)), facts_of(&id));
        replay.check("prefix", &case["name"], &got, case);
    }
    replay.finish("tasks_gap_ids prefixes");
}

#[test]
fn a_directory_that_cannot_be_read_gives_the_prefix_task() {
    let data = vectors::load("tasks_gap_ids").expect("load vectors");
    let mut replay = Replay::new();
    for case in data["fallbacks"].as_array().expect("fallbacks") {
        let got = with_head(("cause", &case["cause"]), facts_of(&generate(None)));
        replay.check("fallback", &case["cause"], &got, case);
    }
    replay.finish("tasks_gap_ids fallbacks");
}

#[test]
fn ids_stay_unique() {
    let data = vectors::load("tasks_gap_ids").expect("load vectors");
    let want = &data["unique"];
    let asked = want["asked"].as_u64().expect("asked");
    let name = want["name"].as_str().expect("name");
    let ids: HashSet<String> = (0..asked).map(|_| generate(Some(name))).collect();
    let got = json!({"name": name, "asked": asked, "distinct": ids.len()});
    let mut replay = Replay::new();
    replay.check("unique", &json!(name), &got, want);
    replay.finish("tasks_gap_ids unique");
}

type Seen = Arc<Mutex<Vec<(String, String)>>>;

/// A Web UI that answers every request with success and remembers the method and the path as they
/// came on the wire.
async fn recording_server() -> (std::net::SocketAddr, Seen) {
    let seen: Seen = Arc::default();
    let log = Arc::clone(&seen);
    let router = Router::new().fallback(move |method: Method, uri: Uri| {
        let log = Arc::clone(&log);
        async move {
            log.lock()
                .unwrap_or_else(PoisonError::into_inner)
                .push((method.to_string(), uri.path().to_owned()));
            Json(json!({"success": true}))
        }
    });
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0")
        .await
        .expect("bind");
    let address = listener.local_addr().expect("address");
    tokio::spawn(async move {
        let _ = axum::serve(listener, router).await;
    });
    (address, seen)
}

#[tokio::test]
async fn the_poll_and_the_close_ask_for_the_encoded_id() {
    let data = vectors::load("tasks_gap_ids").expect("load vectors");
    let (address, seen) = recording_server().await;
    let target = Target {
        host: "127.0.0.1".to_owned(),
        target_host: "127.0.0.1".to_owned(),
        port: i64::from(address.port()),
        base_url: format!("http://{address}"),
        token: None,
        timeout: Duration::from_secs(5),
        max_retries: 0,
    };
    let client = WebClient::new().expect("client");
    let mut replay = Replay::new();
    for case in data["urls"].as_array().expect("urls") {
        let id = case["task_id"].as_str().expect("task id");
        client.get_task(&target, id).await.expect("poll");
        client
            .close_task(&target, id, Duration::from_secs(2))
            .await
            .expect("close");
        let mut log = seen.lock().unwrap_or_else(PoisonError::into_inner);
        let got = json!({
            "calls": log.iter().map(|(method, path)| json!([method, path])).collect::<Vec<_>>(),
        });
        let want = json!({"calls": [["GET", case["get"]], ["POST", case["close"]]]});
        replay.check("urls", &case["task_id"], &got, &want);
        log.clear();
    }
    replay.finish("tasks_gap_ids urls");
}

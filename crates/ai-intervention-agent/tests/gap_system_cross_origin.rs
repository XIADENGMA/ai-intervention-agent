//! `tests/test_cross_origin_writes_r787.py` at the level of the crate.
//!
//! The Python file lists the routes of the Flask URL map, puts a stub behind each state-changing
//! one, and asks whether a foreign page gets to the stub. This file does the same with the list of
//! `contract/routes.json`, which is recorded from that URL map, and with the real handlers, so it
//! looks for the effects that a handler would leave: a launched editor, a changed config file, a
//! task in the queue, a stored answer. The scenarios `gap_system_cross_origin_*` compare the wire
//! with Python. These tests say which rule broke and keep the list of routes honest.
//!
//! Locks, by the name of the Python test:
//!
//! - `test_the_enumeration_sees_the_routes_that_matter`
//! - `test_the_listed_paths_are_real_get_routes`
//! - `test_a_foreign_page_never_reaches_a_handler`
//! - `test_every_way_a_browser_can_say_it_is_not_us_is_refused`
//! - `test_the_web_uis_own_pages_and_non_browser_clients_still_get_through`
//! - `test_reading_is_not_the_gates_business`
//! - `test_the_cors_allow_list_is_the_one_the_gate_uses`

#![cfg(unix)]

#[path = "system_host_support/rig.rs"]
mod rig;
mod system_host_support;

use std::collections::BTreeSet;

use ai_intervention_agent::web::origin::STATE_CONSUMING_GET_PATHS;
use aiia_contract::Layout;
use rig::{PORT, Rig, Setup};
use serde_json::{Value, json};

const WRITE_METHODS: [&str; 4] = ["POST", "PUT", "PATCH", "DELETE"];
const CONFIG: &str = "config/config.toml";
const FOREIGN: [(&str, &str); 2] = [
    ("origin", "https://evil.example"),
    ("sec-fetch-site", "cross-site"),
];

/// One state-changing method of a route of Flask's `url_map`, as `contract/routes.json` records it.
struct Route {
    method: String,
    /// The rule with every `<converter>` replaced by `t-1`, as the Python test does.
    url: String,
}

fn routes_file() -> Value {
    let layout = Layout::discover().expect("the workspace root");
    let text = std::fs::read_to_string(layout.routes_file()).expect("contract/routes.json");
    serde_json::from_str(&text).expect("routes.json is JSON")
}

fn concrete(rule: &str) -> String {
    let mut out = String::new();
    let mut rest = rule;
    while let Some(open) = rest.find('<') {
        out.push_str(&rest[..open]);
        let close = rest[open..].find('>').expect("a closing bracket") + open;
        out.push_str("t-1");
        rest = &rest[close + 1..];
    }
    out.push_str(rest);
    out
}

/// Every route that can change state, one entry for each of its write methods.
fn write_routes() -> Vec<Route> {
    let file = routes_file();
    let mut found = Vec::new();
    for route in file["routes"].as_array().expect("routes") {
        let url = concrete(route["path"].as_str().expect("a path"));
        for method in route["methods"].as_array().expect("methods") {
            let method = method.as_str().expect("a method");
            if WRITE_METHODS.contains(&method) {
                found.push(Route {
                    method: method.to_owned(),
                    url: url.clone(),
                });
            }
        }
    }
    found
}

fn is_the_refusal(body: &str) -> bool {
    serde_json::from_str::<Value>(body)
        .map(|value| value["error"] == "cross_origin_write_blocked")
        .unwrap_or(false)
}

/// What a handler of a state-changing route could have changed: an editor that was started, the
/// text of the config file (a token that was rotated, a banner that was dismissed), the tasks in
/// the queue and the answer that waits for the agent.
async fn effects(rig: &Rig) -> Value {
    let answer = rig.local("GET", "/api/feedback", "").await;
    json!({
        "editor_calls": rig.launcher.calls(),
        "config": rig.config_text(CONFIG),
        "tasks": rig.state.tasks.get_all_tasks().len(),
        "answer": answer.json(),
    })
}

/// The headers of a request from this computer, with the `Host` that the Flask test client sends.
fn as_a_page(headers: &[(&str, &str)]) -> Vec<(String, String)> {
    let mut all: Vec<(String, String)> = vec![("host".to_owned(), "localhost".to_owned())];
    all.extend(
        headers
            .iter()
            .map(|(name, value)| ((*name).to_owned(), (*value).to_owned())),
    );
    all
}

async fn send_with(rig: &Rig, method: &str, url: &str, headers: &[(String, String)]) -> rig::Reply {
    let borrowed: Vec<(&str, &str)> = headers
        .iter()
        .map(|(name, value)| (name.as_str(), value.as_str()))
        .collect();
    rig.send(method, url, "127.0.0.1", &borrowed, "{}").await
}

#[test]
fn the_enumeration_sees_the_routes_that_matter() {
    // test_the_enumeration_sees_the_routes_that_matter
    let urls: BTreeSet<String> = write_routes().into_iter().map(|route| route.url).collect();
    for needed in [
        "/api/submit",
        "/api/close",
        "/api/tasks",
        "/api/tasks/t-1/close",
        "/api/tasks/t-1/submit",
        "/api/system/open-config-file",
        "/api/system/rotate-api-token",
        "/api/update-notification-config",
    ] {
        assert!(urls.contains(needed), "{needed} is not listed: {urls:?}");
    }
    assert!(urls.len() >= 15, "{urls:?}");
}

#[test]
fn the_paths_that_read_and_clear_state_are_real_get_routes() {
    // test_the_listed_paths_are_real_get_routes: a renamed route would silently drop out of the
    // protection.
    let file = routes_file();
    let get_paths: BTreeSet<&str> = file["routes"]
        .as_array()
        .expect("routes")
        .iter()
        .filter(|route| {
            route["methods"]
                .as_array()
                .is_some_and(|methods| methods.iter().any(|method| method == "GET"))
        })
        .filter_map(|route| route["path"].as_str())
        .collect();
    for path in STATE_CONSUMING_GET_PATHS {
        assert!(get_paths.contains(path), "{path} is not a GET route");
    }
}

#[tokio::test]
async fn a_foreign_page_never_reaches_a_handler() {
    // test_a_foreign_page_never_reaches_a_handler
    let rig = Setup::default().build();
    let before = effects(&rig).await;
    let mut headers = as_a_page(&FOREIGN);
    headers.push(("content-type".to_owned(), "application/json".to_owned()));
    for route in write_routes() {
        let reply = send_with(&rig, &route.method, &route.url, &headers).await;
        let what = format!("{} {}", route.method, route.url);
        assert_eq!(reply.status, 403, "{what}: {}", reply.body);
        let body = reply.json();
        assert_eq!(body["success"], false, "{what}");
        assert_eq!(body["error"], "cross_origin_write_blocked", "{what}");
    }
    assert_eq!(effects(&rig).await, before);
}

#[tokio::test]
async fn every_way_a_browser_can_say_it_is_not_us_is_refused() {
    // test_every_way_a_browser_can_say_it_is_not_us_is_refused
    let table: [&[(&str, &str)]; 6] = [
        &[("origin", "https://evil.example")],
        &[("origin", "null")],
        &[("origin", "null"), ("sec-fetch-site", "cross-site")],
        &[("sec-fetch-site", "cross-site")],
        &[("sec-fetch-site", "same-site")],
        &[
            ("origin", "http://localhost:3000"),
            ("sec-fetch-site", "same-site"),
        ],
    ];
    for headers in table {
        let rig = Setup::default().build();
        let before = effects(&rig).await;
        let reply = send_with(&rig, "POST", "/api/submit", &as_a_page(headers)).await;
        assert_eq!(reply.status, 403, "{headers:?}: {}", reply.body);
        assert!(is_the_refusal(&reply.body), "{headers:?}: {}", reply.body);
        assert_eq!(effects(&rig).await, before, "{headers:?}");
    }
}

#[tokio::test]
async fn the_web_uis_own_pages_and_non_browser_clients_still_get_through() {
    // test_the_web_uis_own_pages_and_non_browser_clients_still_get_through. Python puts a stub
    // behind each route and wants a 200. The real handlers answer what they answer for an empty
    // body, so the lock is that none of them answers with the refusal. Each header set gets a
    // fresh Web UI, so that no named limit of a route turns the later sets into a 429.
    let localhost = format!("http://localhost:{PORT}");
    let loopback = format!("http://127.0.0.1:{PORT}");
    let table: Vec<Vec<(&str, &str)>> = vec![
        vec![],
        vec![("origin", "http://localhost")],
        vec![
            ("origin", "http://localhost"),
            ("sec-fetch-site", "same-origin"),
        ],
        vec![("sec-fetch-site", "same-origin")],
        vec![
            ("origin", "vscode-webview://0123abcd"),
            ("sec-fetch-site", "cross-site"),
        ],
        vec![
            ("origin", localhost.as_str()),
            ("sec-fetch-site", "cross-site"),
        ],
        vec![
            ("origin", loopback.as_str()),
            ("sec-fetch-site", "cross-site"),
        ],
    ];
    for headers in &table {
        let rig = Setup::default().build();
        let mut all = as_a_page(headers);
        all.push(("content-type".to_owned(), "application/json".to_owned()));
        for route in write_routes() {
            let reply = send_with(&rig, &route.method, &route.url, &all).await;
            assert!(
                !is_the_refusal(&reply.body),
                "{} {} {headers:?} was refused: {}",
                route.method,
                route.url,
                reply.body
            );
        }
    }
}

#[tokio::test]
async fn reading_is_not_the_gates_business() {
    // test_reading_is_not_the_gates_business
    let rig = Setup::default().build();
    let headers = as_a_page(&FOREIGN);
    for method in ["GET", "HEAD", "OPTIONS"] {
        let reply = send_with(&rig, method, "/api/health", &headers).await;
        assert_ne!(reply.status, 403, "{method}");
    }
}

#[tokio::test]
async fn the_cors_list_and_the_write_gate_name_the_same_origins() {
    // test_the_cors_allow_list_is_the_one_the_gate_uses. Python asks the allow-list for its
    // entries. Here the two users of the list are asked about the same origins: CORS echoes an
    // origin that the list holds, and the gate lets a cross-site write from it through.
    let rig = Setup::default().build();
    let localhost = format!("http://localhost:{PORT}");
    let loopback = format!("http://127.0.0.1:{PORT}");
    let table = [
        (localhost.as_str(), true),
        (loopback.as_str(), true),
        ("vscode-webview://abc", true),
        ("https://evil.example", false),
        ("http://localhost:8082", false),
        ("http://127.0.0.1:3000", false),
        ("evil-vscode-webview://abc", false),
    ];
    for (origin, listed) in table {
        let read = send_with(
            &rig,
            "GET",
            "/api/health",
            &[("origin".to_owned(), origin.to_owned())],
        )
        .await;
        let echoed = read
            .headers
            .get("access-control-allow-origin")
            .and_then(|value| value.to_str().ok());
        assert_eq!(echoed == Some(origin), listed, "CORS for {origin}");
        let write = send_with(
            &rig,
            "POST",
            "/api/session",
            &[
                ("origin".to_owned(), origin.to_owned()),
                ("sec-fetch-site".to_owned(), "cross-site".to_owned()),
            ],
        )
        .await;
        assert_eq!(is_the_refusal(&write.body), !listed, "gate for {origin}");
    }
}

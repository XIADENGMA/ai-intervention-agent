//! Replays `contract/vectors/gap_notify_sweep.json`, recorded by
//! `tools/golden/vectors/gap_notify_sweep.py` from the sweep of
//! `tests/test_write_routes_unusable_values_r797.py`.
//!
//! The Python sweep finds the write routes of the Flask app and the field names that each
//! handler reads, then sends every field with ten values that a caller should not send. It
//! asserts that no route answers 5xx and that no exception escapes. The recorder runs the same
//! discovery and writes the routes, the fields and the values. This replay sends the same
//! requests to the app of the crate.
//!
//! Four of the ten values are not JSON in the strict sense (`1e999`, `-Infinity`, `NaN` and an
//! integer of 400 digits). The port refuses a body that carries one with a 400 (decision D1),
//! which is below 500 and so satisfies the assertion.
//!
//! The Python sweep stops three things from leaving the machine: a send of a notification, the
//! launch of an editor and an outbound connection. Here the notifier of the app has no Bark
//! address, the launcher is a recorder, and the machine has an opener that is a plain file.

#![cfg(unix)]

mod gap_notify_support;

use std::collections::HashSet;
use std::os::unix::fs::PermissionsExt;
use std::path::Path;
use std::sync::Arc;

use ai_intervention_agent::config::env::MapEnv;
use ai_intervention_agent::config::paths::Platform;
use ai_intervention_agent::web::system_host::{HostServices, RecordingLauncher};
use aiia_contract::vectors;
use futures_util::FutureExt;
use gap_notify_support::Rig;
use serde_json::Value;

struct Route {
    method: String,
    path: String,
    fields: Vec<String>,
}

struct Sweep {
    values: Vec<String>,
    routes: Vec<Route>,
    body_ignored: Vec<(String, String)>,
}

fn text(value: &Value) -> String {
    value.as_str().expect("a recorded text").to_owned()
}

fn recorded() -> Sweep {
    let data = vectors::load("gap_notify_sweep").expect("load vectors");
    let sweep = &data["sweep"];
    let list = |name: &str| -> Vec<Value> {
        sweep[name]
            .as_array()
            .unwrap_or_else(|| panic!("{name} is missing"))
            .clone()
    };
    Sweep {
        values: list("values").iter().map(text).collect(),
        routes: list("routes")
            .iter()
            .map(|route| Route {
                method: text(&route["method"]),
                path: text(&route["path"]),
                fields: route["fields"]
                    .as_array()
                    .expect("fields")
                    .iter()
                    .map(text)
                    .collect(),
            })
            .collect(),
        body_ignored: list("body_ignored")
            .iter()
            .map(|pair| (text(&pair[0]), text(&pair[1])))
            .collect(),
    }
}

/// The machine of the sweep: a `PATH` with an opener that is a file, so that the route that opens
/// the config file finds something to launch on any computer, and a launcher that records the
/// command instead of running it. Python replaces `_system_open_command` and `Popen` for the same
/// reason.
fn machine(dir: &Path) -> HostServices {
    let bin = dir.join("bin");
    std::fs::create_dir_all(&bin).expect("a directory for the opener");
    let opener = bin.join("xdg-open");
    std::fs::write(&opener, "#!/bin/sh\n").expect("write the opener");
    std::fs::set_permissions(&opener, std::fs::Permissions::from_mode(0o755)).expect("a mode");
    HostServices {
        env: Arc::new(MapEnv::new([("PATH", &bin.to_string_lossy())])),
        platform: Platform::Linux,
        sys_platform: "linux".to_owned(),
        launcher: Arc::new(RecordingLauncher::new()),
        ..HostServices::system()
    }
}

/// A rig on a config file, which the routes that rotate the token and open the file need.
fn sweep_rig(dir: &Path) -> Rig {
    Rig::on_file(b"").with_services(machine(dir))
}

/// Send one request with a JSON body as text. The clock moves on an hour first, so that no
/// window of the rate limiter holds the request back: Python sweeps with the limiter off.
async fn send(rig: &Rig, method: &str, path: &str, body: &str) -> gap_notify_support::Answer {
    rig.clock.advance(3_601.0);
    rig.request(
        method,
        path,
        &[("content-type", "application/json")],
        Some(body.as_bytes().to_vec()),
    )
    .await
}

/// `TestNoWriteRouteAnswers5xxForAnUnusableNumberOrType::test_the_sweep_has_something_to_sweep`.
#[test]
fn the_sweep_has_something_to_sweep() {
    let sweep = recorded();
    assert!(sweep.routes.len() >= 15, "{} routes", sweep.routes.len());
    let every_field: HashSet<&str> = sweep
        .routes
        .iter()
        .flat_map(|route| route.fields.iter().map(String::as_str))
        .collect();
    for field in ["frontend_countdown", "soundVolume", "bark_device_key"] {
        assert!(every_field.contains(field), "{field}");
    }
}

/// `test_no_5xx_and_no_escaped_exception`: every route, every field it reads, every value. A
/// handler that panics is an escaped exception, and it is a failure of the request that did it.
#[tokio::test]
async fn no_write_route_answers_5xx_for_an_unusable_number_or_type() {
    let sweep = recorded();
    let dir = tempfile::tempdir().expect("a temporary directory");
    let rig = sweep_rig(dir.path());
    let mut failures: Vec<String> = Vec::new();
    let mut requests = 0usize;
    for route in &sweep.routes {
        for field in &route.fields {
            for literal in &sweep.values {
                let body = format!("{{\"{field}\": {literal}}}");
                let shown: String = literal.chars().take(24).collect();
                requests += 1;
                let sent =
                    std::panic::AssertUnwindSafe(send(&rig, &route.method, &route.path, &body))
                        .catch_unwind()
                        .await;
                match sent {
                    Err(_) => failures.push(format!(
                        "{} {} {field}={shown} panicked",
                        route.method, route.path
                    )),
                    Ok(answer) if answer.status >= 500 => failures.push(format!(
                        "{} {} {field}={shown} -> {}",
                        route.method, route.path, answer.status
                    )),
                    Ok(_) => {}
                }
            }
        }
    }
    assert!(requests > 1000, "{requests} requests");
    assert!(
        failures.is_empty(),
        "{} of {requests} requests:\n{}",
        failures.len(),
        failures
            .iter()
            .take(25)
            .cloned()
            .collect::<Vec<_>>()
            .join("\n")
    );
}

/// The routes of the Python app that the Web UI of this branch does not serve. The lease routes
/// belong to the service-web slice (`web_ui_lease.py`), so the sweep gets a 404 or a 405 there
/// until that slice is merged. The replay sends to them already and needs no change then.
const SERVED_BY_ANOTHER_SLICE: [(&str, &str); 2] =
    [("POST", "/api/lease"), ("POST", "/api/lease/release")];

/// The answer of the app to a path that has no route and to a method that a route does not take.
/// A swept route that answers with either text is not served, and then its row in the sweep
/// proves nothing.
#[tokio::test]
async fn every_swept_route_is_served() {
    let sweep = recorded();
    let dir = tempfile::tempdir().expect("a temporary directory");
    let rig = sweep_rig(dir.path());
    let nowhere = send(&rig, "POST", "/api/no-such-route-r797", "{}").await;
    let wrong_method = send(&rig, "POST", "/api/health", "{}").await;
    assert_eq!(nowhere.status, 404);
    assert_eq!(wrong_method.status, 405);
    let mut missing = Vec::new();
    for route in &sweep.routes {
        if SERVED_BY_ANOTHER_SLICE.contains(&(route.method.as_str(), route.path.as_str())) {
            continue;
        }
        let answer = send(&rig, &route.method, &route.path, "{}").await;
        if answer.text == nowhere.text || answer.text == wrong_method.text {
            missing.push(format!("{} {}", route.method, route.path));
        }
    }
    assert!(missing.is_empty(), "not served: {missing:?}");
}

/// `TestTheSweepSkipsOnlyRoutesThatIgnoreTheBody::
/// test_every_route_that_gets_one_field_still_exists_and_ignores_the_body`. Python reads the
/// source of the handler. The port tests the behavior: the route exists and answers the same for
/// no body, a body that is no JSON and every swept value.
#[tokio::test]
async fn a_route_that_gets_one_field_ignores_the_body() {
    let sweep = recorded();
    assert_eq!(sweep.body_ignored.len(), 1, "the list of the Python test");
    let dir = tempfile::tempdir().expect("a temporary directory");
    for (method, path) in &sweep.body_ignored {
        let rig = sweep_rig(dir.path());
        let mut statuses = HashSet::new();
        let mut bodies = vec!["".to_owned(), "{".to_owned()];
        bodies.extend(
            sweep
                .values
                .iter()
                .map(|value| format!("{{\"unread\": {value}}}")),
        );
        for body in &bodies {
            statuses.insert(send(&rig, method, path, body).await.status);
        }
        assert_eq!(statuses, HashSet::from([200]), "{method} {path}");
    }
}

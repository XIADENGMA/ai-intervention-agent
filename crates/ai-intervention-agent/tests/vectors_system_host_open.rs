//! Replays `contract/vectors/system_host_open.json.gz`: the two routes that open the config file,
//! from the request to the command that the launcher gets.
//!
//! The recorder ran the Python routes with stand-ins for `Popen`, for the config manager and for
//! the search for the template. Here the same tree is built, a config handle opens the config file
//! of the case, and a launcher that records the command takes the place of `Popen`. Each answer
//! is compared with what Python gave: the status, the content type, the body, and the commands.

#![cfg(unix)]

#[path = "system_host_support/rig.rs"]
mod rig;
mod system_host_support;

use std::collections::BTreeMap;

use ai_intervention_agent::web::system_host::editor::OPEN_WITH_VARIABLE;
use ai_intervention_agent::web::system_host::{LaunchError, RecordingLauncher};
use aiia_contract::vectors::{self, Replay};
use rig::{Rig, Setup};
use serde_json::{Value, json};
use system_host_support::{Tree, list, text};

const OPEN: &str = "/api/system/open-config-file";
const INFO: &str = "/api/system/open-config-file/info";

/// `value` with the directory of the tree written as `<root>` in every string and every key.
fn blur(tree: &Tree, value: &Value) -> Value {
    match value {
        Value::String(text) => Value::String(tree.blur(text)),
        Value::Array(items) => Value::Array(items.iter().map(|item| blur(tree, item)).collect()),
        Value::Object(map) => Value::Object(
            map.iter()
                .map(|(key, item)| (tree.blur(key), blur(tree, item)))
                .collect(),
        ),
        other => other.clone(),
    }
}

/// An app for one machine and one setup of the vector. `failure` is how the launcher fails.
fn build_rig(data: &Value, machine: &str, setup: &str, failure: Option<&str>) -> Rig {
    let machine = &data["machines"][machine];
    let setup = &data["setups"][setup];
    let mut extra_env = Vec::new();
    if let Some(editor) = machine["open_with"].as_str() {
        extra_env.push((OPEN_WITH_VARIABLE, editor.to_owned()));
    }
    if let Some(comspec) = machine["comspec"].as_str() {
        extra_env.push(("COMSPEC", comspec.to_owned()));
    }
    let launcher = match failure {
        None => RecordingLauncher::new(),
        Some("not_found") => RecordingLauncher::failing(LaunchError::NotFound("gone".to_owned())),
        Some(_) => RecordingLauncher::failing(LaunchError::Failed("refused".to_owned())),
    };
    let config_file = setup["config"].as_str();
    let rig = Setup {
        config_file,
        template: setup["template"].as_str(),
        path: text(&machine["path"], "path").to_owned(),
        extra_env,
        sys_platform: text(&machine["platform"], "platform"),
        launcher,
        tree: Some(data["tree"].clone()),
        ..Setup::default()
    }
    .build();
    // Python was told a config file that the tree may not hold. Opening the handle makes the file,
    // so a file that the tree does not list goes again.
    if let Some(file) = config_file {
        let listed =
            data["tree"]["files"].get(file).is_some() || data["tree"]["links"].get(file).is_some();
        if !listed {
            let _ = std::fs::remove_file(rig.tree.path(file));
        }
    }
    rig
}

/// One request of the vector, answered by the app.
async fn answer(rig: &Rig, request: &Value) -> Value {
    // The open route allows 20 requests a minute. Every case starts in an empty window.
    rig.clock.advance(61.0);
    let method = text(&request["method"], "method");
    let target = if method == "GET" { INFO } else { OPEN };
    let mut headers = Vec::new();
    if let Some(kind) = request["type"].as_str() {
        headers.push(("content-type", kind));
    }
    let before = rig.launcher.calls().len();
    let reply = rig
        .send(
            method,
            target,
            "127.0.0.1",
            &headers,
            request["body"].as_str().unwrap_or(""),
        )
        .await;
    let content_type = reply
        .headers
        .get("content-type")
        .and_then(|value| value.to_str().ok())
        .unwrap_or("")
        .to_owned();
    let body = if content_type.starts_with("application/json") {
        reply.json()
    } else {
        Value::String(reply.body.clone())
    };
    let launched: Vec<Value> = rig.launcher.calls()[before..]
        .iter()
        .map(|command| json!(command))
        .collect();
    json!({
        "status": reply.status,
        "type": content_type,
        "body": blur(&rig.tree, &body),
        "launched": blur(&rig.tree, &Value::Array(launched)),
    })
}

#[tokio::test]
async fn the_open_routes_match_python() {
    let data = vectors::load("system_host_open").expect("load vectors");
    // The app is the same for every case of one machine, one setup and one launcher, so the
    // cases share it.
    let mut groups: BTreeMap<(String, String, Option<String>), Vec<&Value>> = BTreeMap::new();
    for case in list(&data["cases"], "cases") {
        let input = &case["in"];
        let key = (
            text(&input["machine"], "machine").to_owned(),
            text(&input["setup"], "setup").to_owned(),
            input["failure"].as_str().map(str::to_owned),
        );
        groups.entry(key).or_default().push(case);
    }
    let mut replay = Replay::new();
    let mut skipped = 0;
    for ((machine, setup, failure), cases) in groups {
        let rig = build_rig(&data, &machine, &setup, failure.as_deref());
        // The superuser opens a locked directory, and then the case cannot happen here.
        if setup == "locked" && !rig.tree.locks_hold() {
            skipped += cases.len();
            continue;
        }
        for case in cases {
            let got = answer(&rig, &case["in"]["request"]).await;
            replay.check("open-config-file", &case["in"], &got, &case["out"]);
        }
    }
    println!("{skipped} cases skipped");
    replay.finish("system_host_open");
}

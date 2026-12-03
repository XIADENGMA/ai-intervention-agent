//! Replays `contract/vectors/routes_body_shapes.json`, recorded from nine routes of the Python
//! Web UI.
//!
//! The recorder sends twelve bodies that are no JSON object to every route that reads a body.
//! Five routes need an object and answer 400. Four routes take an optional body and read such a
//! body as no body. The replay sends the same bytes to the whole Rust router, on a real config
//! file, and compares status, media type, text and whether any setting changed.
//!
//! The three sets leave the config as they found it, so each test starts on a new rig.

#![cfg(unix)]

#[path = "system_host_support/rig.rs"]
mod rig;
mod routes_support;
mod system_host_support;

use aiia_contract::vectors::{self, Replay};
use rig::{Rig, Setup};
use routes_support::{body_of, post};
use serde_json::{Value, json};
use system_host_support::{list, text};

/// The recorder turns the notification switch off, so the self-test route sends nothing.
const CONFIG_TEXT: &str = "[notification]\nenabled = false\n";

const CONFIG: &str = "config/config.toml";

/// Longer than one minute, so that no rate limit holds back the next request.
const WINDOW: f64 = 61.0;

fn rig() -> Rig {
    Setup {
        config_text: CONFIG_TEXT.to_owned(),
        ..Setup::default()
    }
    .build()
}

/// One request, and the answer in the form of the recorder.
async fn call(
    rig: &Rig,
    route: &str,
    content_type: Option<&str>,
    accept_language: Option<&str>,
    body: Vec<u8>,
) -> Value {
    let before = rig.state.config.snapshot();
    let answer = post(&rig.app, route, content_type, accept_language, body).await;
    rig.clock.advance(WINDOW);
    let config_path = rig.tree.path(CONFIG).to_string_lossy().into_owned();
    json!({
        "status": answer.status,
        "type": answer.kind,
        "text": answer.text.replace(&config_path, "<config>"),
        "changed": *rig.state.config.snapshot() != *before,
    })
}

fn shape<'a>(data: &'a Value, name: &str) -> &'a Value {
    list(&data["shapes"], "shapes")
        .iter()
        .find(|shape| shape["name"] == name)
        .unwrap_or_else(|| panic!("no body shape named {name}"))
}

#[tokio::test]
async fn each_route_answers_a_body_that_is_no_object_as_python_does() {
    let data = vectors::load("routes_body_shapes").expect("load vectors");
    let rig = rig();
    let mut replay = Replay::new();
    for case in list(&data["calls"], "calls") {
        let input = &case["in"];
        let body = shape(&data, text(&input["shape"], "shape"));
        let got = call(
            &rig,
            text(&input["route"], "route"),
            body["content_type"].as_str(),
            None,
            body_of(body),
        )
        .await;
        replay.check("a body that is no object", input, &got, &case["out"]);
    }
    replay.finish("routes_body_shapes calls");
}

#[tokio::test]
async fn a_refused_body_never_touches_the_language_as_python_shows() {
    let data = vectors::load("routes_body_shapes").expect("load vectors");
    let rig = rig();
    let mut replay = Replay::new();
    for case in list(&data["sequence"], "sequence") {
        let input = &case["in"];
        let mut got = call(
            &rig,
            "/api/update-language",
            input["content_type"].as_str(),
            input["accept_language"].as_str(),
            body_of(input),
        )
        .await;
        let language = rig.state.config.snapshot().web_ui.language.clone();
        got.as_object_mut()
            .expect("an object")
            .insert("language".to_owned(), json!(language));
        replay.check("the language route in a row", input, &got, &case["out"]);
    }
    replay.finish("routes_body_shapes sequence");
}

#[tokio::test]
async fn an_object_body_still_reaches_the_routes_that_read_one_as_python_shows() {
    let data = vectors::load("routes_body_shapes").expect("load vectors");
    let rig = rig();
    let mut replay = Replay::new();
    for case in list(&data["objects"], "objects") {
        let input = &case["in"];
        let got = call(
            &rig,
            text(&input["route"], "route"),
            Some("application/json"),
            None,
            input["body"].to_string().into_bytes(),
        )
        .await;
        replay.check("an object body", input, &got, &case["out"]);
    }
    replay.finish("routes_body_shapes objects");
}

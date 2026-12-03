//! Replays `contract/vectors/notify_send_new_tasks.json.gz`, recorded from the route
//! `POST /api/notify-new-tasks` of the Python Web UI.
//!
//! Python ran the route with a recorder in place of the notification manager. `route` replays
//! what the route decides and answers, with the manager played by the case. `raw` runs the whole
//! route in process for bodies that are turned away before the manager is asked. `huge` checks
//! the push for a count that no 64-bit integer holds.

mod notify_send_rig;

use std::sync::Arc;

use ai_intervention_agent::config::NotificationConfig;
use ai_intervention_agent::i18n::detect_request_lang;
use ai_intervention_agent::notify::manager::NotificationRequest;
use ai_intervention_agent::web::routes::notify::new_tasks::{
    NewTasks, Plan, answer, plan, skipped,
};
use aiia_contract::vectors::{self, Replay};
use base64::Engine as _;
use base64::engine::general_purpose::STANDARD as B64;
use notify_send_rig::{Rig, cases, config_with, digest};
use serde_json::{Value, json};

const PATH: &str = "/api/notify-new-tasks";

/// The arguments that Python passes to `send_notification`, in sorted order. The Rust request
/// has one more field, `skip_unavailable`, which stays at its default.
const ARGUMENTS: [&str; 6] = [
    "message", "metadata", "priority", "title", "trigger", "types",
];

/// The settings that the manager of a case holds. What the case leaves out is what the recorder
/// started from.
fn settings_of(state: &Value) -> Arc<NotificationConfig> {
    Arc::new(NotificationConfig {
        enabled: state
            .get("enabled")
            .and_then(Value::as_bool)
            .unwrap_or(true),
        bark_enabled: state
            .get("bark_enabled")
            .and_then(Value::as_bool)
            .unwrap_or(true),
        bark_device_key: state
            .get("bark_device_key")
            .and_then(Value::as_str)
            .unwrap_or("key")
            .to_owned(),
        ..NotificationConfig::default()
    })
}

/// The id that the manager of a case hands back. `null` is the manager sending nothing.
fn event_id_of(state: &Value) -> &str {
    match state.get("event_id") {
        None => "evt-1",
        Some(Value::String(id)) => id,
        Some(_) => "",
    }
}

fn request_value(request: &NotificationRequest) -> Value {
    assert!(
        !request.skip_unavailable,
        "Python passes no such argument to the manager"
    );
    let channels = request.types.as_ref().expect("the push names its channel");
    json!({
        "arguments": ARGUMENTS,
        "title": request.title,
        "message": request.message,
        "trigger": request.trigger.as_str(),
        "types": channels.iter().map(|kind| kind.as_str()).collect::<Vec<_>>(),
        "metadata": request.metadata,
        "priority": request.priority.as_str(),
    })
}

#[tokio::test]
async fn the_route_decides_and_answers_as_python_does() {
    let data = vectors::load("notify_send_new_tasks").expect("load vectors");
    let mut replay = Replay::new();
    for case in cases(&data, "route") {
        let input = &case["in"];
        let lang = detect_request_lang(input["headers"]["Accept-Language"].as_str(), "auto");
        let body = input["body"].as_object().expect("an object body");
        let state = &input["manager"];
        let mut refreshes = 0;
        let (sent, response) = match plan(body, || {
            refreshes += 1;
            settings_of(state)
        }) {
            Plan::Skip(key) => (None, skipped(key, lang)),
            Plan::Send(request) => (
                Some(request_value(&request)),
                answer(event_id_of(state), lang),
            ),
        };
        let mut got = digest(response).await;
        let fields = got.as_object_mut().expect("an object");
        fields.insert("refreshes".to_owned(), json!(refreshes));
        fields.insert("sent".to_owned(), Value::Array(sent.into_iter().collect()));
        replay.check("new-tasks route", input, &got, &case["out"]);
    }
    replay.finish("notify_send_new_tasks route");
}

#[tokio::test]
async fn a_body_that_is_not_an_object_is_turned_away_as_python_turns_it_away() {
    let data = vectors::load("notify_send_new_tasks").expect("load vectors");
    let mut replay = Replay::new();
    for case in cases(&data, "raw") {
        let input = &case["in"];
        let bytes = B64
            .decode(input["raw_b64"].as_str().expect("raw bytes"))
            .expect("base64");
        let rig = Rig::new(config_with(&Value::Null));
        let got = rig.post(PATH, input, bytes).await;
        replay.check("new-tasks raw", input, &got, &case["out"]);
    }
    replay.finish("notify_send_new_tasks raw");
}

#[test]
fn a_count_that_no_64_bit_integer_holds_is_printed_with_all_its_digits() {
    let data = vectors::load("notify_send_new_tasks").expect("load vectors");
    let mut replay = Replay::new();
    for case in cases(&data, "huge") {
        let input = &case["in"];
        let tasks = NewTasks::from_body(input["body"].as_object().expect("an object body"));
        let got = if tasks.is_empty() {
            json!({"sent": false, "message": null, "count_text": null})
        } else {
            json!({"sent": true, "message": tasks.message(), "count_text": tasks.count.text()})
        };
        replay.check("new-tasks huge", input, &got, &case["out"]);
    }
    replay.finish("notify_send_new_tasks huge");
}

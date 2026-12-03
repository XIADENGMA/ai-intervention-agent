//! Replays `contract/vectors/notify_send_test_bark.json.gz`, recorded from the route
//! `POST /api/test-bark` of the Python Web UI.
//!
//! `stub` checks what the route builds and answers, step by step, without a send. The other sets
//! run the whole route in process: `raw` for the bodies that are turned away, `wire` for a push
//! to a fake Bark server and `slow` for the cases that take seconds. The fake server logs each
//! request and answers as the case scripts it, so that nothing reaches the internet.

mod notify_send_rig;

use std::time::{Duration, Instant};

use ai_intervention_agent::config::NotificationConfig;
use ai_intervention_agent::i18n::detect_request_lang;
use ai_intervention_agent::notify::models::NotificationEvent;
use ai_intervention_agent::web::routes::notify::bark_test::{answer, provider_config, test_event};
use ai_intervention_agent::web::routes::notify::base_url::resolve_external_base_url;
use aiia_contract::fake_bark::{FakeBark, Reply, closed_port_url};
use aiia_contract::vectors::{self, Replay};
use base64::Engine as _;
use base64::engine::general_purpose::STANDARD as B64;
use futures_util::stream::{self, StreamExt};
use notify_send_rig::{FIXED_NOW, Rig, cases, config_with, digest};
use serde_json::{Map, Value, json};

const PATH: &str = "/api/test-bark";

/// The keys of the settings object of the route, in the order Python sets them.
const CONFIG_KEYS: [&str; 17] = [
    "bark_enabled",
    "bark_url",
    "bark_device_key",
    "bark_icon",
    "bark_action",
    "bark_url_template",
    "bark_level",
    "bark_volume",
    "bark_sound",
    "bark_call",
    "bark_group",
    "bark_is_archive",
    "bark_ttl",
    "bark_subtitle",
    "bark_image",
    "bark_markdown",
    "bark_retract",
];

fn config_value(config: &NotificationConfig) -> Value {
    let mut all = serde_json::to_value(config).expect("the settings serialize");
    let all = all.as_object_mut().expect("an object");
    let mut kept = Map::new();
    for key in CONFIG_KEYS {
        kept.insert(key.to_owned(), all.remove(key).expect("a known setting"));
    }
    Value::Object(kept)
}

fn event_value(event: &NotificationEvent) -> Value {
    json!({
        "id": event.id,
        "title": event.title,
        "message": event.message,
        "trigger": event.trigger.as_str(),
        "types": event.types.iter().map(|kind| kind.as_str()).collect::<Vec<_>>(),
        "metadata": event.metadata,
    })
}

#[tokio::test]
async fn the_route_builds_and_answers_as_python_does() {
    let data = vectors::load("notify_send_test_bark").expect("load vectors");
    let mut replay = Replay::new();
    for case in cases(&data, "stub") {
        let input = &case["in"];
        let body = input["body"].as_object().expect("an object body");
        let lang = detect_request_lang(input["headers"]["Accept-Language"].as_str(), "auto");
        let (config, event, response) = match provider_config(body) {
            Err(refusal) => (Value::Null, Value::Null, refusal.response(lang)),
            Ok(config) => {
                let base_url = resolve_external_base_url(&config_with(&input["settings"]));
                let mut event = test_event(&base_url, lang, FIXED_NOW);
                let before = event_value(&event);
                for (key, value) in input["stub"]["metadata"].as_object().expect("metadata") {
                    event.metadata.insert(key.clone(), value.clone());
                }
                let sent = input["stub"]["sent"].as_bool().expect("sent");
                (
                    config_value(&config),
                    before,
                    answer(sent, &event.metadata, lang),
                )
            }
        };
        let mut got = digest(response).await;
        let got = got.as_object_mut().expect("an object");
        let mut ordered = Map::new();
        ordered.insert("config".to_owned(), config);
        ordered.insert("event".to_owned(), event);
        ordered.append(got);
        replay.check(
            "test-bark stub",
            input,
            &Value::Object(ordered),
            &null_text_is_empty(&case["out"]),
        );
    }
    replay.finish("notify_send_test_bark stub");
}

/// Python keeps `None` in the settings object when the body says `null` for the address, the
/// icon or the action. The Rust settings hold text, and the provider reads `None` and an empty
/// text alike, which the `wire` set shows for each of the three.
fn null_text_is_empty(out: &Value) -> Value {
    let mut out = out.clone();
    if let Some(config) = out["config"].as_object_mut() {
        for key in ["bark_url", "bark_icon", "bark_action"] {
            if config[key].is_null() {
                config.insert(key.to_owned(), Value::from(""));
            }
        }
    }
    out
}

fn replace_all(text: &str, pairs: &[(String, String)]) -> String {
    pairs
        .iter()
        .fold(text.to_owned(), |text, (from, to)| text.replace(from, to))
}

fn map_strings(value: &Value, pairs: &[(String, String)]) -> Value {
    match value {
        Value::String(text) => Value::String(replace_all(text, pairs)),
        Value::Array(items) => {
            Value::Array(items.iter().map(|item| map_strings(item, pairs)).collect())
        }
        Value::Object(fields) => Value::Object(
            fields
                .iter()
                .map(|(key, item)| (key.clone(), map_strings(item, pairs)))
                .collect(),
        ),
        other => other.clone(),
    }
}

struct Finished {
    got: Value,
    elapsed: Duration,
}

/// Run one case of `raw`, `wire` or `slow` against a fake Bark server of its own.
async fn run_case(case: &Value) -> Finished {
    let replies: Vec<Reply> = serde_json::from_value(case["replies"].clone()).unwrap_or_default();
    let server = FakeBark::start(replies).expect("a fake Bark server");
    let marks = [
        ("@BASE@".to_owned(), server.base_url()),
        ("@PORT@".to_owned(), server.port().to_string()),
        (
            "@DEAD@".to_owned(),
            closed_port_url().expect("a closed port"),
        ),
    ];
    let back = [
        (server.base_url(), "@BASE@".to_owned()),
        (server.host_port(), "@HOSTPORT@".to_owned()),
    ];
    let body = match case["raw_b64"].as_str() {
        Some(encoded) => B64.decode(encoded).expect("base64"),
        None => map_strings(&case["body"], &marks).to_string().into_bytes(),
    };
    let mut config = config_with(&case["settings"]);
    if let Some(seconds) = case["process_timeout"].as_i64() {
        config.notification.bark_timeout = seconds;
    }
    let rig = Rig::new(config);
    let started = Instant::now();
    let mut answer = rig.post(PATH, case, body).await;
    let elapsed = started.elapsed();
    let log: Vec<Value> = server.seen().iter().map(|seen| seen.to_value()).collect();
    let mut got = Map::new();
    got.append(answer.as_object_mut().expect("an object"));
    got.insert(
        "requests".to_owned(),
        map_strings(&Value::Array(log), &back),
    );
    Finished {
        got: Value::Object(got),
        elapsed,
    }
}

/// What Python recorded, without the part that only a timer can show.
fn wanted(out: &Value) -> Value {
    let mut out = out.clone();
    out.as_object_mut()
        .expect("an object")
        .remove("retry_sleeps");
    out
}

fn check_timing(replay: &mut Replay, case: &Value, done: &Finished) {
    let elapsed = done.elapsed.as_secs_f64();
    if let Some([low, high]) = case["in"]["elapsed"].as_array().map(Vec::as_slice) {
        let (low, high) = (low.as_f64().expect("low"), high.as_f64().expect("high"));
        replay.check(
            "test-bark time taken",
            &json!({"name": case["in"]["name"], "elapsed": elapsed, "between": [low, high]}),
            &json!(elapsed >= low && elapsed <= high),
            &json!(true),
        );
    }
    if let Some(sleeps) = case["out"]["retry_sleeps"].as_array() {
        // A refused connection is tried again after the waits that Python slept, and the
        // refusal itself costs no time.
        let waited: f64 = sleeps.iter().filter_map(Value::as_f64).sum();
        replay.check(
            "test-bark retry waits",
            &json!({"name": case["in"]["name"], "waited": waited, "elapsed": elapsed}),
            &json!(elapsed >= waited - 0.05 && elapsed <= waited + 1.5),
            &json!(true),
        );
    }
}

async fn replay_set(name: &str, parallel: usize) {
    let data = vectors::load("notify_send_test_bark").expect("load vectors");
    let all = cases(&data, name);
    let mut finished: Vec<(usize, Finished)> = stream::iter(all.iter().enumerate())
        .map(|(index, case)| async move { (index, run_case(&case["in"]).await) })
        .buffer_unordered(parallel)
        .collect()
        .await;
    finished.sort_by_key(|(index, _)| *index);
    let mut replay = Replay::new();
    for (index, done) in &finished {
        let case = &all[*index];
        replay.check(
            &format!("test-bark {name}"),
            &case["in"],
            &done.got,
            &wanted(&case["out"]),
        );
        check_timing(&mut replay, case, done);
    }
    replay.finish(&format!("notify_send_test_bark {name}"));
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn a_body_that_is_not_an_object_is_turned_away_as_python_turns_it_away() {
    replay_set("raw", 8).await;
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn the_push_reaches_the_server_as_python_sends_it() {
    replay_set("wire", 8).await;
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn a_refused_connection_is_tried_again_and_then_answered_as_python_answers() {
    replay_one("connection refused").await;
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn a_server_that_does_not_answer_gets_the_timeout_of_the_route() {
    replay_one("no answer within the timeout").await;
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn the_timeout_in_the_saved_settings_is_not_read() {
    replay_one("saved timeout is not read").await;
}

async fn replay_one(name: &str) {
    let data = vectors::load("notify_send_test_bark").expect("load vectors");
    let case = cases(&data, "slow")
        .iter()
        .find(|case| case["in"]["name"] == name)
        .unwrap_or_else(|| panic!("no slow case named {name}"));
    let done = run_case(&case["in"]).await;
    let mut replay = Replay::new();
    replay.check(
        &format!("test-bark {name}"),
        &case["in"],
        &done.got,
        &wanted(&case["out"]),
    );
    check_timing(&mut replay, case, &done);
    replay.finish(&format!("notify_send_test_bark {name}"));
}

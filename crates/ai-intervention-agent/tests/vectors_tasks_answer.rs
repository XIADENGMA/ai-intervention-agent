//! Replays `contract/vectors/tasks_answer.json`, recorded from `_task_answer.py`.
//!
//! Flask sorts the keys of a JSON body, so both sides are compared with sorted keys.

use std::sync::Arc;

use ai_intervention_agent::clock::ManualClock;
use ai_intervention_agent::tasks::answer::{
    ANSWER_FIELDS, IMAGE_FIELD_PREFIX, INVALID_BODY_MESSAGE_KEY, NO_ANSWER_STATUS, no_answer_body,
    refused_answer, request_holds_an_answer,
};
use ai_intervention_agent::tasks::{NewTask, TaskQueue};
use aiia_contract::vectors::{self, Replay};
use serde_json::{Value, json};

/// The recorder replaces catalog texts with `<key>`.
fn catalog_text(key: &str) -> String {
    format!("<{key}>")
}

fn sorted_keys(value: &Value) -> Value {
    match value {
        Value::Object(map) => {
            let mut entries: Vec<(&String, &Value)> = map.iter().collect();
            entries.sort_by(|left, right| left.0.cmp(right.0));
            Value::Object(
                entries
                    .into_iter()
                    .map(|(key, value)| (key.clone(), sorted_keys(value)))
                    .collect(),
            )
        }
        Value::Array(items) => Value::Array(items.iter().map(sorted_keys).collect()),
        other => other.clone(),
    }
}

fn names(value: &Value) -> Vec<&str> {
    value
        .as_array()
        .expect("a list of names")
        .iter()
        .map(|name| name.as_str().expect("a name"))
        .collect()
}

#[test]
fn refusals_match_python() {
    let data = vectors::load("tasks_answer").expect("load vectors");
    let queue = TaskQueue::new(10, None, Arc::new(ManualClock::new(1_767_225_600.0)));
    queue
        .add_task(NewTask::new("present", "a question"))
        .expect("add the task that is still there");

    let mut replay = Replay::new();
    for case in data["refused"].as_array().expect("refused") {
        let refusal = refused_answer(&queue, case["task_id"].as_str().expect("task_id"));
        let message = refusal.message_key().map(catalog_text).unwrap_or_default();
        let got = json!([refusal.status(), sorted_keys(&refusal.body(&message))]);
        replay.check("refused_answer", &case["task_id"], &got, &case["out"]);
    }
    replay.finish("tasks_answer refused");
}

#[test]
fn answer_detection_matches_python() {
    let data = vectors::load("tasks_answer").expect("load vectors");
    let mut replay = Replay::new();
    for case in data["holds_answer"].as_array().expect("holds_answer") {
        let got = json!(request_holds_an_answer(
            names(&case["files"]),
            names(&case["form"])
        ));
        replay.check("request_holds_an_answer", case, &got, &case["out"]);
    }
    replay.finish("tasks_answer holds_answer");
}

#[test]
fn the_no_answer_response_matches_python() {
    let data = vectors::load("tasks_answer").expect("load vectors");
    let body = no_answer_body(&catalog_text(INVALID_BODY_MESSAGE_KEY));
    let got = json!([NO_ANSWER_STATUS, sorted_keys(&body)]);
    let mut replay = Replay::new();
    for case in data["no_answer"].as_array().expect("no_answer") {
        replay.check("no_answer_response", &case["task_id"], &got, &case["out"]);
    }
    replay.finish("tasks_answer no_answer");
}

#[test]
fn constants_match_python() {
    let data = vectors::load("tasks_answer").expect("load vectors");
    assert_eq!(
        json!(ANSWER_FIELDS),
        data["constants"]["answer_fields"],
        "the fields that make up an answer"
    );
    assert_eq!(
        json!(IMAGE_FIELD_PREFIX),
        data["constants"]["image_prefix"],
        "the prefix of an image upload field"
    );
}

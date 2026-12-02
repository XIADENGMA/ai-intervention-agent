//! Replays `contract/vectors/tasks_schemas.json`, recorded from `sse_event_schemas.py`.

use ai_intervention_agent::tasks::schemas::{
    EVENT_SCHEMAS, get_known_event_types, get_schema, validate_payload,
};
use aiia_contract::vectors::{self, Replay};
use serde_json::{Value, json};

#[test]
fn registry_matches_python() {
    let data = vectors::load("tasks_schemas").expect("load vectors");
    let mut replay = Replay::new();

    let registry: Vec<Value> = EVENT_SCHEMAS
        .iter()
        .map(|schema| {
            json!({
                "name": schema.name,
                "required": schema.required_fields,
                "optional": schema.optional_fields,
                "description": schema.description,
                "emitted_by": schema.emitted_by,
            })
        })
        .collect();
    replay.check(
        "registry",
        &Value::Null,
        &Value::Array(registry),
        &data["registry"],
    );
    replay.check(
        "known event types",
        &Value::Null,
        &json!(get_known_event_types()),
        &data["known"],
    );
    for case in data["lookups"].as_array().expect("lookups") {
        let name = case["name"].as_str().expect("name");
        let got = json!({"name": name, "found": get_schema(name).is_some()});
        replay.check("lookup", &case["name"], &got, case);
    }
    replay.finish("tasks_schemas registry");
}

#[test]
fn validation_messages_match_python() {
    let data = vectors::load("tasks_schemas").expect("load vectors");
    let mut replay = Replay::new();
    for case in data["validate"].as_array().expect("validate") {
        let event_type = case["event_type"].as_str().expect("event_type");
        let payload = &case["payload"];
        let got = json!(validate_payload(event_type, Some(payload)));
        replay.check("validate_payload", case, &got, &case["out"]);
    }
    replay.finish("tasks_schemas validate");
}

#[test]
fn a_missing_payload_is_reported_like_none() {
    let with_null = validate_payload("task_changed", Some(&Value::Null));
    let without = validate_payload("task_changed", None);
    assert_eq!(with_null, without);
    assert_eq!(
        without,
        ["event_type 'task_changed' requires payload dict, got None"]
    );
}

//! Replays `contract/vectors/sse_format.json`, recorded from `web_ui_routes/task.py`: the payloads
//! that the bus writes by hand, the serializer of event data, the byte limit and the schema mode.

use ai_intervention_agent::config::pyrepr::py_truthy;
use ai_intervention_agent::web::sse::SchemaMode;
use ai_intervention_agent::web::sse::format::{
    gap_warning_payload, heartbeat_payload, oversize_drop_payload, serialize_payload,
    utf8_exceeds_limit,
};
use aiia_contract::vectors::{self, Replay};
use serde_json::{Value, json};

/// A number of the file. `{"float": "nan"}` stands for a value that JSON cannot carry.
fn number(value: &Value) -> f64 {
    match value {
        Value::Object(map) => map["float"]
            .as_str()
            .and_then(|text| text.parse().ok())
            .expect("a float name"),
        other => other.as_f64().expect("a number"),
    }
}

fn load() -> Value {
    vectors::load("sse_format").expect("load vectors")
}

#[test]
fn heartbeat_payloads_match_python() {
    let data = load();
    let mut replay = Replay::new();
    for case in data["heartbeat"].as_array().expect("heartbeat") {
        let got = json!(heartbeat_payload(number(&case["now"])));
        replay.check("heartbeat", &case["now"], &got, &case["out"]);
    }
    replay.finish("sse_format heartbeat");
}

#[test]
fn gap_warning_payloads_match_python() {
    let data = load();
    let mut replay = Replay::new();
    for case in data["gap_warning"].as_array().expect("gap_warning") {
        let after_id = case["after_id"].as_i64().expect("after_id");
        replay.check(
            "gap warning",
            &case["after_id"],
            &json!(gap_warning_payload(after_id)),
            &case["out"],
        );
    }
    replay.finish("sse_format gap_warning");
}

#[test]
fn oversize_drop_payloads_match_python() {
    let data = load();
    let mut replay = Replay::new();
    for case in data["oversize_drop"].as_array().expect("oversize_drop") {
        let size = usize::try_from(case["size"].as_u64().expect("size")).expect("size fits");
        let limit = usize::try_from(case["limit"].as_u64().expect("limit")).expect("limit fits");
        let got = json!(oversize_drop_payload(
            case["name"].as_str().expect("name"),
            size,
            limit
        ));
        replay.check("oversize drop", case, &got, &case["out"]);
    }
    replay.finish("sse_format oversize_drop");
}

#[test]
fn serialized_payloads_match_python() {
    let data = load();
    let mut replay = Replay::new();
    for case in data["serialize"].as_array().expect("serialize") {
        let input = &case["data"];
        replay.check(
            "serialize",
            input,
            &json!(serialize_payload(input)),
            &case["text"],
        );
        // A payload that Python calls false is the one that comes out as `{}`.
        replay.check("falsy", input, &json!(!py_truthy(input)), &case["falsy"]);
    }
    replay.finish("sse_format serialize");
}

#[test]
fn the_byte_limit_matches_python() {
    let data = load();
    let mut replay = Replay::new();
    for case in data["exceeds"].as_array().expect("exceeds") {
        let limit = usize::try_from(case["limit"].as_u64().expect("limit")).expect("limit fits");
        let (exceeds, count) = utf8_exceeds_limit(case["text"].as_str().expect("text"), limit);
        replay.check("exceeds", case, &json!([exceeds, count]), &case["out"]);
    }
    replay.finish("sse_format exceeds");
}

#[test]
fn the_schema_mode_matches_python() {
    let data = load();
    let mut replay = Replay::new();
    for case in data["mode"].as_array().expect("mode") {
        let raw = case["env"].as_str().unwrap_or("");
        replay.check(
            "mode",
            &case["env"],
            &json!(SchemaMode::parse(raw).as_str()),
            &case["mode"],
        );
        replay.check(
            "warns",
            &case["env"],
            &json!(SchemaMode::is_unknown(raw)),
            &case["warns"],
        );
    }
    replay.finish("sse_format mode");
}

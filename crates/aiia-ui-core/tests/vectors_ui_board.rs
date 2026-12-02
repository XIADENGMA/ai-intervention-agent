//! Replays the traces that `tools/golden/js/ui_board.mjs` recorded from the old page: the list of
//! tasks, the countdowns, the notices and the lock of a task switch. Every step of a trace is one
//! call of the page. The machine must answer with the same effects, in the same order, and must
//! hold the same state afterwards.

use std::collections::BTreeMap;

use aiia_contract::vectors::{self, Replay};
use aiia_ui_core::board::{Board, BoardConfig, Effect, Input};
use serde_json::{Map, Number, Value, json};

/// The same value with every object key in sorted order, and every whole number written as an
/// integer. JavaScript has one kind of number and `serde_json` has two. A negative zero is zero.
fn canonical(value: &Value) -> Value {
    match value {
        Value::Object(map) => {
            let ordered: BTreeMap<&String, Value> =
                map.iter().map(|(k, v)| (k, canonical(v))).collect();
            let mut out = Map::new();
            for (key, inner) in ordered {
                out.insert(key.clone(), inner);
            }
            Value::Object(out)
        }
        Value::Array(items) => Value::Array(items.iter().map(canonical).collect()),
        Value::Number(number) => match number.as_f64() {
            Some(float) if float.fract() == 0.0 && float.abs() < 9_007_199_254_740_992.0 => {
                Value::Number(Number::from(float as i64))
            }
            _ => value.clone(),
        },
        other => other.clone(),
    }
}

/// The page state as a flat map with dotted keys, as the recorder writes it.
fn flatten(value: &Value, prefix: &str, out: &mut BTreeMap<String, Value>) {
    if let Value::Object(map) = value {
        for (key, inner) in map {
            if inner.is_object() {
                flatten(inner, &format!("{prefix}{key}."), out);
            } else {
                out.insert(format!("{prefix}{key}"), canonical(inner));
            }
        }
    }
}

fn flat_state(board: &Board) -> Value {
    let mut out = BTreeMap::new();
    let state = serde_json::to_value(board.state()).expect("the state is plain data");
    flatten(&state, "", &mut out);
    Value::Object(out.into_iter().collect())
}

fn effects_as_recorded(effects: &[Effect]) -> Value {
    let rendered: Vec<Value> = effects
        .iter()
        .map(|effect| serde_json::to_value(effect).expect("an effect is plain data"))
        .collect();
    canonical(&Value::Array(rendered))
}

fn replay_file(name: &str) {
    let vectors = vectors::load(name).expect("the vectors are recorded");
    let mut replay = Replay::new();
    let mut steps_seen = 0usize;
    for world in vectors["worlds"].as_array().expect("worlds") {
        let label = world["name"].as_str().expect("a world name").to_owned();
        let trace = &world["trace"];
        let config: BoardConfig =
            serde_json::from_value(trace["config"].clone()).expect("a page configuration");
        let mut board = Board::new(config);
        let mut expected: BTreeMap<String, Value> = BTreeMap::new();
        // The recorder writes the state as flat keys already.
        for (key, value) in trace["initial"].as_object().expect("the first state") {
            expected.insert(key.clone(), canonical(value));
        }
        let as_value = |map: &BTreeMap<String, Value>| -> Value {
            Value::Object(map.iter().map(|(k, v)| (k.clone(), v.clone())).collect())
        };
        replay.check(
            &format!("{label}: state before the first call"),
            &json!(null),
            &flat_state(&board),
            &as_value(&expected),
        );
        for (index, step) in trace["steps"].as_array().expect("steps").iter().enumerate() {
            steps_seen += 1;
            let at = step["at"].as_i64().expect("the time of the call");
            let input: Input =
                serde_json::from_value(step["input"].clone()).unwrap_or_else(|error| {
                    panic!("{label} step {index}: input {}: {error}", step["input"])
                });
            let effects = board.handle(at, input);
            let context = json!({"world": label, "step": index, "at": at, "input": step["input"]});
            replay.check(
                &format!("{label}: effects of step {index}"),
                &context,
                &effects_as_recorded(&effects),
                &canonical(&step["effects"]),
            );
            for (key, value) in step["state"].as_object().expect("state changes") {
                expected.insert(key.clone(), canonical(value));
            }
            for key in step["gone"].as_array().expect("keys that went away") {
                expected.remove(key.as_str().expect("a key"));
            }
            replay.check(
                &format!("{label}: state after step {index}"),
                &context,
                &flat_state(&board),
                &as_value(&expected),
            );
        }
    }
    assert!(steps_seen > 0, "{name} holds no steps");
    replay.finish(name);
}

#[test]
fn scripted_worlds_match_the_old_page() {
    replay_file("ui_board");
}

#[test]
fn random_worlds_match_the_old_page_part_one() {
    replay_file("ui_board_random_1");
}

#[test]
fn random_worlds_match_the_old_page_part_two() {
    replay_file("ui_board_random_2");
}

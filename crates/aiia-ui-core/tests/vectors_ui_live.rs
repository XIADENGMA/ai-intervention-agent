//! Replays the traces that `tools/golden/js/ui_live.mjs` recorded from the old page: the task poll,
//! the task stream, the health check and the tab group. Every step of a trace is one call of the
//! page. The machine must answer with the same effects, in the same order, and must hold the same
//! state afterwards.

use std::collections::BTreeMap;

use aiia_contract::vectors::{self, Replay};
use aiia_ui_core::live::{Effect, Input, LiveConfig, LiveSync};
use aiia_ui_core::sse_events::config_changed_hint;
use serde_json::{Map, Value, json};

/// The same value with every object key in sorted order, so that key order never matters.
fn sorted(value: &Value) -> Value {
    match value {
        Value::Object(map) => {
            let ordered: BTreeMap<&String, Value> =
                map.iter().map(|(k, v)| (k, sorted(v))).collect();
            let mut out = Map::new();
            for (key, inner) in ordered {
                out.insert(key.clone(), inner);
            }
            Value::Object(out)
        }
        Value::Array(items) => Value::Array(items.iter().map(sorted).collect()),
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
                out.insert(format!("{prefix}{key}"), inner.clone());
            }
        }
    }
}

fn flat_state(machine: &LiveSync) -> BTreeMap<String, Value> {
    let mut out = BTreeMap::new();
    let state = serde_json::to_value(machine.state()).expect("the state is plain data");
    flatten(&state, "", &mut out);
    out
}

fn as_value(map: &BTreeMap<String, Value>) -> Value {
    Value::Object(map.iter().map(|(k, v)| (k.clone(), v.clone())).collect())
}

/// What the page shows for each effect. The toast of a changed config is the only effect that the
/// page builds from the language file, so it is written as the text that the page would show.
fn effects_as_recorded(effects: &[Effect], translation: Option<&str>) -> Value {
    let rendered: Vec<Value> = effects
        .iter()
        .map(|effect| match effect {
            Effect::ConfigChanged { data } => {
                let translated = translation.unwrap_or("status.configChangedReload");
                json!({"op": "toast", "message": config_changed_hint(translated, data)})
            }
            other => serde_json::to_value(other).expect("an effect is plain data"),
        })
        .collect();
    sorted(&Value::Array(rendered))
}

fn replay_file(name: &str) {
    let vectors = vectors::load(name).expect("the vectors are recorded");
    let mut replay = Replay::new();
    for world in vectors["worlds"].as_array().expect("worlds") {
        let world_name = world["name"].as_str().expect("a world name");
        for (tab_name, trace) in world["tabs"].as_object().expect("tabs") {
            let config: LiveConfig =
                serde_json::from_value(trace["config"].clone()).expect("a tab configuration");
            let translation = trace["config"]["translation"].as_str();
            let mut machine = LiveSync::new(config);
            let mut expected: BTreeMap<String, Value> = BTreeMap::new();
            flatten(&trace["initial"], "", &mut expected);
            let label = format!("{world_name} / tab {tab_name}");
            replay.check(
                &format!("{label}: state before the first call"),
                &json!(null),
                &as_value(&flat_state(&machine)),
                &as_value(&expected),
            );
            for (index, step) in trace["steps"].as_array().expect("steps").iter().enumerate() {
                let at = step["at"].as_i64().expect("the time of the call");
                let input: Input =
                    serde_json::from_value(step["input"].clone()).unwrap_or_else(|error| {
                        panic!("{label} step {index}: input {}: {error}", step["input"])
                    });
                let effects = machine.handle(at, input);
                let context =
                    json!({"world": label, "step": index, "at": at, "input": step["input"]});
                replay.check(
                    &format!("{label}: effects of step {index}"),
                    &context,
                    &effects_as_recorded(&effects, translation),
                    &sorted(&step["effects"]),
                );
                for (key, value) in step["state"].as_object().expect("state changes") {
                    expected.insert(key.clone(), value.clone());
                }
                replay.check(
                    &format!("{label}: state after step {index}"),
                    &context,
                    &as_value(&flat_state(&machine)),
                    &as_value(&expected),
                );
            }
        }
    }
    replay.finish(name);
}

#[test]
fn scripted_worlds_match_the_old_page() {
    replay_file("ui_live");
}

#[test]
fn random_worlds_match_the_old_page_part_one() {
    replay_file("ui_live_random_1");
}

#[test]
fn random_worlds_match_the_old_page_part_two() {
    replay_file("ui_live_random_2");
}

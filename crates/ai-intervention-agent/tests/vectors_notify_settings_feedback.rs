//! Replays `contract/vectors/notify_settings_feedback.json.gz`, recorded from the feedback routes
//! of the Flask app by `tools/golden/vectors/notify_settings_feedback.py`.
//!
//! The set `update` is `POST /api/update-feedback-config`, `reset` is
//! `POST /api/reset-feedback-config` and `prompts` is `GET /api/get-feedback-prompts`. Each set is
//! replayed twice. One test feeds the stored section to the rules and compares what they decide.
//! The other sends the request to the router and compares the answer and the section after it.
//! A case marked `route: false` stores a value that the manager of the config never returns, so
//! only the rules read it.

mod settings_support;

use ai_intervention_agent::web::config_persistence::read_section;
use ai_intervention_agent::web::notify_settings::{
    FeedbackPlan, feedback_defaults, feedback_prompts, plan_feedback_update,
};
use aiia_contract::vectors::{self, Replay};
use serde_json::{Map, Value, json};
use settings_support::{Rig, changed, object};

const UPDATE_PATH: &str = "/api/update-feedback-config";
const RESET_PATH: &str = "/api/reset-feedback-config";
const PROMPTS_PATH: &str = "/api/get-feedback-prompts";
const OVERRIDE_ENV: &str = "AI_INTERVENTION_AGENT_CONFIG_FILE";

/// The section that the case starts from: the stored section of the config, the keys of the case
/// over it, then the keys that the case takes out.
fn stored_section(data: &Value, spec: &Value) -> Map<String, Value> {
    let mut section = object(&data["base_section"]);
    section.extend(object(&spec["section"]));
    for key in spec["remove"].as_array().into_iter().flatten() {
        section.remove(key.as_str().expect("a key"));
    }
    section
}

/// The value with the keys of every object in sorted order. The router writes its answers that
/// way, and so does `jsonify` in the Python app, so a recorded answer has no other order. The
/// rules build their values in the order of Python's code, which the route sorts afterwards.
fn sorted_keys(value: &Value) -> Value {
    match value {
        Value::Object(map) => {
            let mut keys: Vec<&String> = map.keys().collect();
            keys.sort();
            Value::Object(
                keys.into_iter()
                    .map(|key| (key.clone(), sorted_keys(&map[key])))
                    .collect(),
            )
        }
        Value::Array(items) => Value::Array(items.iter().map(sorted_keys).collect()),
        other => other.clone(),
    }
}

fn rig_for(spec: &Value) -> Rig {
    let rig = if spec["invalid_file"] == json!(true) {
        Rig::on_broken_file()
    } else {
        Rig::in_memory()
    };
    rig.set_section("feedback", spec.get("section"));
    rig
}

fn is_route_case(spec: &Value) -> bool {
    spec["route"] != json!(false)
}

/// The keys that a recorded run wrote, as an object. A run that wrote nothing has none.
fn recorded_saved(out: &Value) -> Value {
    if out["saved"].is_null() {
        json!({})
    } else {
        out["saved"].clone()
    }
}

fn recorded_fields(out: &Value) -> Value {
    if out["status"] != json!(400) {
        return Value::Null;
    }
    let answer: Value = serde_json::from_str(out["body"].as_str().expect("body"))
        .expect("the answer of a refusal is JSON");
    answer["fields"].clone()
}

#[test]
fn the_rules_of_the_update_decide_like_the_python_route() {
    let data = vectors::load("notify_settings_feedback").expect("load vectors");
    let mut replay = Replay::new();
    for case in data["update"].as_array().expect("update cases") {
        let spec = &case["in"];
        let stored = stored_section(&data, spec);
        let got = match plan_feedback_update(&object(&spec["body"]), &stored) {
            FeedbackPlan::Refused(fields) => {
                json!({"status": 400, "fields": fields, "saved": null})
            }
            FeedbackPlan::NothingToChange => json!({"status": 200, "fields": null, "saved": null}),
            FeedbackPlan::Update(after) => {
                json!({"status": 200, "fields": null, "saved": changed(&stored, &after)})
            }
        };
        let out = &case["out"];
        let want = json!({
            "status": out["status"],
            "fields": recorded_fields(out),
            "saved": out["saved"],
        });
        replay.check("the rules of the update", spec, &got, &want);
    }
    replay.finish("notify_settings_feedback update rules");
}

#[test]
fn the_reset_puts_the_defaults_over_the_section() {
    let data = vectors::load("notify_settings_feedback").expect("load vectors");
    let mut replay = Replay::new();
    for case in data["reset"].as_array().expect("reset cases") {
        let spec = &case["in"];
        let stored = stored_section(&data, spec);
        let mut after = stored.clone();
        after.extend(feedback_defaults());
        let answer: Value = serde_json::from_str(case["out"]["body"].as_str().expect("body"))
            .expect("the answer is JSON");
        let got = json!({
            "defaults": sorted_keys(&Value::Object(feedback_defaults())),
            "saved": changed(&stored, &after),
        });
        let want = json!({"defaults": answer["defaults"], "saved": case["out"]["saved"]});
        replay.check("the defaults of the reset", spec, &got, &want);
    }
    replay.finish("notify_settings_feedback reset rules");
}

#[test]
fn the_prompts_are_read_like_the_python_route() {
    let data = vectors::load("notify_settings_feedback").expect("load vectors");
    let mut replay = Replay::new();
    for case in data["prompts"].as_array().expect("prompts cases") {
        let spec = &case["in"];
        let stored = stored_section(&data, spec);
        let got = match feedback_prompts(&stored) {
            Some(config) => json!({"status": 200, "config": sorted_keys(&config)}),
            None => json!({"status": 500}),
        };
        let out = &case["out"];
        let want = if out["status"] == json!(200) {
            json!({"status": 200, "config": out["config"]})
        } else {
            json!({"status": out["status"]})
        };
        replay.check("the prompts", spec, &got, &want);
    }
    replay.finish("notify_settings_feedback prompts rules");
}

#[tokio::test]
async fn the_update_route_answers_and_saves_like_the_python_route() {
    let data = vectors::load("notify_settings_feedback").expect("load vectors");
    let mut replay = Replay::new();
    for case in data["update"].as_array().expect("update cases") {
        let spec = &case["in"];
        if !is_route_case(spec) {
            continue;
        }
        let rig = rig_for(spec);
        let before = read_section(&rig.state.config, "feedback");
        let (status, body) = rig
            .send(
                "POST",
                UPDATE_PATH,
                spec.get("headers"),
                Some(&spec["body"]),
            )
            .await;
        let after = read_section(&rig.state.config, "feedback");

        let got = json!({"status": status, "body": body, "saved": changed(&before, &after)});
        let out = &case["out"];
        let want =
            json!({"status": out["status"], "body": out["body"], "saved": recorded_saved(out)});
        replay.check("the update route", spec, &got, &want);
    }
    replay.finish("notify_settings_feedback update route");
}

#[tokio::test]
async fn the_reset_route_answers_and_saves_like_the_python_route() {
    let data = vectors::load("notify_settings_feedback").expect("load vectors");
    let mut replay = Replay::new();
    for case in data["reset"].as_array().expect("reset cases") {
        let spec = &case["in"];
        if !is_route_case(spec) {
            continue;
        }
        let rig = rig_for(spec);
        let before = read_section(&rig.state.config, "feedback");
        let (status, body) = rig
            .send("POST", RESET_PATH, spec.get("headers"), Some(&json!({})))
            .await;
        let after = read_section(&rig.state.config, "feedback");

        let got = json!({"status": status, "body": body, "saved": changed(&before, &after)});
        let out = &case["out"];
        let want =
            json!({"status": out["status"], "body": out["body"], "saved": recorded_saved(out)});
        replay.check("the reset route", spec, &got, &want);
    }
    replay.finish("notify_settings_feedback reset route");
}

#[tokio::test]
async fn the_prompts_route_answers_like_the_python_route() {
    let data = vectors::load("notify_settings_feedback").expect("load vectors");
    let mut replay = Replay::new();
    for case in data["prompts"].as_array().expect("prompts cases") {
        let spec = &case["in"];
        if !is_route_case(spec) {
            continue;
        }
        let rig = rig_for(spec);
        let (status, body) = rig
            .send("GET", PROMPTS_PATH, spec.get("headers"), None)
            .await;
        let answer: Value = serde_json::from_str(&body).expect("the answer is JSON");

        let got = if status == 200 {
            assert_eq!(answer["meta"]["override_env"], json!(OVERRIDE_ENV));
            json!({"status": status, "config": answer["config"]})
        } else {
            json!({"status": status, "body": body})
        };
        let out = &case["out"];
        let want = if out["status"] == json!(200) {
            json!({"status": 200, "config": out["config"]})
        } else {
            json!({"status": out["status"], "body": out["body"]})
        };
        replay.check("the prompts route", spec, &got, &want);
    }
    replay.finish("notify_settings_feedback prompts route");
}

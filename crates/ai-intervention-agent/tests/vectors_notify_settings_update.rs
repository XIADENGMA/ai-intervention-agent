//! Replays `contract/vectors/notify_settings_update.json.gz`, recorded from the route
//! `POST /api/update-notification-config` of the Flask app by
//! `tools/golden/vectors/notify_settings_update.py`.
//!
//! Two tests read the same cases. One feeds the body to the rules that decide what the route does
//! and compares the arguments of the manager and the keys that go to the section. The other sends
//! the request to the router and compares the answer, the config of the manager and its
//! providers.

mod settings_support;

use ai_intervention_agent::config::model::NotificationConfig;
use ai_intervention_agent::web::notify_settings::{NotificationPlan, plan_notification_update};
use aiia_contract::vectors::{self, Replay};
use serde_json::{Map, Value, json};
use settings_support::{Rig, changed, object};

const PATH: &str = "/api/update-notification-config";

/// The section that the case starts from: the defaults of the config, then the keys of the case.
fn stored_section(data: &Value, spec: &Value) -> Map<String, Value> {
    let mut section = object(&data["base_section"]);
    section.extend(object(&spec["section"]));
    section
}

/// What the route did, in the form that the recorder keeps: the status, the fields that were
/// refused, the arguments of the manager and the keys that went to the section.
fn summary(plan: NotificationPlan, stored: &Map<String, Value>) -> Value {
    match plan {
        NotificationPlan::Refused(fields) => json!({
            "status": 400, "fields": fields, "manager_arguments": null, "saved": null,
        }),
        NotificationPlan::NothingToChange => json!({
            "status": 200, "fields": null, "manager_arguments": null, "saved": null,
        }),
        NotificationPlan::Failed => json!({
            "status": 500, "fields": null, "manager_arguments": null, "saved": null,
        }),
        NotificationPlan::Update(update) => {
            let arguments: Map<String, Value> = update
                .manager_arguments
                .iter()
                .map(|(name, value)| ((*name).to_owned(), value.clone()))
                .collect();
            json!({
                "status": 200,
                "fields": null,
                "manager_arguments": arguments,
                "saved": changed(stored, &update.section),
            })
        }
    }
}

/// The same form, from what the recorder saw of the Python route. The manager refuses a bad value
/// itself, so the recorder sees the arguments that the route handed over before the refusal. The
/// Rust rules stop before they build any, which is why a refusal compares without them.
fn recorded_summary(out: &Value) -> Value {
    let status = out["status"].as_u64().expect("status");
    let refused = status == 400;
    let fields = if refused {
        let answer: Value = serde_json::from_str(out["body"].as_str().expect("body"))
            .expect("the answer of a refusal is JSON");
        answer["fields"].clone()
    } else {
        Value::Null
    };
    let arguments = if refused {
        Value::Null
    } else {
        out["manager_arguments"].clone()
    };
    json!({
        "status": status,
        "fields": fields,
        "manager_arguments": arguments,
        "saved": out["saved"],
    })
}

#[test]
fn the_rules_make_the_changes_of_the_python_route() {
    let data = vectors::load("notify_settings_update").expect("load vectors");
    let mut replay = Replay::new();
    for case in data["cases"].as_array().expect("cases") {
        let spec = &case["in"];
        let stored = stored_section(&data, spec);
        let plan = plan_notification_update(&object(&spec["body"]), &stored);
        replay.check(
            "the rules of the update",
            spec,
            &summary(plan, &stored),
            &recorded_summary(&case["out"]),
        );
    }
    replay.finish("notify_settings_update rules");
}

fn start_config(spec: &Value) -> NotificationConfig {
    let mut start = serde_json::to_value(NotificationConfig::default()).expect("a config");
    for (key, value) in object(&spec["manager"]) {
        start[key.as_str()] = value;
    }
    serde_json::from_value(start).expect("a start config of the manager")
}

fn providers(rig: &Rig) -> Value {
    let status = rig.state.notifier.get_status();
    let mut names: Vec<String> = status["providers"]
        .as_array()
        .expect("providers")
        .iter()
        .map(|name| name.as_str().expect("a name").to_owned())
        .collect();
    names.sort();
    json!(names)
}

#[tokio::test]
async fn the_route_answers_and_changes_the_manager_like_the_python_route() {
    let data = vectors::load("notify_settings_update").expect("load vectors");
    let mut replay = Replay::new();
    for case in data["cases"].as_array().expect("cases") {
        let spec = &case["in"];
        if spec["route"] == json!(false) {
            continue;
        }
        let rig = if spec["invalid_file"] == json!(true) {
            Rig::on_broken_file()
        } else {
            Rig::in_memory()
        };
        rig.set_section("notification", spec.get("section"));
        rig.state.notifier.apply_config(start_config(spec));
        let before = object(&serde_json::to_value(&*rig.state.notifier.config()).expect("config"));

        let (status, body) = rig
            .send("POST", PATH, spec.get("headers"), Some(&spec["body"]))
            .await;
        let after = object(&serde_json::to_value(&*rig.state.notifier.config()).expect("config"));

        let got = json!({
            "status": status,
            "body": body,
            "manager": changed(&before, &after),
            "providers": providers(&rig),
        });
        let want = &case["out"];
        let want = json!({
            "status": want["status"],
            "body": want["body"],
            "manager": want["manager"],
            "providers": want["providers"],
        });
        replay.check("the route", spec, &got, &want);
    }
    replay.finish("notify_settings_update route");
}

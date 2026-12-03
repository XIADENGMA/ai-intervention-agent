//! The settings routes as a client meets them: what one request leaves behind for the next, what
//! a refused body leaves undone, the note of a config file that cannot take a change, and the
//! limits of the feedback routes. The recorded vectors check each rule. These tests check the
//! parts that a single recorded request does not show.

mod settings_support;

use ai_intervention_agent::web::config_persistence::read_section;
use serde_json::{Value, json};
use settings_support::{Rig, changed, object};

const UPDATE: &str = "/api/update-notification-config";
const READ: &str = "/api/get-notification-config";
const FEEDBACK_UPDATE: &str = "/api/update-feedback-config";
const FEEDBACK_RESET: &str = "/api/reset-feedback-config";

fn parse(body: &str) -> Value {
    serde_json::from_str(body).expect("an answer in JSON")
}

fn live_manager(rig: &Rig) -> serde_json::Map<String, Value> {
    object(&serde_json::to_value(&*rig.state.notifier.config()).expect("config"))
}

#[tokio::test]
async fn an_update_is_read_back_and_reaches_the_live_manager() {
    let rig = Rig::in_memory();
    let body = json!({"enabled": false, "webTimeout": 5000, "soundVolume": 40});

    let (status, answer) = rig.send("POST", UPDATE, None, Some(&body)).await;
    assert_eq!(status, 200, "{answer}");
    assert_eq!(parse(&answer)["status"], "success");

    let (status, answer) = rig.send("GET", READ, None, None).await;
    assert_eq!(status, 200);
    let answer = parse(&answer);
    assert_eq!(answer["status"], "success");
    assert_eq!(answer["config"]["enabled"], json!(false));
    assert_eq!(answer["config"]["web_timeout"], json!(5000));
    assert_eq!(answer["config"]["sound_volume"], json!(40));

    let live = live_manager(&rig);
    assert_eq!(live["enabled"], json!(false));
    assert_eq!(live["web_timeout"], json!(5000));
    assert_eq!(live["sound_volume"], json!(40));
}

#[tokio::test]
async fn one_refused_field_leaves_the_whole_update_undone() {
    let rig = Rig::in_memory();
    let section_before = read_section(&rig.state.config, "notification");
    let manager_before = live_manager(&rig);

    let body = json!({"enabled": false, "webTimeout": 5000, "barkEnabled": "maybe"});
    let (status, answer) = rig.send("POST", UPDATE, None, Some(&body)).await;
    assert_eq!(status, 400, "{answer}");
    let answer = parse(&answer);
    assert_eq!(answer["error"], "invalid_value");
    assert_eq!(answer["fields"], json!(["bark_enabled"]));

    let section_after = read_section(&rig.state.config, "notification");
    assert_eq!(changed(&section_before, &section_after), json!({}));
    assert_eq!(changed(&manager_before, &live_manager(&rig)), json!({}));
}

#[tokio::test]
async fn keys_that_the_model_does_not_know_stay_through_an_update() {
    let rig = Rig::in_memory();
    let extra = json!({"a": [1, {"b": null}]});
    rig.set_section("notification", Some(&json!({"extra_key": extra})));

    let (_, answer) = rig.send("GET", READ, None, None).await;
    assert_eq!(parse(&answer)["config"]["extra_key"], extra);

    let (status, _) = rig
        .send("POST", UPDATE, None, Some(&json!({"enabled": false})))
        .await;
    assert_eq!(status, 200);
    let section = read_section(&rig.state.config, "notification");
    assert_eq!(section["extra_key"], extra);
    assert_eq!(section["enabled"], json!(false));
}

#[tokio::test]
async fn a_config_file_that_cannot_be_parsed_is_named_in_every_change() {
    let broken = Rig::on_broken_file();
    let body = json!({"frontend_countdown": 30});
    let calls = [
        (UPDATE, json!({"enabled": false})),
        (FEEDBACK_UPDATE, body.clone()),
        (FEEDBACK_RESET, json!({})),
    ];
    for (path, body) in &calls {
        let (status, answer) = broken.send("POST", path, None, Some(body)).await;
        assert_eq!(status, 200, "{path}: {answer}");
        assert_eq!(parse(&answer)["persisted"], json!(false), "{path}");
    }
    let (_, answer) = broken.send("GET", READ, None, None).await;
    assert!(parse(&answer).get("persisted").is_none());

    let sound = Rig::in_memory();
    for (path, body) in &calls {
        let (status, answer) = sound.send("POST", path, None, Some(body)).await;
        assert_eq!(status, 200, "{path}: {answer}");
        assert!(parse(&answer).get("persisted").is_none(), "{path}");
    }
}

#[tokio::test]
async fn each_feedback_route_counts_its_own_limit_per_minute() {
    let rig = Rig::in_memory();
    for call in 1..=30 {
        let (status, _) = rig
            .send("POST", FEEDBACK_UPDATE, None, Some(&json!({})))
            .await;
        assert_eq!(status, 200, "update {call}");
    }
    let (status, answer) = rig
        .send("POST", FEEDBACK_UPDATE, None, Some(&json!({})))
        .await;
    assert_eq!(status, 429);
    assert_eq!(parse(&answer)["error"], "rate_limit_exceeded");

    for call in 1..=10 {
        let (status, _) = rig
            .send("POST", FEEDBACK_RESET, None, Some(&json!({})))
            .await;
        assert_eq!(status, 200, "reset {call}");
    }
    let (status, _) = rig
        .send("POST", FEEDBACK_RESET, None, Some(&json!({})))
        .await;
    assert_eq!(status, 429);
}

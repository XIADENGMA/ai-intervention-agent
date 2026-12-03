//! The settings routes against the assertions of the Python tests that wrote them down.
//!
//! The recorded vectors `notify_settings_update` and `notify_settings_feedback` run the routes
//! on a generated space of bodies. These tests run the bodies that the Python tests of the
//! rounds 790, 797 and 972 name, and make the assertion that each Python test makes. A case that
//! the Python test builds from a mock of the config manager is read here from the config of the
//! app: a section that `update_section` was not called for is a section that did not change.
//!
//! Python locks: `test_notification_config_atomic_r790.py`,
//! `test_write_routes_unusable_values_r797.py` and
//! `test_negative_countdown_turns_it_off_r972.py`.

mod gap_notify_support;

use ai_intervention_agent::config::model::FeedbackConfig;
use ai_intervention_agent::mcp::settings::FeedbackSettings;
use gap_notify_support::{Answer, Rig};
use serde_json::{Value, json};

const NOTIFICATION: &str = "/api/update-notification-config";
const FEEDBACK: &str = "/api/update-feedback-config";
const CHINESE: [(&str, &str); 1] = [("accept-language", "zh-CN")];

const RESUBMIT_PROMPT_DEFAULT: &str = "请立即调用 interactive_feedback 工具";
const PROMPT_SUFFIX_DEFAULT: &str = "\n请积极调用 interactive_feedback 工具";

/// `BOOLEAN_FIELDS` of r790 with the key of the request that sets each field. The answer names
/// the field by the name that the manager has for it.
const FLAGS: [(&str, &str); 9] = [
    ("enabled", "enabled"),
    ("webEnabled", "web_enabled"),
    ("autoRequestPermission", "web_permission_auto_request"),
    ("macosNativeEnabled", "macos_native_enabled"),
    ("soundEnabled", "sound_enabled"),
    ("soundMute", "sound_mute"),
    ("mobileOptimized", "mobile_optimized"),
    ("mobileVibrate", "mobile_vibrate"),
    ("barkEnabled", "bark_enabled"),
];

/// The six `(request_key, field)` pairs of the route test of r790.
const ROUTE_KEYS: [(&str, &str); 6] = [
    ("enabled", "enabled"),
    ("webEnabled", "web_enabled"),
    ("soundMute", "sound_mute"),
    ("mobileVibrate", "mobile_vibrate"),
    ("barkEnabled", "bark_enabled"),
    ("mobile_optimized", "mobile_optimized"),
];

/// `NOT_A_BOOLEAN` of r790.
fn not_a_boolean() -> Vec<Value> {
    vec![Value::Null, json!([]), json!({}), json!("maybe")]
}

/// `NOT_TEXT` of r797.
fn not_text() -> Vec<Value> {
    vec![
        json!(5),
        json!(1.5),
        json!(-1),
        json!(true),
        json!([1]),
        json!(["a"]),
        json!({"a": 1}),
    ]
}

/// The answer is the `400` that names `fields`, with the status, the error and a message that
/// holds each name.
fn assert_refused(what: &str, answer: &Answer, fields: &[&str]) {
    assert_eq!(answer.status, 400, "{what}: {}", answer.text);
    let body = answer.json();
    assert_eq!(body["status"], json!("error"), "{what}");
    assert_eq!(body["error"], json!("invalid_value"), "{what}");
    assert_eq!(body["fields"], json!(fields), "{what}");
    let message = body["message"].as_str().expect("a message");
    for field in fields {
        assert!(message.contains(field), "{what}: {message}");
    }
}

/// `body` with one more key.
fn with(mut body: Value, key: &str, value: &Value) -> Value {
    body[key] = value.clone();
    body
}

// r790, TestTheRouteRefusesAValueItCannotUseWithA400.

/// `test_400_names_the_field_and_changes_nothing` (24 cases).
#[tokio::test]
async fn a_value_the_route_cannot_use_is_a_400_that_names_the_field_and_changes_nothing() {
    for (key, field) in ROUTE_KEYS {
        for bad in not_a_boolean() {
            let rig = Rig::in_memory();
            let before = rig.everything();
            let body = with(
                json!({"webIcon": "changed.png", "soundVolume": 10}),
                key,
                &bad,
            );
            let answer = rig.post(NOTIFICATION, &body).await;
            let what = format!("{key} = {bad}");
            assert_refused(&what, &answer, &[field]);
            assert_eq!(rig.everything(), before, "{what}: nothing changes");
        }
    }
}

/// `test_the_message_follows_the_request_language`.
#[tokio::test]
async fn the_refusal_follows_the_request_language() {
    let rig = Rig::in_memory();
    let answer = rig
        .post_with(NOTIFICATION, &CHINESE, &json!({"mobileVibrate": null}))
        .await;
    assert_eq!(answer.status, 400);
    let message = answer.json()["message"]
        .as_str()
        .expect("a message")
        .to_owned();
    assert!(message.contains("mobile_vibrate"), "{message}");
    assert!(message.contains("无效"), "{message}");
}

/// `test_a_valid_request_is_still_applied_and_persisted` and `test_a_valid_update_is_applied_in_full`.
#[tokio::test]
async fn a_valid_request_is_applied_to_the_manager_and_the_section() {
    let rig = Rig::in_memory();
    let answer = rig
        .post(
            NOTIFICATION,
            &json!({"webEnabled": false, "soundVolume": 10, "mobileVibrate": false, "webIcon": "x.png"}),
        )
        .await;
    assert_eq!(answer.status, 200, "{}", answer.text);
    assert_eq!(answer.json()["status"], json!("success"));

    let manager = rig.manager_config();
    assert_eq!(manager["web_enabled"], json!(false));
    assert_eq!(manager["sound_volume"], json!(10));
    assert_eq!(manager["mobile_vibrate"], json!(false));
    assert_eq!(manager["web_icon"], json!("x.png"));

    let section = rig.section("notification");
    assert_eq!(section["web_enabled"], json!(false));
    assert_eq!(section["sound_volume"], json!(10));
    assert_eq!(section["mobile_vibrate"], json!(false));
    assert_eq!(section["web_icon"], json!("x.png"));
}

// r790, TestTheManagerAppliesAnUpdateAllOrNothing.

/// `test_a_refused_value_puts_back_what_was_already_assigned` (36 cases). The Python manager
/// assigns field by field and rolls back. The route here checks the whole body before it hands
/// anything to the manager, so what must hold is the same end state.
#[tokio::test]
async fn a_refused_value_leaves_what_was_set_before_in_place() {
    for (key, field) in FLAGS {
        for bad in not_a_boolean() {
            let rig = Rig::in_memory();
            let start = json!({"web_icon": "kept.png", "sound_volume": 50});
            rig.start_manager(&start);
            rig.set_section("notification", &start);
            let before = rig.everything();
            let body = with(
                json!({"webIcon": "changed.png", "soundVolume": 10, "barkUrl": "https://example.test/push"}),
                key,
                &bad,
            );
            let answer = rig.post(NOTIFICATION, &body).await;
            let what = format!("{field} = {bad}");
            assert_refused(&what, &answer, &[field]);
            assert_eq!(rig.everything(), before, "{what}: nothing changes");
        }
    }
}

/// `test_the_bark_provider_is_left_alone_when_the_update_is_refused`.
#[tokio::test]
async fn the_bark_channel_is_not_made_by_a_refused_update() {
    let rig = Rig::in_memory();
    let before = rig.providers();
    let answer = rig
        .post(
            NOTIFICATION,
            &json!({"barkEnabled": true, "mobileVibrate": null}),
        )
        .await;
    assert_eq!(answer.status, 400);
    assert_eq!(rig.manager_config()["bark_enabled"], json!(false));
    assert_eq!(rig.providers(), before);
    assert!(!before.contains(&"bark".to_owned()));
}

/// `test_the_bark_provider_follows_an_update_that_went_through`.
#[tokio::test]
async fn the_bark_channel_follows_an_update_that_went_through() {
    let rig = Rig::in_memory();
    assert!(!rig.providers().contains(&"bark".to_owned()));
    let answer = rig.post(NOTIFICATION, &json!({"barkEnabled": true})).await;
    assert_eq!(answer.status, 200, "{}", answer.text);
    assert!(rig.providers().contains(&"bark".to_owned()));
}

/// `test_keys_the_config_does_not_have_are_still_ignored`.
#[tokio::test]
async fn keys_the_config_does_not_have_are_ignored() {
    let rig = Rig::in_memory();
    let answer = rig
        .post(
            NOTIFICATION,
            &json!({"nonexistent_key_xyz": "value", "webEnabled": false}),
        )
        .await;
    assert_eq!(answer.status, 200, "{}", answer.text);
    assert!(rig.manager_config().get("nonexistent_key_xyz").is_none());
    assert!(
        rig.section("notification")
            .get("nonexistent_key_xyz")
            .is_none()
    );
    assert_eq!(rig.manager_config()["web_enabled"], json!(false));
}

/// `test_what_comes_back_is_what_the_model_held_not_what_was_asked_for`: a volume that is
/// clamped on the way in, with a flag that is refused, leaves the volume from before.
#[tokio::test]
async fn a_refused_update_keeps_the_volume_from_before_the_call() {
    let rig = Rig::in_memory();
    rig.start_manager(&json!({"sound_volume": 50}));
    let answer = rig
        .post(
            NOTIFICATION,
            &json!({"soundVolume": 500, "soundMute": "maybe"}),
        )
        .await;
    assert_refused("soundMute", &answer, &["sound_mute"]);
    assert_eq!(rig.manager_config()["sound_volume"], json!(50));
}

// r797, TestFeedbackConfigRoute.

/// `test_a_prompt_that_is_not_text_is_a_400_not_a_500` (14 cases).
#[tokio::test]
async fn a_prompt_that_is_not_text_is_a_400() {
    for field in ["resubmit_prompt", "prompt_suffix"] {
        for bad in not_text() {
            let rig = Rig::in_memory();
            let before = rig.everything();
            let answer = rig.post(FEEDBACK, &with(json!({}), field, &bad)).await;
            let what = format!("{field} = {bad}");
            assert_refused(&what, &answer, &[field]);
            assert_eq!(rig.everything(), before, "{what}: nothing is saved");
        }
    }
}

/// `test_nothing_is_persisted_when_one_field_of_the_request_is_refused`.
#[tokio::test]
async fn nothing_is_saved_when_one_field_of_the_request_is_refused() {
    let rig = Rig::in_memory();
    rig.set_section("feedback", &json!({"frontend_countdown": 240}));
    let before = rig.everything();
    let answer = rig
        .post(
            FEEDBACK,
            &json!({"frontend_countdown": 60, "resubmit_prompt": 5}),
        )
        .await;
    assert_eq!(answer.status, 400);
    assert_eq!(rig.everything(), before);
    assert_eq!(rig.section("feedback")["frontend_countdown"], json!(240));
}

/// `test_every_refused_field_is_named`.
#[tokio::test]
async fn every_refused_field_is_named_in_sorted_order() {
    let rig = Rig::in_memory();
    let answer = rig
        .post(
            FEEDBACK,
            &json!({"resubmit_prompt": 5, "prompt_suffix": [1]}),
        )
        .await;
    assert_eq!(answer.status, 400);
    assert_eq!(
        answer.json()["fields"],
        json!(["prompt_suffix", "resubmit_prompt"])
    );
}

/// `test_the_message_follows_the_request_language`.
#[tokio::test]
async fn the_feedback_refusal_follows_the_request_language() {
    let rig = Rig::in_memory();
    let answer = rig
        .post_with(FEEDBACK, &CHINESE, &json!({"prompt_suffix": 5}))
        .await;
    assert_eq!(answer.status, 400);
    let message = answer.json()["message"]
        .as_str()
        .expect("a message")
        .to_owned();
    assert!(message.contains("prompt_suffix"), "{message}");
    assert!(message.contains("无效"), "{message}");
}

/// `test_the_values_that_were_always_refused_still_are` (5 cases).
#[tokio::test]
async fn a_countdown_that_is_no_integer_is_still_refused() {
    for bad in [
        json!("not-an-int"),
        Value::Null,
        json!([]),
        json!({}),
        json!("1e999"),
    ] {
        let rig = Rig::in_memory();
        let before = rig.everything();
        let answer = rig
            .post(FEEDBACK, &json!({"frontend_countdown": bad}))
            .await;
        assert_eq!(answer.status, 400, "{bad}: {}", answer.text);
        let message = answer.json()["message"]
            .as_str()
            .expect("a message")
            .to_owned();
        assert!(message.contains("frontend_countdown"), "{bad}: {message}");
        assert_eq!(rig.everything(), before, "{bad}: nothing is saved");
    }
}

/// `test_what_was_always_accepted_is_still_accepted`.
#[tokio::test]
async fn a_countdown_and_two_prompts_are_saved() {
    let rig = Rig::in_memory();
    rig.set_section("feedback", &json!({"frontend_countdown": 240}));
    let answer = rig
        .post(
            FEEDBACK,
            &json!({
                "frontend_countdown": 120,
                "resubmit_prompt": "answer please",
                "prompt_suffix": "\n-- suffix",
            }),
        )
        .await;
    assert_eq!(answer.status, 200, "{}", answer.text);
    let section = rig.section("feedback");
    assert_eq!(section["frontend_countdown"], json!(120));
    assert_eq!(section["resubmit_prompt"], json!("answer please"));
    assert_eq!(section["prompt_suffix"], json!("\n-- suffix"));
}

/// `test_an_empty_prompt_still_means_the_default` (6 cases).
#[tokio::test]
async fn an_empty_prompt_still_means_the_default() {
    for (field, default) in [
        ("resubmit_prompt", RESUBMIT_PROMPT_DEFAULT),
        ("prompt_suffix", PROMPT_SUFFIX_DEFAULT),
    ] {
        for empty in [Value::Null, json!(""), json!("   ")] {
            let rig = Rig::in_memory();
            rig.set_section("feedback", &json!({ field: "custom" }));
            let answer = rig.post(FEEDBACK, &with(json!({}), field, &empty)).await;
            assert_eq!(answer.status, 200, "{field} = {empty}: {}", answer.text);
            assert_eq!(
                rig.section("feedback")[field],
                json!(default),
                "{field} = {empty}"
            );
        }
    }
}

// r797, TestNotificationConfigRoute.

/// `test_a_value_that_is_not_a_number_still_keeps_the_current_setting` (4 cases).
#[tokio::test]
async fn a_timeout_that_is_no_number_keeps_the_current_one() {
    for bad in [json!("abc"), Value::Null, json!([]), json!({})] {
        let rig = Rig::in_memory();
        rig.start_manager(&json!({"web_timeout": 1234}));
        rig.set_section("notification", &json!({"web_timeout": 1234}));
        let answer = rig.post(NOTIFICATION, &json!({"webTimeout": bad})).await;
        assert_eq!(answer.status, 200, "{bad}: {}", answer.text);
        assert_eq!(rig.manager_config()["web_timeout"], json!(1234), "{bad}");
    }
}

/// The JSON that Python reads as a huge or an infinite number. Decision D1 refuses a body with
/// `NaN`, `Infinity`, `1e999` or an integer over 64 bits as invalid JSON, so these cases end in
/// the same `400` as a body that is no JSON, and not in the clamped value or the `invalid_value`
/// that Python answers. What must still hold is that the request changes nothing and is no 5xx.
///
/// Python locks, which Rust answers differently by decision D1:
/// `test_an_infinite_countdown_is_a_400_not_a_500` (4 cases),
/// `test_nan_was_always_refused_and_still_is`,
/// `test_a_huge_integer_volume_is_clamped_like_1e999` (2 cases),
/// `test_a_huge_integer_timeout_is_clamped_like_1e999` (2 cases) and
/// `test_the_float_spelling_of_the_same_number_gives_the_same_result`.
#[tokio::test]
async fn a_number_that_json_cannot_hold_is_refused_whole_by_decision_d1() {
    let huge = format!("1{}", "0".repeat(400));
    let bodies = [
        (FEEDBACK, r#"{"frontend_countdown": 1e999}"#.to_owned()),
        (FEEDBACK, r#"{"frontend_countdown": -1e999}"#.to_owned()),
        (FEEDBACK, r#"{"frontend_countdown": Infinity}"#.to_owned()),
        (FEEDBACK, r#"{"frontend_countdown": -Infinity}"#.to_owned()),
        (FEEDBACK, r#"{"frontend_countdown": NaN}"#.to_owned()),
        (NOTIFICATION, format!(r#"{{"soundVolume": {huge}}}"#)),
        (NOTIFICATION, format!(r#"{{"sound_volume": -{huge}}}"#)),
        (NOTIFICATION, format!(r#"{{"webTimeout": {huge}}}"#)),
        (NOTIFICATION, format!(r#"{{"web_timeout": -{huge}}}"#)),
        (NOTIFICATION, r#"{"webTimeout": 1e999}"#.to_owned()),
    ];
    for (path, text) in bodies {
        let rig = Rig::in_memory();
        let before = rig.everything();
        let answer = rig.post_text(path, &text).await;
        let shown: String = text.chars().take(40).collect();
        assert_eq!(answer.status, 400, "{shown}: {}", answer.text);
        assert_eq!(answer.json()["error"], json!("invalid_json"), "{shown}");
        assert_eq!(rig.everything(), before, "{shown}: nothing changes");
    }
}

// r972.

/// The countdown that the feedback route saved for `value`.
async fn saved_countdown(value: Value) -> Value {
    let rig = Rig::in_memory();
    let answer = rig
        .post_with(FEEDBACK, &[], &json!({"frontend_countdown": value}))
        .await;
    assert_eq!(answer.status, 200, "{value}: {}", answer.text);
    rig.section("feedback")["frontend_countdown"].clone()
}

/// `test_a_value_that_is_not_positive_is_saved_as_off` (5 cases).
#[tokio::test]
async fn a_countdown_that_is_not_positive_is_saved_as_off() {
    for value in [json!(-5), json!(-1), json!(-3600), json!("-5"), json!(0)] {
        assert_eq!(saved_countdown(value.clone()).await, json!(0), "{value}");
    }
}

/// `test_a_positive_value_is_still_held_to_the_range` (3 cases).
#[tokio::test]
async fn a_positive_countdown_is_still_held_to_the_range() {
    for (value, kept) in [(5, 10), (45, 45), (99999, 3600)] {
        assert_eq!(saved_countdown(json!(value)).await, json!(kept), "{value}");
    }
}

/// `test_the_config_model_turns_it_off_too` (3 cases) and
/// `test_a_positive_value_in_the_model_is_held_to_the_range`.
#[test]
fn the_feedback_settings_turn_a_countdown_off_and_hold_a_positive_one_to_the_range() {
    let read = |countdown: i64| {
        let feedback = FeedbackConfig {
            frontend_countdown: countdown,
            ..FeedbackConfig::default()
        };
        FeedbackSettings::from_config(&feedback).auto_resubmit_timeout
    };
    for value in [-5, -1, 0] {
        assert_eq!(read(value), 0, "{value}");
    }
    assert_eq!(read(5), 10);
}

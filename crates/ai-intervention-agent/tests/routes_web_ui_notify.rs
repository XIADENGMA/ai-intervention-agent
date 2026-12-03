//! The notification half of `tests/test_web_ui_routes.py` (50 cases), and the lock of each case.
//!
//! The Python tests replace the notification manager, the provider or the config with mocks and
//! read the mock calls. The port is locked on the real routes instead. The scenario
//! `routes_web_ui_notify` plays the literal bodies of the Python tests on the Python oracle and on
//! the Rust binary, with a fake Bark server and the real config. Each read after a write shows
//! what the write left. Rust matches the oracle on all of its steps.
//!
//! `TestBarkTestEndpoint` (9 cases):
//! - Scenario `routes_web_ui_notify`: no device key, send success with the `aiia_test=1` link,
//!   failure with a reason and status, failure with no reason, a body that is no JSON.
//! - Vector `notify_send_test_bark` (set `stub`): a reason with no status code, and a failed send
//!   with no metadata.
//! - No twin: `NOTIFICATION_AVAILABLE` set to false (a Python import rule), and a provider class
//!   that raises. The provider of the port returns each failure as a value.
//!
//! `TestNotifyNewTasks` (19 cases):
//! - Scenario `routes_web_ui_notify`: count 0, ids that are no list, a `null` that does not fall
//!   back to the legacy key, the legacy key, an empty body, one task, three tasks, ids with `null`
//!   and empty entries, and a float count. The push log shows the text and the count.
//! - Scenarios `notify_send_new_tasks_off`, `_bark_off` and `_no_key`: the three reasons to skip.
//! - Vector `notify_send_new_tasks` (set `route`): a send that returns no id, and every kind of
//!   count that `int()` cannot use.
//! - Decision D1: a count of `NaN`. The test below holds the Rust answer.
//! - No twin: the lookup of `taskIds` that the test reads from the source of the route,
//!   `NOTIFICATION_AVAILABLE` set to false, a refresh that raises, a manager that raises and a
//!   manager with no config. The refresh and the send of the port cannot fail.
//!
//! `TestUpdateNotificationConfig` (7 cases):
//! - Scenario `routes_web_ui_notify`: no known field, 17 fields at once with a read back, a volume
//!   and a timeout that cannot be read, and a body that is no object.
//! - `routes_web_ui_failures.rs`: the 500 answer when the config fails.
//! - No twin: `NOTIFICATION_AVAILABLE` set to false.
//!
//! `TestGetNotificationConfig` and `TestGetFeedbackPrompts` (4 cases):
//! - Scenario `routes_web_ui_notify`: both success answers, before and after writes.
//! - Vector `notify_settings_feedback` (set `prompts`): the prompts route answers 500 when a
//!   stored prompt is no text. That is the branch that the Python test reaches with a raising
//!   config.
//! - No twin: the read of the notification settings, because no call of it can fail.
//!
//! `TestUpdateFeedbackConfigEndpoint` (7 cases):
//! - Scenario `routes_web_ui_notify`: a countdown that is no integer, a countdown of 0, only the
//!   prompt, only the suffix, no known field and a body that is no object.
//! - `routes_web_ui_failures.rs`: the 500 answer when the config fails.
//!
//! `TestCapabilitiesEndpoint` (4 cases): scenarios `misc_capabilities`,
//! `misc_capabilities_build_id` and `misc_capabilities_build_id_padded`.

mod gap_notify_support;

use gap_notify_support::Rig;
use serde_json::json;

const NEW_TASKS: &str = "/api/notify-new-tasks";

/// `TestNotifyNewTasks::test_count_nan_falls_back_to_zero`. Python reads `NaN` from a body and
/// answers `skipped` with `count=0, ignored`. The Rust body reader refuses the number, by decision
/// D1, so the answer is the 400 for a body that is no JSON. Nothing is sent and nothing changes.
#[tokio::test]
async fn a_count_of_nan_is_refused_as_invalid_json_by_decision_d1() {
    for text in [
        r#"{"count": NaN, "taskIds": []}"#,
        r#"{"count": Infinity}"#,
        r#"{"count": -Infinity, "taskIds": ["a"]}"#,
    ] {
        let rig = Rig::in_memory();
        let before = rig.everything();
        let answer = rig.post_text(NEW_TASKS, text).await;
        assert_eq!(answer.status, 400, "{text}: {}", answer.text);
        let body = answer.json();
        assert_eq!(body["error"], json!("invalid_json"), "{text}");
        assert_eq!(body["status"], json!("error"), "{text}");
        assert_eq!(rig.everything(), before, "{text}: nothing changes");
    }
}

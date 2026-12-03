//! Replays `contract/vectors/notify_send_system_test.json.gz`, recorded from the route
//! `POST /api/system/notifications/test` of the Python Web UI.
//!
//! Python ran the route with a recorder in place of the notification manager and a fixed clock.
//! `route` replays what the route decides and answers, with the manager played by the case.
//! `raw` runs the whole route in process for bodies that the route reads as an empty object.
//! The global switch is off there, so nothing can be sent and no toast can be raised.

mod notify_send_rig;

use std::sync::Arc;

use ai_intervention_agent::config::NotificationConfig;
use ai_intervention_agent::notify::manager::NotificationRequest;
use ai_intervention_agent::notify::models::NotificationTrigger;
use ai_intervention_agent::web::routes::notify::system_test::{Plan, invalid, plan, refused, sent};
use aiia_contract::vectors::{self, Replay};
use base64::Engine as _;
use base64::engine::general_purpose::STANDARD as B64;
use notify_send_rig::{Rig, cases, config_with, digest};
use serde_json::{Value, json};

const PATH: &str = "/api/system/notifications/test";

/// What the recorder's clock shows as local time.
const NOW_TEXT: &str = "2023-11-14 22:13:20";

/// The arguments that Python passes to `send_notification`, in sorted order. It names no
/// trigger, so the default one applies, which the Rust request carries as a field.
const ARGUMENTS: [&str; 5] = ["message", "metadata", "priority", "title", "types"];

/// The settings that the manager of a case holds. What the case leaves out is what the recorder
/// started from.
fn settings_of(state: &Value) -> Arc<NotificationConfig> {
    let flag =
        |name: &str, default: bool| state.get(name).and_then(Value::as_bool).unwrap_or(default);
    Arc::new(NotificationConfig {
        enabled: flag("enabled", true),
        bark_enabled: flag("bark_enabled", true),
        web_enabled: flag("web_enabled", false),
        sound_enabled: flag("sound_enabled", false),
        sound_mute: flag("sound_mute", false),
        system_enabled: flag("system_enabled", false),
        ..NotificationConfig::default()
    })
}

/// The id that the manager of a case hands back. `null` is the manager sending nothing.
fn event_id_of(state: &Value) -> &str {
    match state.get("event_id") {
        None => "evt-1",
        Some(Value::String(id)) => id,
        Some(_) => "",
    }
}

fn request_value(request: &NotificationRequest) -> Value {
    assert_eq!(
        request.trigger,
        NotificationTrigger::Immediate,
        "Python passes no trigger, so the default one is used"
    );
    assert!(
        !request.skip_unavailable,
        "Python passes no such argument to the manager"
    );
    let channels = request.types.as_ref().expect("the test names its channels");
    json!({
        "arguments": ARGUMENTS,
        "title": request.title,
        "message": request.message,
        "types": channels.iter().map(|kind| kind.as_str()).collect::<Vec<_>>(),
        "metadata": request.metadata,
        "priority": request.priority.as_str(),
    })
}

#[tokio::test]
async fn the_route_decides_and_answers_as_python_does() {
    let data = vectors::load("notify_send_system_test").expect("load vectors");
    let mut replay = Replay::new();
    for case in cases(&data, "route") {
        let input = &case["in"];
        let body = input["body"].as_object().expect("an object body");
        let state = &input["manager"];
        let mut refreshes = 0;
        let (asked, response) = match plan(
            body,
            || {
                refreshes += 1;
                settings_of(state)
            },
            NOW_TEXT,
        ) {
            Plan::Invalid(message) => (None, invalid(&message)),
            Plan::Refused(message) => (None, refused(message)),
            Plan::Send {
                request,
                dispatched,
            } => (
                Some(request_value(&request)),
                sent(event_id_of(state), &dispatched),
            ),
        };
        let mut got = digest(response).await;
        let fields = got.as_object_mut().expect("an object");
        fields.insert("refreshes".to_owned(), json!(refreshes));
        fields.insert("sent".to_owned(), Value::Array(asked.into_iter().collect()));
        replay.check("system-test route", input, &got, &case["out"]);
    }
    replay.finish("notify_send_system_test route");
}

#[tokio::test]
async fn a_body_that_is_no_object_is_read_as_an_empty_one_as_python_reads_it() {
    let data = vectors::load("notify_send_system_test").expect("load vectors");
    let mut replay = Replay::new();
    for case in cases(&data, "raw") {
        let input = &case["in"];
        let bytes = B64
            .decode(input["raw_b64"].as_str().expect("raw bytes"))
            .expect("base64");
        let mut config = config_with(&Value::Null);
        config.notification.enabled = false;
        let got = Rig::new(config).post(PATH, input, bytes).await;
        replay.check("system-test raw", input, &got, &case["out"]);
    }
    replay.finish("notify_send_system_test raw");
}

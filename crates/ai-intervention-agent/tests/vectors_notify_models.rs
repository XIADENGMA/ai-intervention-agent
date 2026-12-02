//! Replays `contract/vectors/notify_models.json.gz`, recorded from `notification_models.py`.

use ai_intervention_agent::notify::models::{
    NotificationEvent, NotificationPriority, NotificationTrigger, NotificationType,
};
use aiia_contract::vectors::{self, Replay};
use serde_json::{Map, Value, json};

fn cases<'a>(data: &'a Value, name: &str) -> &'a [Value] {
    data[name]
        .as_array()
        .unwrap_or_else(|| panic!("vector set {name} is missing"))
}

fn blank_event() -> NotificationEvent {
    NotificationEvent::new(
        "e1",
        "t",
        "m",
        NotificationTrigger::Immediate,
        1_700_000_000.5,
    )
}

fn counters(event: &NotificationEvent) -> Value {
    json!({"retry_count": event.retry_count(), "max_retries": event.max_retries()})
}

fn text<'a>(fields: &'a Map<String, Value>, key: &str) -> Option<&'a str> {
    fields.get(key).and_then(Value::as_str)
}

fn event_from(fields: &Map<String, Value>) -> NotificationEvent {
    let mut event = blank_event();
    if let Some(id) = text(fields, "id") {
        event.id = id.to_owned();
    }
    if let Some(title) = text(fields, "title") {
        event.title = title.to_owned();
    }
    if let Some(message) = text(fields, "message") {
        event.message = message.to_owned();
    }
    if let Some(trigger) = text(fields, "trigger") {
        event.trigger = NotificationTrigger::from_value(trigger).expect("trigger");
    }
    if let Some(types) = fields.get("types").and_then(Value::as_array) {
        event.types = types
            .iter()
            .map(|kind| NotificationType::from_value(kind.as_str().expect("type")).expect("type"))
            .collect();
    }
    if let Some(metadata) = fields.get("metadata").and_then(Value::as_object) {
        event.metadata = metadata.clone();
    }
    if let Some(timestamp) = fields.get("timestamp").and_then(Value::as_f64) {
        event.timestamp = timestamp;
    }
    if let Some(count) = fields.get("retry_count") {
        event.set_retry_count(count);
    }
    if let Some(limit) = fields.get("max_retries") {
        event.set_max_retries(limit);
    }
    if let Some(priority) = text(fields, "priority") {
        event.priority = NotificationPriority::from_value(priority).expect("priority");
    }
    event.source = text(fields, "source").map(str::to_owned);
    event.dedupe_key = text(fields, "dedupe_key").map(str::to_owned);
    event
}

#[test]
fn enums_match_python() {
    let data = vectors::load("notify_models").expect("load vectors");
    let names = |members: Vec<(&str, &str)>| json!(members);
    let want = &data["enums"];
    assert_eq!(
        want["NotificationType"],
        names(vec![
            ("WEB", NotificationType::Web.as_str()),
            ("SOUND", NotificationType::Sound.as_str()),
            ("BARK", NotificationType::Bark.as_str()),
            ("SYSTEM", NotificationType::System.as_str()),
        ])
    );
    assert_eq!(
        want["NotificationTrigger"],
        names(vec![
            ("IMMEDIATE", NotificationTrigger::Immediate.as_str()),
            ("DELAYED", NotificationTrigger::Delayed.as_str()),
            ("REPEAT", NotificationTrigger::Repeat.as_str()),
            (
                "FEEDBACK_RECEIVED",
                NotificationTrigger::FeedbackReceived.as_str()
            ),
            ("ERROR", NotificationTrigger::Error.as_str()),
        ])
    );
    assert_eq!(
        want["NotificationPriority"],
        names(vec![
            ("LOW", NotificationPriority::Low.as_str()),
            ("NORMAL", NotificationPriority::Normal.as_str()),
            ("HIGH", NotificationPriority::High.as_str()),
            ("URGENT", NotificationPriority::Urgent.as_str()),
        ])
    );
    for kind in NotificationType::ALL {
        assert_eq!(NotificationType::from_value(kind.as_str()), Some(kind));
    }
    assert_eq!(NotificationType::from_value("Web"), None);
}

#[test]
fn retry_counters_match_python() {
    let data = vectors::load("notify_models").expect("load vectors");
    let mut replay = Replay::new();
    for case in cases(&data, "construct") {
        let mut retry = blank_event();
        retry.set_retry_count(&case["in"]);
        replay.check(
            "construct retry_count",
            &case["in"],
            &counters(&retry),
            &case["retry_count"],
        );
        let mut limit = blank_event();
        limit.set_max_retries(&case["in"]);
        replay.check(
            "construct max_retries",
            &case["in"],
            &counters(&limit),
            &case["max_retries"],
        );
    }
    for case in cases(&data, "assign") {
        let mut event = blank_event();
        event.set_retry_count(&json!(7));
        event.set_max_retries(&json!(9));
        event.set_retry_count(&case["in"]);
        replay.check(
            "assign retry_count",
            &case["in"],
            &json!(event.retry_count()),
            &case["retry_count"],
        );
        event.set_max_retries(&case["in"]);
        replay.check(
            "assign max_retries",
            &case["in"],
            &json!(event.max_retries()),
            &case["max_retries"],
        );
    }
    replay.finish("notify_models counters");
}

#[test]
fn event_dump_matches_python() {
    let data = vectors::load("notify_models").expect("load vectors");
    let mut replay = Replay::new();
    for case in cases(&data, "dump") {
        let fields = case["fields"].as_object().expect("fields");
        replay.check(
            "model_dump",
            &case["fields"],
            &event_from(fields).to_json(),
            &case["dump"],
        );
    }
    replay.finish("notify_models dump");
}

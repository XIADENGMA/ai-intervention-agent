//! The record of events that the page could not deliver the usual way: a notification that only
//! showed in the page, a sound that fell back. It lives in `localStorage` as a JSON list.
//!
//! Each rule is checked against the real `notification-manager.js`, run in Node by
//! `tools/golden/js/ui_notify_rules.mjs`.

use serde_json::{Map, Value, json};

use crate::notify::{json_number, json_to_number};

/// The `localStorage` key of the list.
pub const KEY: &str = "ai-intervention-fallback-events";

const DAY_MS: f64 = 24.0 * 60.0 * 60.0 * 1000.0;
const WEEK_MS: f64 = 7.0 * DAY_MS;

/// Events kept when a new one is added, so that the list holds 50 with it.
const KEEP_ON_RECORD: usize = 49;
const KEEP_ON_PRUNE: usize = 20;
const WARN_ABOVE_BYTES: usize = 100 * 1024;

/// The stored text is not a list of events. It is not JSON, it is not a list, or one entry is `null`.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Unreadable;

/// The newest `max` events with a timestamp after `cutoff`, oldest first.
fn recent(stored: Option<&str>, cutoff: f64, max: usize) -> Result<Vec<Value>, Unreadable> {
    let text = stored.filter(|text| !text.is_empty()).unwrap_or("[]");
    let Ok(Value::Array(events)) = serde_json::from_str::<Value>(text) else {
        return Err(Unreadable);
    };
    let mut kept = Vec::new();
    for event in events.iter().rev() {
        // `event.timestamp` throws for null and reads as undefined for anything else that is
        // not an object. Undefined is never later than a cutoff.
        let timestamp = match event {
            Value::Null => return Err(Unreadable),
            Value::Object(fields) => fields.get("timestamp"),
            _ => None,
        };
        if timestamp.is_some_and(|stamp| json_to_number(stamp) > cutoff) && kept.len() < max {
            kept.push(event.clone());
        }
    }
    kept.reverse();
    Ok(kept)
}

/// One event, with its fields in the order that the old page writes them.
pub fn event(kind: &str, data: Value, now: f64, user_agent: &str, url: &str) -> Value {
    json!({
        "type": kind,
        "data": data,
        "timestamp": json_number(now),
        "userAgent": user_agent,
        "url": url,
    })
}

/// The data of an audio event. `error` is the message of the failure, when it has one.
pub fn audio_data(reason: &str, error: Option<&str>, sound_name: &str) -> Value {
    let mut data = Map::new();
    data.insert("reason".to_owned(), reason.into());
    if let Some(error) = error {
        data.insert("error".to_owned(), error.into());
    }
    data.insert("soundName".to_owned(), sound_name.into());
    Value::Object(data)
}

/// The data of a notification event.
pub fn notification_data(title: &str, message: &str, reason: &str) -> Value {
    json!({ "title": title, "message": message, "reason": reason })
}

/// The text to store after `event` is added: this week's events, the 49 newest, then the new one.
pub fn record(stored: Option<&str>, event: &Value, now: f64) -> Result<String, Unreadable> {
    let mut events = recent(stored, now - WEEK_MS, KEEP_ON_RECORD)?;
    events.push(event.clone());
    Ok(Value::Array(events).to_string())
}

/// The text to store after a failed record: yesterday's events, the 20 newest.
pub fn prune(stored: Option<&str>, now: f64) -> Result<String, Unreadable> {
    Ok(Value::Array(recent(stored, now - DAY_MS, KEEP_ON_PRUNE)?).to_string())
}

/// The warning for a stored list over 100 KiB, in kilobytes with two decimals.
pub fn size_warning(stored: Option<&str>) -> Option<String> {
    let bytes = stored.filter(|text| !text.is_empty())?.len();
    (bytes > WARN_ABOVE_BYTES).then(|| {
        format!(
            "localStorage event records are large: {}KB; consider pruning",
            crate::notify::kilobytes_text(bytes)
        )
    })
}

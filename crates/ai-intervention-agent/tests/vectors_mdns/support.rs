//! What the replays share: reading the vector files, and the JSON of cards, snapshots and
//! records that the recorders write.

use std::sync::{Arc, Mutex};

use ai_intervention_agent::service::mdns::{
    Card, CardAddress, Family, NetworkSnapshot, ServiceRecord,
};
use serde_json::{Value, json};
use tracing::field::{Field, Visit};
use tracing::{Event, Level, Subscriber};
use tracing_subscriber::Layer;
use tracing_subscriber::layer::{Context, SubscriberExt};

pub fn cases<'a>(data: &'a Value, name: &str) -> &'a [Value] {
    data[name]
        .as_array()
        .unwrap_or_else(|| panic!("vector set {name} is missing"))
}

pub fn text<'a>(value: &'a Value, what: &str) -> &'a str {
    value
        .as_str()
        .unwrap_or_else(|| panic!("{what} is not text: {value}"))
}

pub fn family(name: &str) -> Family {
    match name {
        "inet" => Family::V4,
        "inet6" => Family::V6,
        "link" => Family::Other,
        other => panic!("unknown family {other}"),
    }
}

pub fn cards_from_json(list: &Value) -> Vec<Card> {
    list.as_array()
        .expect("cards are a list")
        .iter()
        .map(|entry| Card {
            name: text(&entry["name"], "name").to_owned(),
            up: entry["isup"].as_bool(),
            addresses: entry["addresses"]
                .as_array()
                .expect("addresses are a list")
                .iter()
                .map(|address| CardAddress {
                    family: family(text(&address["family"], "family")),
                    address: text(&address["address"], "address").to_owned(),
                })
                .collect(),
        })
        .collect()
}

pub fn snapshot_from_json(value: &Value) -> NetworkSnapshot {
    NetworkSnapshot {
        publish_ip: value["publish_ip"].as_str().map(str::to_owned),
        addresses: value["addresses"]
            .as_array()
            .expect("addresses are a list")
            .iter()
            .map(|address| text(address, "address").to_owned())
            .collect(),
    }
}

pub fn snapshot_to_json(snapshot: &NetworkSnapshot) -> Value {
    json!({"publish_ip": snapshot.publish_ip, "addresses": snapshot.addresses})
}

pub fn optional_snapshot_to_json(snapshot: Option<&NetworkSnapshot>) -> Value {
    snapshot.map_or(Value::Null, snapshot_to_json)
}

pub fn optional_snapshot_from_json(value: &Value) -> Option<NetworkSnapshot> {
    (!value.is_null()).then(|| snapshot_from_json(value))
}

/// The record in the form that `record_json` of the recorder writes.
pub fn record_to_json(record: &ServiceRecord) -> Value {
    let text = record.txt().expect("a record that was built has a text");
    json!({
        "type": record.service_type(),
        "name": record.full_name(),
        "server": record.server(),
        "port": record.port(),
        "addresses": record.addresses().iter().map(ToString::to_string).collect::<Vec<_>>(),
        "properties": record
            .properties()
            .iter()
            .map(|(key, value)| json!([key, value]))
            .collect::<Vec<_>>(),
        "text": text.iter().map(|byte| format!("{byte:02x}")).collect::<String>(),
    })
}

/// Everything that happened in a run, in the order it happened. The log lines of the code under
/// test join the events that the fakes push, as `["log", level, text]`.
#[derive(Clone, Default)]
pub struct Timeline {
    events: Arc<Mutex<Vec<Value>>>,
}

impl Timeline {
    pub fn new() -> Self {
        Self::default()
    }

    pub fn push(&self, event: Value) {
        self.events.lock().expect("timeline lock").push(event);
    }

    pub fn take(&self) -> Vec<Value> {
        std::mem::take(&mut *self.events.lock().expect("timeline lock"))
    }

    /// Start capturing log lines on this thread until the guard goes out of scope.
    pub fn capture_logs(&self) -> tracing::subscriber::DefaultGuard {
        let subscriber = tracing_subscriber::registry().with(Capture {
            timeline: self.clone(),
        });
        tracing::subscriber::set_default(subscriber)
    }
}

/// The names that the recorder uses for log levels.
fn level_name(level: Level) -> &'static str {
    match level {
        Level::ERROR => "error",
        Level::WARN => "warning",
        Level::INFO => "info",
        Level::DEBUG => "debug",
        Level::TRACE => "trace",
    }
}

struct Capture {
    timeline: Timeline,
}

struct Message(String);

impl Visit for Message {
    fn record_debug(&mut self, field: &Field, value: &dyn std::fmt::Debug) {
        if field.name() == "message" {
            self.0 = format!("{value:?}");
        }
    }

    fn record_str(&mut self, field: &Field, value: &str) {
        if field.name() == "message" {
            self.0 = value.to_owned();
        }
    }
}

impl<S: Subscriber> Layer<S> for Capture {
    fn on_event(&self, event: &Event<'_>, _context: Context<'_, S>) {
        let mut message = Message(String::new());
        event.record(&mut message);
        self.timeline.push(json!([
            "log",
            level_name(*event.metadata().level()),
            message.0
        ]));
    }
}

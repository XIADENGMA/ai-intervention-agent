//! What the replays share: reading the vector files, and the JSON of cards and records that
//! the recorders write.

use ai_intervention_agent::service::mdns::{Card, CardAddress, Family, ServiceRecord};
use serde_json::{Value, json};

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

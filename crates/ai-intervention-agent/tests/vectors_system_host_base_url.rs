//! Replays `contract/vectors/system_host_base_url.json.gz`: `resolve_external_base_url` and
//! `suggest_lan_base_url` of `server_config.py`, over sections that hold any value a hand-edited
//! file can hold.

use ai_intervention_agent::service::mdns::fakes::ScriptedNetwork;
use ai_intervention_agent::service::mdns::{Card, CardAddress, Family};
use ai_intervention_agent::web::system_host::base_url::{
    OwnAddress, Sections, resolve_external_base_url, suggest_lan_base_url,
};
use aiia_contract::vectors::{self, Replay};
use serde_json::{Map, Value, json};

fn list<'a>(value: &'a Value, what: &str) -> &'a [Value] {
    value
        .as_array()
        .unwrap_or_else(|| panic!("vector set {what} is missing"))
}

fn text<'a>(value: &'a Value, what: &str) -> &'a str {
    value
        .as_str()
        .unwrap_or_else(|| panic!("{what} is not text: {value}"))
}

fn section<'a>(sections: &'a Value, name: &str) -> &'a Map<String, Value> {
    sections[name]
        .as_object()
        .unwrap_or_else(|| panic!("section {name} is missing"))
}

fn family(name: &str) -> Family {
    match name {
        "inet" => Family::V4,
        "inet6" => Family::V6,
        "link" => Family::Other,
        other => panic!("unknown family {other}"),
    }
}

fn cards(list: &Value) -> Vec<Card> {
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

#[test]
fn the_external_base_url_matches_python() {
    let data = vectors::load("system_host_base_url").expect("load vectors");
    let mut replay = Replay::new();
    for case in list(&data["resolve"], "resolve") {
        let input = &case["in"];
        let own = input["own"].as_object().map(|own| OwnAddress {
            host: text(&own["host"], "host"),
            port: own["port"].as_i64().expect("a port"),
            external_base_url: text(&own["external_base_url"], "external_base_url"),
        });
        let sections = Sections {
            web_ui: section(&input["sections"], "web_ui"),
            mdns: section(&input["sections"], "mdns"),
            network_security: section(&input["sections"], "network_security"),
        };
        let for_external_use = input["for_external_use"].as_bool().expect("a flag");
        let got = resolve_external_base_url(own.as_ref(), &sections, for_external_use);
        replay.check(
            "resolve_external_base_url",
            input,
            &json!(got),
            &case["out"],
        );
    }
    replay.finish("system_host_base_url resolve");
}

#[test]
fn the_suggested_lan_address_matches_python() {
    let data = vectors::load("system_host_base_url").expect("load vectors");
    let mut replay = Replay::new();
    for case in list(&data["suggest"], "suggest") {
        let input = &case["in"];
        let sections = Sections {
            web_ui: section(&input["sections"], "web_ui"),
            mdns: section(&input["sections"], "mdns"),
            network_security: section(&input["sections"], "network_security"),
        };
        let network = ScriptedNetwork::new(
            cards(&input["network"]["cards"]),
            input["network"]["route"].as_str().map(str::to_owned),
        );
        let port = input["port"].as_i64().expect("a port");
        let got = suggest_lan_base_url(port, &sections, &network);
        replay.check("suggest_lan_base_url", input, &json!(got), &case["out"]);
    }
    replay.finish("system_host_base_url suggest");
}

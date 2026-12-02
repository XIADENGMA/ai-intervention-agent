//! Replays `contract/vectors/web_net.json.gz`, recorded from Python's `ipaddress`.

use ai_intervention_agent::web::net::{PyIp, PyNetwork, canonical_ip_entry};
use aiia_contract::vectors::{self, Replay};
use serde_json::{Value, json};

fn cases<'a>(data: &'a Value, name: &str) -> &'a [Value] {
    data[name]
        .as_array()
        .unwrap_or_else(|| panic!("vector set {name} is missing"))
}

fn text(case: &Value, key: &str) -> String {
    case[key].as_str().expect("text").to_owned()
}

#[test]
fn addresses_parse_and_classify_like_ip_address() {
    let data = vectors::load("web_net").expect("load vectors");
    let mut replay = Replay::new();
    for case in cases(&data, "addresses") {
        let input = text(case, "in");
        let got = match PyIp::parse(&input) {
            None => json!({ "err": true }),
            Some(ip) => json!({
                "ok": ip.to_string(),
                "v": if ip.is_v6() { 6 } else { 4 },
                "loopback": ip.is_loopback(),
                "unspecified": ip.is_unspecified(),
                "multicast": ip.is_multicast(),
                "mapped": ip.ipv4_mapped().map(|m| m.to_string()),
                "unmapped": ip.unmapped().to_string(),
            }),
        };
        replay.check("ip_address", &case["in"], &got, &case["out"]);
    }
    replay.finish("web_net addresses");
}

#[test]
fn networks_parse_like_ip_network_without_strict() {
    let data = vectors::load("web_net").expect("load vectors");
    let mut replay = Replay::new();
    for case in cases(&data, "networks") {
        let input = text(case, "in");
        let got = match PyNetwork::parse(&input) {
            None => json!({ "err": true }),
            Some(net) => json!({
                "ok": net.to_string(),
                "prefix": net.prefix_len(),
                "v": if net.to_string().contains(':') { 6 } else { 4 },
            }),
        };
        replay.check("ip_network", &case["in"], &got, &case["out"]);
    }
    replay.finish("web_net networks");
}

#[test]
fn containment_matches_the_in_operator() {
    let data = vectors::load("web_net").expect("load vectors");
    let mut replay = Replay::new();
    for case in cases(&data, "contains") {
        let network = PyNetwork::parse(&text(case, "network")).expect("recorded network is valid");
        let address = PyIp::parse(&text(case, "address")).expect("recorded address is valid");
        let got = json!(network.contains(&address));
        replay.check("address in network", case, &got, &case["out"]);
    }
    replay.finish("web_net contains");
}

#[test]
fn list_entries_are_written_the_way_the_checks_compare_them() {
    let data = vectors::load("web_net").expect("load vectors");
    let mut replay = Replay::new();
    for case in cases(&data, "canonical") {
        let got = match canonical_ip_entry(&text(case, "in")) {
            None => json!({ "err": true }),
            Some(entry) => json!({ "ok": entry }),
        };
        replay.check("_canonical_ip_entry", &case["in"], &got, &case["out"]);
    }
    replay.finish("web_net canonical");
}

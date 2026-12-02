//! Replays `contract/vectors/config_network.json.gz`, recorded from `web_ui_validators.py` and
//! the `ipaddress` module that it uses.

use ai_intervention_agent::config::ip::{Address, parse_address, parse_network};
use ai_intervention_agent::config::network as net;
use aiia_contract::vectors::{self, Replay};
use serde_json::{Value, json};

fn list<'a>(value: &'a Value, what: &str) -> &'a [Value] {
    value
        .as_array()
        .unwrap_or_else(|| panic!("vector set {what} is missing"))
}

fn items(value: &Value) -> Vec<Value> {
    value.as_array().cloned().unwrap_or_default()
}

fn strings(values: Vec<String>) -> Value {
    json!(values)
}

#[test]
fn addresses_and_networks_match_python() {
    let data = vectors::load("config_network").expect("load vectors");
    let mut replay = Replay::new();
    for case in list(&data["ip_parse"], "ip_parse") {
        let text = case["in"].as_str().expect("text");
        let address = match parse_address(text) {
            None => Value::Null,
            Some(address) => {
                let version = if matches!(address, Address::V4(_)) {
                    4
                } else {
                    6
                };
                let mapped = address
                    .ipv4_mapped()
                    .map(|bits| Address::V4(bits).to_string());
                json!({"str": address.to_string(), "version": version, "mapped": mapped})
            }
        };
        replay.check("ip_address", &case["in"], &address, &case["address"]);
        let network = parse_network(text).map_or(Value::Null, |n| json!(n.to_string()));
        replay.check("ip_network", &case["in"], &network, &case["network"]);
    }
    replay.finish("config_network addresses");
}

#[test]
fn validators_match_python() {
    let data = vectors::load("config_network").expect("load vectors");
    let sets = &data["validators"];
    let mut replay = Replay::new();

    for case in list(&sets["validate_auto_resubmit_timeout"], "timeout") {
        let value = case["in"].as_i64().expect("an integer");
        let got = json!(net::validate_auto_resubmit_timeout(value));
        replay.check(
            "validate_auto_resubmit_timeout",
            &case["in"],
            &got,
            &case["out"],
        );
    }
    for case in list(&sets["parse_bind_interface"], "parse_bind_interface") {
        let got = json!(net::parse_bind_interface(&case["in"]));
        replay.check("parse_bind_interface", &case["in"], &got, &case["out"]);
    }
    for case in list(&sets["validate_bind_interface"], "validate_bind_interface") {
        let got = json!(net::validate_bind_interface(&case["in"]));
        replay.check("validate_bind_interface", &case["in"], &got, &case["out"]);
    }
    for case in list(&sets["validate_network_cidr"], "validate_network_cidr") {
        let got = json!(net::validate_network_cidr(&case["in"]));
        replay.check("validate_network_cidr", &case["in"], &got, &case["out"]);
    }
    for case in list(&sets["normalize_one"], "normalize_one") {
        let got = strings(net::normalize_ip_entries(&[case["in"].clone()], "f"));
        replay.check("normalize_ip_entries one", &case["in"], &got, &case["out"]);
    }
    for case in list(&sets["unusable_one"], "unusable_one") {
        let got = json!(net::unusable_ip_entries(&[case["in"].clone()]));
        replay.check("unusable_ip_entries one", &case["in"], &got, &case["out"]);
    }
    for case in list(&sets["normalize_ip_entries"], "normalize_ip_entries") {
        let got = strings(net::normalize_ip_entries(&items(&case["in"]), "f"));
        replay.check("normalize_ip_entries", &case["in"], &got, &case["out"]);
    }
    for case in list(&sets["unusable_ip_entries"], "unusable_ip_entries") {
        let got = json!(net::unusable_ip_entries(&items(&case["in"])));
        replay.check("unusable_ip_entries", &case["in"], &got, &case["out"]);
    }
    for case in list(&sets["validate_allowed_networks"], "allowed") {
        let got = strings(net::validate_allowed_networks(&case["in"], None));
        replay.check("validate_allowed_networks", &case["in"], &got, &case["out"]);
    }
    for case in list(
        &sets["validate_allowed_networks_loopback"],
        "allowed loopback",
    ) {
        let got = strings(net::validate_allowed_networks(
            &case["in"],
            Some(&net::LOOPBACK_ALLOWED_NETWORKS),
        ));
        replay.check(
            "validate_allowed_networks loopback",
            &case["in"],
            &got,
            &case["out"],
        );
    }
    for case in list(&sets["validate_blocked_ips"], "blocked") {
        let got = strings(net::validate_blocked_ips(&case["in"]));
        replay.check("validate_blocked_ips", &case["in"], &got, &case["out"]);
    }
    for case in list(&sets["blocked_ips_problem"], "blocked_ips_problem") {
        let got = json!(net::blocked_ips_problem(&case["in"]));
        replay.check("blocked_ips_problem", &case["in"], &got, &case["out"]);
    }
    for case in list(&sets["validate_trusted_hosts"], "trusted_hosts") {
        let got = strings(net::validate_trusted_hosts(&case["in"]));
        replay.check("validate_trusted_hosts", &case["in"], &got, &case["out"]);
    }
    for case in list(&sets["validate_trusted_proxy_hops"], "trusted_proxy_hops") {
        let got = json!(net::validate_trusted_proxy_hops(&case["in"]));
        replay.check(
            "validate_trusted_proxy_hops",
            &case["in"],
            &got,
            &case["out"],
        );
    }
    replay.finish("config_network validators");
}

#[test]
fn constants_match_python() {
    let data = vectors::load("config_network").expect("load vectors");
    let constants = &data["constants"];
    let mut valid = net::VALID_BIND_INTERFACES.to_vec();
    valid.sort_unstable();
    assert_eq!(constants["VALID_BIND_INTERFACES"], json!(valid));
    assert_eq!(
        constants["DEFAULT_BIND_INTERFACE"],
        json!(net::DEFAULT_BIND_INTERFACE)
    );
    assert_eq!(
        constants["LOOPBACK_ALLOWED_NETWORKS"],
        json!(net::LOOPBACK_ALLOWED_NETWORKS)
    );
    assert_eq!(
        constants["DEFAULT_ALLOWED_NETWORKS"],
        json!(net::DEFAULT_ALLOWED_NETWORKS)
    );
    assert_eq!(
        constants["DEFAULT_TRUSTED_PROXY_HOPS"],
        json!(net::DEFAULT_TRUSTED_PROXY_HOPS)
    );
    assert_eq!(
        constants["MAX_TRUSTED_PROXY_HOPS"],
        json!(net::MAX_TRUSTED_PROXY_HOPS)
    );
}

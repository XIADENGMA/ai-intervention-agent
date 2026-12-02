//! Replays `contract/vectors/config_netsec.json.gz`, recorded from the `network_security` rules of
//! `config_modules/network_security.py` and `web_ui_validators.py`.

use ai_intervention_agent::config::isofmt::fromisoformat_is_valid;
use ai_intervention_agent::config::netsec;
use ai_intervention_agent::config::network::validate_network_security_config;
use aiia_contract::vectors::{self, Replay};
use serde_json::{Value, json};

fn list<'a>(value: &'a Value, what: &str) -> &'a [Value] {
    value
        .as_array()
        .unwrap_or_else(|| panic!("vector set {what} is missing"))
}

#[test]
fn sections_match_python() {
    let data = vectors::load("config_netsec").expect("load vectors");
    let mut replay = Replay::new();
    for case in list(&data["validate_network_security_config"], "web_ui validate") {
        let got = Value::Object(validate_network_security_config(&case["in"]));
        replay.check(
            "validate_network_security_config",
            &case["in"],
            &got,
            &case["out"],
        );
    }
    for case in list(&data["manager_network_security"], "manager validate") {
        let got = Value::Object(netsec::validate_network_security(&case["in"]));
        replay.check("manager network_security", &case["in"], &got, &case["out"]);
    }
    replay.finish("config_netsec sections");
}

#[test]
fn token_and_flag_rules_match_python() {
    let data = vectors::load("config_netsec").expect("load vectors");
    let mut replay = Replay::new();
    for case in list(&data["clean_api_token"], "clean_api_token") {
        let got = json!(netsec::clean_api_token(&case["in"]));
        replay.check("clean_api_token", &case["in"], &got, &case["out"]);
    }
    for case in list(&data["clean_token_rotated_at"], "clean_token_rotated_at") {
        let got = json!(netsec::clean_token_rotated_at(&case["in"]));
        replay.check("clean_token_rotated_at", &case["in"], &got, &case["out"]);
    }
    for case in list(&data["manager_coerce_bool"], "manager_coerce_bool") {
        let value = &case["in"][0];
        let default = case["in"][1].as_bool().expect("a bool default");
        let got = json!(netsec::manager_coerce_bool(value, default));
        replay.check("manager_coerce_bool", &case["in"], &got, &case["out"]);
    }
    replay.finish("config_netsec rules");
}

#[test]
fn iso_time_stamps_match_python() {
    let data = vectors::load("config_netsec").expect("load vectors");
    let mut replay = Replay::new();
    for case in list(&data["fromisoformat"], "fromisoformat") {
        let text = case["in"].as_str().expect("text");
        let got = json!(fromisoformat_is_valid(text));
        replay.check("fromisoformat", &case["in"], &got, &case["out"]);
    }
    replay.finish("config_netsec fromisoformat");
}

#[test]
fn unreadable_section_fails_closed() {
    let closed = netsec::network_security_when_unreadable(None);
    assert_eq!(closed["bind_interface"], json!("127.0.0.1"));
    assert_eq!(
        closed["allowed_networks"],
        json!(["127.0.0.0/8", "::1/128"])
    );
    assert_eq!(closed["blocked_ips"], json!([]));
    let last = validate_network_security_config(&json!({"blocked_ips": ["10.0.0.5"]}));
    assert_eq!(
        netsec::network_security_when_unreadable(Some(&last)),
        last,
        "a section that was read before stays in force"
    );
}

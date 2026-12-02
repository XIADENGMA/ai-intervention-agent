//! Replays `contract/vectors/web_access.json.gz`, recorded from `web_ui_security.py` and
//! `web_ui_auth.py`.

use ai_intervention_agent::config::NetworkSecurityConfig;
use ai_intervention_agent::web::access::{
    AccessPolicy, bind_host_is_loopback, bind_host_is_wildcard, carries_forwarding_headers,
    is_loopback_address, normalize_ip_entries, parse_forwarded_for, proxy_hides_the_visitor,
    proxy_says_https, request_client_ip, validate_allowed_networks, validate_trusted_proxy_hops,
};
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

fn hops(case: &Value) -> u8 {
    validate_trusted_proxy_hops(case["hops"].as_i64().expect("hops"))
}

fn strings(value: &Value) -> Vec<String> {
    value
        .as_array()
        .expect("list")
        .iter()
        .map(|v| v.as_str().expect("text").to_owned())
        .collect()
}

#[test]
fn forwarded_for_takes_the_entry_the_proxies_agree_on() {
    let data = vectors::load("web_access").expect("load vectors");
    let mut replay = Replay::new();
    for case in cases(&data, "forwarded_for") {
        // The recorder passes the hops straight to `_parse_forwarded_for`, which has no checks.
        // A negative number trusts nothing, like zero.
        let raw = case["hops"].as_i64().expect("hops");
        let got = parse_forwarded_for(&text(case, "header"), u8::try_from(raw).unwrap_or(0));
        replay.check("_parse_forwarded_for", case, &json!(got), &case["out"]);
    }
    replay.finish("web_access forwarded_for");
}

#[test]
fn client_ip_is_the_connection_or_the_visitor_a_local_proxy_names() {
    let data = vectors::load("web_access").expect("load vectors");
    let mut replay = Replay::new();
    for case in cases(&data, "client_ip") {
        let got = request_client_ip(&text(case, "remote"), &text(case, "xff"), hops(case));
        replay.check("_get_request_client_ip", case, &json!(got), &case["out"]);
    }
    replay.finish("web_access client_ip");
}

fn section(case: &Value) -> NetworkSecurityConfig {
    NetworkSecurityConfig {
        allowed_networks: strings(&case["allowed"]),
        blocked_ips: strings(&case["blocked"]),
        access_control_enabled: case["enabled"].as_bool().unwrap_or(true),
        ..NetworkSecurityConfig::default()
    }
}

#[test]
fn access_lists_are_written_the_canonical_way() {
    let data = vectors::load("web_access").expect("load vectors");
    let mut replay = Replay::new();
    for case in cases(&data, "lists") {
        let got = json!({
            "allowed": validate_allowed_networks(&strings(&case["allowed"])),
            "blocked": normalize_ip_entries(&strings(&case["blocked"])),
        });
        replay.check("validate_network_security_config", case, &got, &case["out"]);
    }
    replay.finish("web_access lists");
}

#[test]
fn the_access_list_decides_like_is_ip_allowed() {
    let data = vectors::load("web_access").expect("load vectors");
    let mut replay = Replay::new();
    for case in cases(&data, "allowed") {
        let policy = AccessPolicy::from_config(&section(case));
        let got = json!(policy.is_ip_allowed(&text(case, "client")));
        replay.check("_is_ip_allowed", case, &got, &case["out"]);
    }
    replay.finish("web_access allowed");
}

#[test]
fn a_local_proxy_vouches_for_https_only_from_the_right_entry() {
    let data = vectors::load("web_access").expect("load vectors");
    let mut replay = Replay::new();
    for case in cases(&data, "https") {
        let got = proxy_says_https(&text(case, "remote"), hops(case), &text(case, "proto"));
        replay.check("_proxy_says_https", case, &json!(got), &case["out"]);
    }
    replay.finish("web_access https");
}

#[test]
fn a_proxy_without_forwarded_for_hides_the_visitor() {
    let data = vectors::load("web_access").expect("load vectors");
    let mut replay = Replay::new();
    for case in cases(&data, "hides") {
        let names = strings(&case["names"]);
        let got = proxy_hides_the_visitor(
            &text(case, "remote"),
            hops(case),
            carries_forwarding_headers(names.iter().map(String::as_str)),
            &text(case, "xff"),
        );
        replay.check("_proxy_hides_the_visitor", case, &json!(got), &case["out"]);
    }
    replay.finish("web_access hides");
}

#[test]
fn bind_hosts_are_read_the_way_the_wall_reads_them() {
    let data = vectors::load("web_access").expect("load vectors");
    let mut replay = Replay::new();
    for case in cases(&data, "bind_hosts") {
        let host = text(case, "host");
        let got = json!({
            "host": host,
            "loopback": bind_host_is_loopback(&host),
            "wildcard": bind_host_is_wildcard(&host),
            "address_loopback": is_loopback_address(&host),
        });
        replay.check("bind host", &case["host"], &got, case);
    }
    replay.finish("web_access bind_hosts");
}

#[test]
fn forwarding_headers_are_found_by_name() {
    let data = vectors::load("web_access").expect("load vectors");
    let mut replay = Replay::new();
    for case in cases(&data, "forwarding_names") {
        let names = strings(&case["names"]);
        let got = carries_forwarding_headers(names.iter().map(String::as_str));
        replay.check(
            "carries_forwarding_headers",
            &case["names"],
            &json!(got),
            &case["out"],
        );
    }
    replay.finish("web_access forwarding_names");
}

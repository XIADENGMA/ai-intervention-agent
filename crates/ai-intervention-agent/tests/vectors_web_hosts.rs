//! Replays `contract/vectors/web_hosts.json.gz`, recorded from `web_ui_security.py`, Werkzeug and
//! `urllib.parse`.

use std::sync::Arc;

use ai_intervention_agent::web::hosts::{
    NetworkCards, TrustedHosts, UntrustedHost, build_trusted_hosts, get_host, host_is_trusted,
    is_digit, is_network_card_address, normalize_mdns_hostname, normalize_trusted_host_candidate,
    this_computer_hosts,
};
use ai_intervention_agent::web::urlsplit::urlsplit;
use aiia_contract::vectors::{self, Replay};
use serde_json::{Value, json};

struct FakeCards(Vec<String>);

impl NetworkCards for FakeCards {
    fn addresses(&self) -> Vec<String> {
        self.0.clone()
    }
}

/// The fake `psutil.net_if_addrs` of the recorder also lists a hardware address, which the family
/// check skips. The Rust trait only ever sees IP addresses, so the list here has those alone.
fn cards(value: &Value) -> Arc<dyn NetworkCards> {
    Arc::new(FakeCards(strings(value)))
}

fn strings(value: &Value) -> Vec<String> {
    value
        .as_array()
        .expect("list")
        .iter()
        .map(|v| v.as_str().expect("text").to_owned())
        .collect()
}

fn text(case: &Value, key: &str) -> String {
    case[key].as_str().expect("text").to_owned()
}

fn cases<'a>(data: &'a Value, name: &str) -> &'a [Value] {
    data[name]
        .as_array()
        .unwrap_or_else(|| panic!("vector set {name} is missing"))
}

fn built(case: &Value) -> TrustedHosts {
    build_trusted_hosts(
        &text(case, "host"),
        &text(case, "mdns"),
        &text(case, "external"),
        &strings(&case["configured"]),
        cards(case.get("cards").unwrap_or(&json!([]))),
    )
}

#[test]
fn isdigit_matches_python_for_every_code_point() {
    let data = vectors::load("web_hosts").expect("load vectors");
    let ranges: Vec<(u32, u32)> = cases(&data, "isdigit")
        .iter()
        .map(|r| {
            (
                r[0].as_u64().expect("first") as u32,
                r[1].as_u64().expect("last") as u32,
            )
        })
        .collect();
    let mut wrong = Vec::new();
    for code in 0..=0x10FFFF_u32 {
        let Some(c) = char::from_u32(code) else {
            continue;
        };
        let expected = ranges
            .iter()
            .any(|&(first, last)| (first..=last).contains(&code));
        if is_digit(c) != expected {
            wrong.push(format!("U+{code:04X}"));
        }
    }
    assert!(wrong.is_empty(), "is_digit differs for {}", wrong.join(" "));
}

#[test]
fn urlsplit_cuts_and_refuses_like_python() {
    let data = vectors::load("web_hosts").expect("load vectors");
    let mut replay = Replay::new();
    for case in cases(&data, "urlsplit") {
        let got = match urlsplit(&text(case, "in")) {
            Err(_) => json!({ "err": true }),
            Ok(split) => {
                let port = match split.port() {
                    Ok(Some(port)) => json!(port),
                    Ok(None) => Value::Null,
                    Err(_) => json!("err"),
                };
                json!({
                    "scheme": split.scheme,
                    "netloc": split.netloc,
                    "hostname": split.hostname(),
                    "port": port,
                    "path": split.path,
                    "query": split.query,
                })
            }
        };
        replay.check("urlsplit", &case["in"], &got, &case["out"]);
    }
    replay.finish("web_hosts urlsplit");
}

#[test]
fn candidates_are_written_like_the_python_check_writes_them() {
    let data = vectors::load("web_hosts").expect("load vectors");
    let mut replay = Replay::new();
    for case in cases(&data, "candidates") {
        let got = json!(normalize_trusted_host_candidate(&text(case, "in")));
        replay.check(
            "_normalize_trusted_host_candidate",
            &case["in"],
            &got,
            &case["out"],
        );
    }
    replay.finish("web_hosts candidates");
}

#[test]
fn mdns_names_are_normalized() {
    let data = vectors::load("web_hosts").expect("load vectors");
    let mut replay = Replay::new();
    for case in cases(&data, "mdns") {
        let got = json!(normalize_mdns_hostname(&text(case, "in")));
        replay.check("normalize_mdns_hostname", &case["in"], &got, &case["out"]);
    }
    replay.finish("web_hosts mdns");
}

#[test]
fn the_trusted_list_is_built_like_build_trusted_hosts() {
    let data = vectors::load("web_hosts").expect("load vectors");
    let mut replay = Replay::new();
    for case in cases(&data, "build") {
        let hosts = built(case);
        let got = json!({ "names": hosts.names(), "this_computer": hosts.this_computer() });
        replay.check("build_trusted_hosts", case, &got, &case["out"]);
    }
    replay.finish("web_hosts build");
}

#[test]
fn host_headers_are_trusted_like_werkzeug_trusts_them() {
    let data = vectors::load("web_hosts").expect("load vectors");
    let mut replay = Replay::new();
    for case in cases(&data, "trusted") {
        let hosts = built(case);
        let got = json!(host_is_trusted(&text(case, "header"), &hosts));
        replay.check("host_is_trusted", case, &got, &case["out"]);
    }
    replay.finish("web_hosts trusted");
}

#[test]
fn the_request_host_comes_from_the_header_or_the_server_like_get_host() {
    let data = vectors::load("web_hosts").expect("load vectors");
    let mut replay = Replay::new();
    for case in cases(&data, "get_host") {
        let hosts = built(case);
        let header = case["header"].as_str();
        let server_name = case["server"][0].as_str().expect("name").to_owned();
        let server_port = case["server"][1].as_u64().expect("port") as u16;
        let got = match get_host(header, (&server_name, server_port), &hosts) {
            Ok(host) => json!(host),
            Err(UntrustedHost(_)) => json!({ "err": "untrusted" }),
        };
        replay.check("get_host", case, &got, &case["out"]);
    }
    replay.finish("web_hosts get_host");
}

#[test]
fn network_card_addresses_are_spelled_as_hosts() {
    let data = vectors::load("web_hosts").expect("load vectors");
    let mut replay = Replay::new();
    for case in cases(&data, "cards") {
        let list = cards(&case["cards"]);
        let got = json!(this_computer_hosts(list.as_ref()));
        replay.check("this_computer_hosts", &case["cards"], &got, &case["hosts"]);
        for check in case["checks"].as_array().expect("checks") {
            let got = json!(is_network_card_address(
                &text(check, "value"),
                list.as_ref()
            ));
            replay.check("is_network_card_address", check, &got, &check["out"]);
        }
    }
    replay.finish("web_hosts cards");
}

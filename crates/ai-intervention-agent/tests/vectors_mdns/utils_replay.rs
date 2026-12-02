//! `contract/vectors/mdns_utils.json.gz`: the setting readers, the interface name rules, the
//! choice of the address to publish, the record, and `repr`.

use std::collections::BTreeSet;

use ai_intervention_agent::service::mdns::fakes::ScriptedNetwork;
use ai_intervention_agent::service::mdns::pyrepr::{is_printable, py_repr};
use ai_intervention_agent::service::mdns::utils::{
    default_route_ipv4, is_primary_interface, is_probably_virtual_interface,
    is_tunnel_or_system_interface, list_non_loopback_ipv4,
};
use ai_intervention_agent::service::mdns::{
    MDNS_DEFAULT_HOSTNAME, MDNS_FROZEN_GAP_SECONDS, MDNS_MIN_REFRESH_SPACING_SECONDS,
    MDNS_QUIET_AFTER_FAILURES, MDNS_RETRY_FIRST_SECONDS, MDNS_RETRY_MAX_SECONDS,
    MDNS_SERVICE_TYPE_HTTP, MDNS_WATCH_INTERVAL_SECONDS, ServiceRecord, detect_best_publish_ipv4,
    mdns_auto_refresh, mdns_enabled, network_addresses, normalize_mdns_hostname,
};
use aiia_contract::vectors::{self, Replay};
use serde_json::{Value, json};

use super::support::{cards_from_json, cases, record_to_json, text};

fn load() -> Value {
    vectors::load("mdns_utils").expect("load the mdns_utils vectors")
}

#[test]
fn constants_match_python() {
    let data = load();
    let ours = [
        ("MDNS_DEFAULT_HOSTNAME", json!(MDNS_DEFAULT_HOSTNAME)),
        ("MDNS_SERVICE_TYPE_HTTP", json!(MDNS_SERVICE_TYPE_HTTP)),
        (
            "MDNS_WATCH_INTERVAL_SECONDS",
            json!(MDNS_WATCH_INTERVAL_SECONDS),
        ),
        ("MDNS_FROZEN_GAP_SECONDS", json!(MDNS_FROZEN_GAP_SECONDS)),
        (
            "MDNS_MIN_REFRESH_SPACING_SECONDS",
            json!(MDNS_MIN_REFRESH_SPACING_SECONDS),
        ),
        ("MDNS_RETRY_FIRST_SECONDS", json!(MDNS_RETRY_FIRST_SECONDS)),
        ("MDNS_RETRY_MAX_SECONDS", json!(MDNS_RETRY_MAX_SECONDS)),
        (
            "MDNS_QUIET_AFTER_FAILURES",
            json!(MDNS_QUIET_AFTER_FAILURES),
        ),
    ];
    let recorded = data["constants"].as_object().expect("constants");
    assert_eq!(recorded.len(), ours.len(), "a constant is not checked");
    let mut replay = Replay::new();
    for (name, value) in &ours {
        replay.check("constant", &json!(name), value, &recorded[*name]);
    }
    replay.finish("mdns_utils constants");
}

#[test]
fn settings_are_read_like_python() {
    let data = load();
    let mut replay = Replay::new();
    for case in cases(&data, "enabled") {
        let host = text(&case["host"], "host");
        let got = json!(mdns_enabled(&case["value"], host));
        replay.check("mdns_enabled", case, &got, &case["out"]);
    }
    for case in cases(&data, "auto_refresh") {
        let got = json!(mdns_auto_refresh(&case["value"]));
        replay.check("mdns_auto_refresh", case, &got, &case["out"]);
    }
    for case in cases(&data, "hostname") {
        let got = json!(normalize_mdns_hostname(&case["value"]));
        replay.check("normalize_mdns_hostname", case, &got, &case["out"]);
    }
    replay.finish("mdns_utils settings");
}

#[test]
fn interface_names_are_classified_like_python() {
    let data = load();
    let mut replay = Replay::new();
    for case in cases(&data, "interface_names") {
        let name = text(&case["name"], "name");
        let got = json!({
            "name": name,
            "tunnel_or_system": is_tunnel_or_system_interface(name),
            "virtual": is_probably_virtual_interface(name),
            "primary": is_primary_interface(name),
        });
        replay.check("interface name", &case["name"], &got, case);
    }
    replay.finish("mdns_utils interface names");
}

#[test]
fn the_default_route_is_checked_like_python() {
    let data = load();
    let mut replay = Replay::new();
    for case in cases(&data, "route") {
        let network =
            ScriptedNetwork::new(Vec::new(), case["reported"].as_str().map(str::to_owned));
        let got = json!(default_route_ipv4(&network));
        replay.check("default route", &case["reported"], &got, &case["out"]);
    }
    replay.finish("mdns_utils route");
}

#[test]
fn the_address_to_publish_is_chosen_like_python() {
    let data = load();
    let mut replay = Replay::new();
    for case in cases(&data, "detect") {
        let network = ScriptedNetwork::new(
            cards_from_json(&case["cards"]),
            case["route"].as_str().map(str::to_owned),
        );
        network.fail_cards_from(
            case["fail_from"]
                .as_u64()
                .map(|read| usize::try_from(read).expect("a small read count")),
        );
        let bind = text(&case["bind"], "bind");
        let mut run = |name: &str, call: &dyn Fn() -> Value| {
            network.reset_calls();
            let out = call();
            let got = json!({"out": out, "calls": network.calls()});
            replay.check(name, &case["cards"], &got, &case[name]);
        };
        run("physical", &|| {
            json!(list_non_loopback_ipv4(&network, true))
        });
        run("everything", &|| {
            json!(list_non_loopback_ipv4(&network, false))
        });
        run("addresses", &|| json!(network_addresses(&network)));
        run("detect", &|| {
            json!(detect_best_publish_ipv4(bind, &network))
        });
    }
    replay.finish("mdns_utils detect");
}

#[test]
fn the_record_is_built_and_refused_like_zeroconf() {
    let data = load();
    let mut replay = Replay::new();
    for case in cases(&data, "records") {
        let built = ServiceRecord::new(
            text(&case["service_name"], "service_name"),
            text(&case["hostname"], "hostname"),
            text(&case["publish_ip"], "publish_ip"),
            u16::try_from(case["port"].as_u64().expect("port")).expect("a port"),
        );
        let (key, got) = match built {
            Ok(record) => ("record", record_to_json(&record)),
            Err(error) => ("error", json!(error.to_string())),
        };
        let want = case.get(key).unwrap_or(&Value::Null);
        replay.check("service record", case, &got, want);
    }
    replay.finish("mdns_utils records");
}

#[test]
fn text_is_quoted_like_python_repr() {
    let data = load();
    let mut replay = Replay::new();
    for case in cases(&data, "repr_strings") {
        let got = json!(py_repr(text(&case["value"], "value")));
        replay.check("repr", &case["value"], &got, &case["out"]);
    }
    replay.finish("mdns_utils repr");
}

fn code_points(data: &Value, name: &str) -> BTreeSet<u32> {
    cases(data, name)
        .iter()
        .flat_map(|range| {
            let first = u32::try_from(range[0].as_u64().expect("first")).expect("a code point");
            let last = u32::try_from(range[1].as_u64().expect("last")).expect("a code point");
            first..=last
        })
        .collect()
}

#[test]
fn printable_characters_match_python_for_every_code_point() {
    let data = load();
    let nonprintable = code_points(&data, "repr_nonprintable");
    let unassigned = code_points(&data, "repr_unassigned");
    let mut bad = Vec::new();
    for code in 0..=0x10_ffff_u32 {
        let Some(c) = char::from_u32(code) else {
            continue;
        };
        // A newer Unicode than Python's may have assigned a character. Skip what Python does
        // not know.
        if unassigned.contains(&code) {
            continue;
        }
        let python_prints = !nonprintable.contains(&code);
        if is_printable(c) != python_prints {
            bad.push(format!("is_printable(U+{code:04X})"));
        }
    }
    assert!(
        bad.is_empty(),
        "{} differ from Python, first: {:?}",
        bad.len(),
        &bad[..bad.len().min(10)]
    );
}

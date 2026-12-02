//! Validation of the network settings. A port of `web_ui_validators.py`.
//!
//! One place decides whether an IP address or a network of a list is valid and how it is
//! written. The access control of the Web UI uses these functions, and so does the config
//! manager when it reads or saves `network_security`. The two sides share one rule, so the rules
//! cannot drift apart.

use std::collections::HashSet;

use serde_json::{Map, Value};

use super::ip::{Address, parse_address, parse_network};
use super::pyrepr::{py_truthy, py_type_name};
use crate::constants::{AUTO_RESUBMIT_TIMEOUT_MAX, AUTO_RESUBMIT_TIMEOUT_MIN};
use crate::pycompat::strip;

pub const VALID_BIND_INTERFACES: [&str; 5] = ["0.0.0.0", "127.0.0.1", "localhost", "::1", "::"];

/// The Web UI listens on this machine only, unless the file says another address.
pub const DEFAULT_BIND_INTERFACE: &str = "127.0.0.1";

/// What an empty or fully invalid allow list becomes: loopback only. A broken config should
/// lock out remote access, not widen it.
pub const LOOPBACK_ALLOWED_NETWORKS: [&str; 2] = ["127.0.0.0/8", "::1/128"];

pub const DEFAULT_ALLOWED_NETWORKS: [&str; 5] = [
    "127.0.0.0/8",
    "::1/128",
    "192.168.0.0/16",
    "10.0.0.0/8",
    "172.16.0.0/12",
];

/// The position in `X-Forwarded-For`, counted from the right, of the client. 0 trusts no such
/// header. 1 is one proxy, the most common case.
pub const DEFAULT_TRUSTED_PROXY_HOPS: i64 = 1;
pub const MAX_TRUSTED_PROXY_HOPS: i64 = 8;

fn strings(list: &[&str]) -> Vec<String> {
    list.iter().map(|entry| (*entry).to_owned()).collect()
}

/// `validate_auto_resubmit_timeout`: zero and below turn the countdown off, the rest is clamped
/// to the limits.
pub fn validate_auto_resubmit_timeout(value: i64) -> i64 {
    if value <= 0 {
        return 0;
    }
    super::utils::clamp_value(
        value,
        AUTO_RESUBMIT_TIMEOUT_MIN,
        AUTO_RESUBMIT_TIMEOUT_MAX,
        "auto_resubmit_timeout",
        true,
    )
}

/// The listen address with white space removed, or `None` when it is not a special value or
/// an IP literal. No log line.
pub fn parse_bind_interface(value: &Value) -> Option<String> {
    let Value::String(text) = value else {
        return None;
    };
    let text = strip(text);
    if VALID_BIND_INTERFACES.contains(&text) || parse_address(text).is_some() {
        Some(text.to_owned())
    } else {
        None
    }
}

/// The listen address, or `127.0.0.1` when the value is not valid.
pub fn validate_bind_interface(value: &Value) -> String {
    let given = matches!(value, Value::String(text) if !text.is_empty());
    if !given {
        tracing::warn!("bind_interface is not a usable value, 127.0.0.1 is used");
        return DEFAULT_BIND_INTERFACE.to_owned();
    }
    match parse_bind_interface(value) {
        None => {
            tracing::warn!("bind_interface is not valid, 127.0.0.1 is used");
            DEFAULT_BIND_INTERFACE.to_owned()
        }
        Some(parsed) => {
            if parsed == "0.0.0.0" {
                tracing::info!("bind_interface is 0.0.0.0, all network interfaces listen");
            } else if !VALID_BIND_INTERFACES.contains(&parsed.as_str()) {
                tracing::info!("bind_interface is a custom address: {parsed}");
            }
            parsed
        }
    }
}

/// Whether a text is an IP address or a CIDR network.
pub fn validate_network_cidr(value: &Value) -> bool {
    let Value::String(text) = value else {
        return false;
    };
    if text.is_empty() {
        return false;
    }
    if text.contains('/') {
        parse_network(text).is_some()
    } else {
        parse_address(text).is_some()
    }
}

/// An address as text, with an IPv4-mapped IPv6 address written as IPv4.
fn normalize_ip_str(text: &str) -> Option<String> {
    let address = parse_address(text)?;
    Some(match address.ipv4_mapped() {
        Some(mapped) => Address::V4(mapped).to_string(),
        None => address.to_string(),
    })
}

/// One entry of a list in its canonical spelling. A single address that is IPv4-mapped is
/// written as IPv4, because the access check does the same to the client address. A network
/// has its host bits cleared: `10.0.0.5/8` is `10.0.0.0/8`.
fn canonical_ip_entry(entry: &str) -> Option<String> {
    if entry.contains('/') {
        parse_network(entry).map(|network| network.to_string())
    } else {
        normalize_ip_str(entry)
    }
}

/// What a list entry is: its canonical spelling, `""` for white space (skipped without a
/// word), `None` when it is not a string or not an address or network.
fn judge_ip_entry(item: &Value) -> Option<String> {
    let Value::String(text) = item else {
        return None;
    };
    let text = strip(text);
    if text.is_empty() {
        return Some(String::new());
    }
    canonical_ip_entry(text)
}

/// A list such as `allowed_networks` or `blocked_ips` as canonical strings without duplicates,
/// in the order given. White space is removed and blank entries are skipped. An entry that is
/// not a string or not an address or network is skipped with a warning that names `field` and
/// the position.
pub fn normalize_ip_entries(items: &[Value], field: &str) -> Vec<String> {
    let mut valid = Vec::new();
    let mut seen = HashSet::new();
    for (index, item) in items.iter().enumerate() {
        match judge_ip_entry(item) {
            None => tracing::warn!("{field}: entry {} is not valid and is ignored", index + 1),
            Some(canonical) => {
                if !canonical.is_empty() && seen.insert(canonical.clone()) {
                    valid.push(canonical);
                }
            }
        }
    }
    valid
}

/// The positions, from 0, of the entries that [`normalize_ip_entries`] drops with a warning.
/// Positions only: a bad entry may be a token pasted in the wrong place.
pub fn unusable_ip_entries(items: &[Value]) -> Vec<usize> {
    items
        .iter()
        .enumerate()
        .filter(|(_, item)| judge_ip_entry(item).is_none())
        .map(|(index, _)| index)
        .collect()
}

/// `allowed_networks` validated: canonical, no duplicates. An empty list or one that has no
/// valid entry lets loopback in and nothing else. A value that is not a list becomes
/// `non_list_fallback`, which is [`DEFAULT_ALLOWED_NETWORKS`] when it is `None`. The config
/// manager passes [`LOOPBACK_ALLOWED_NETWORKS`]: a file that has a string here must not open the
/// whole private network.
pub fn validate_allowed_networks(
    networks: &Value,
    non_list_fallback: Option<&[&str]>,
) -> Vec<String> {
    let Value::Array(items) = networks else {
        let fallback = strings(non_list_fallback.unwrap_or(&DEFAULT_ALLOWED_NETWORKS));
        tracing::warn!("allowed_networks is not a list, {fallback:?} is used");
        return fallback;
    };
    let valid = normalize_ip_entries(items, "allowed_networks");
    if valid.is_empty() {
        if !items.is_empty() {
            tracing::warn!("no entry of allowed_networks is valid, loopback only is used");
        }
        return strings(&LOOPBACK_ALLOWED_NETWORKS);
    }
    valid
}

/// `blocked_ips` validated. A value that is not a list is an empty list.
pub fn validate_blocked_ips(ips: &Value) -> Vec<String> {
    match ips {
        Value::Array(items) => normalize_ip_entries(items, "blocked_ips"),
        Value::Null => Vec::new(),
        _ => {
            tracing::warn!("blocked_ips is not a list and is ignored");
            Vec::new()
        }
    }
}

/// A sentence about what in `blocked_ips` [`validate_blocked_ips`] would drop, or `None` when
/// nothing. A dropped entry of the block list lets that address in, so the reader of the config
/// file does not take such a section as a usable one. Not given, an empty list and blank entries
/// are no problem. The text has types and positions and no content.
pub fn blocked_ips_problem(ips: &Value) -> Option<String> {
    let items = match ips {
        Value::Null => return None,
        Value::Array(items) => items,
        other => {
            return Some(format!(
                "不是列表（实际类型 {}），要写成 blocked_ips = [\"10.0.0.5\", \"192.168.9.0/24\"]",
                py_type_name(other)
            ));
        }
    };
    let bad = unusable_ip_entries(items);
    if bad.is_empty() {
        return None;
    }
    let shown: Vec<String> = bad.iter().take(5).map(|i| (i + 1).to_string()).collect();
    let where_ = shown.join("、");
    let lead = if bad.len() <= 5 {
        format!("第 {where_} 项")
    } else {
        format!("第 {where_} 项等共 {} 项", bad.len())
    };
    Some(format!(
        "{lead}不是 IP 地址或网段（名单共 {} 项）",
        items.len()
    ))
}

/// `trusted_hosts` validated: names as written, without white space at the ends, without
/// duplicates. Entries with `*`, with a leading dot, blank ones and non-strings are skipped.
pub fn validate_trusted_hosts(hosts: &Value) -> Vec<String> {
    let Value::Array(items) = hosts else {
        if !hosts.is_null() {
            tracing::warn!("trusted_hosts is not a list and is ignored");
        }
        return Vec::new();
    };
    let mut valid = Vec::new();
    let mut seen = HashSet::new();
    let mut invalid = 0_usize;
    for host in items {
        let Value::String(text) = host else {
            invalid += 1;
            continue;
        };
        let stripped = strip(text);
        if stripped.is_empty() || stripped.contains('*') || stripped.starts_with('.') {
            invalid += 1;
            continue;
        }
        if seen.insert(stripped.to_owned()) {
            valid.push(stripped.to_owned());
        }
    }
    if invalid > 0 {
        tracing::warn!("{invalid} entries of trusted_hosts are not valid and are skipped");
    }
    valid
}

/// `trusted_proxy_hops`: an integer from 0 to [`MAX_TRUSTED_PROXY_HOPS`]. Not given is 1 and
/// silent. A bad value (a bool, a string, a fraction, out of range) is 1 with a warning.
pub fn validate_trusted_proxy_hops(value: &Value) -> i64 {
    if value.is_null() {
        return DEFAULT_TRUSTED_PROXY_HOPS;
    }
    if let Value::Number(number) = value
        && let Some(hops) = number.as_i64()
        && (0..=MAX_TRUSTED_PROXY_HOPS).contains(&hops)
    {
        return hops;
    }
    tracing::warn!(
        "network_security.trusted_proxy_hops must be an integer from 0 to {MAX_TRUSTED_PROXY_HOPS}, {DEFAULT_TRUSTED_PROXY_HOPS} is used"
    );
    DEFAULT_TRUSTED_PROXY_HOPS
}

/// `validate_network_security_config`: the section validated and cleaned. Only the keys below
/// are kept. The old name `enable_access_control` is read when the new one is missing, and
/// the value goes through Python's truth test.
pub fn validate_network_security_config(config: &Value) -> Map<String, Value> {
    let empty = Map::new();
    let map = config.as_object().unwrap_or(&empty);
    let default_networks: Value = Value::Array(
        DEFAULT_ALLOWED_NETWORKS
            .iter()
            .map(|network| Value::from(*network))
            .collect(),
    );
    let null = Value::Null;
    let access = map
        .get("access_control_enabled")
        .or_else(|| map.get("enable_access_control"))
        .unwrap_or(&Value::Bool(true))
        .clone();
    let to_array = |items: Vec<String>| Value::Array(items.into_iter().map(Value::from).collect());
    let mut validated = Map::new();
    validated.insert(
        "bind_interface".into(),
        Value::from(validate_bind_interface(
            map.get("bind_interface")
                .unwrap_or(&Value::from(DEFAULT_BIND_INTERFACE)),
        )),
    );
    validated.insert(
        "allowed_networks".into(),
        to_array(validate_allowed_networks(
            map.get("allowed_networks").unwrap_or(&default_networks),
            None,
        )),
    );
    validated.insert(
        "blocked_ips".into(),
        to_array(validate_blocked_ips(
            map.get("blocked_ips").unwrap_or(&null),
        )),
    );
    validated.insert(
        "trusted_hosts".into(),
        to_array(validate_trusted_hosts(
            map.get("trusted_hosts").unwrap_or(&null),
        )),
    );
    validated.insert(
        "trusted_proxy_hops".into(),
        Value::from(validate_trusted_proxy_hops(
            map.get("trusted_proxy_hops").unwrap_or(&null),
        )),
    );
    validated.insert(
        "access_control_enabled".into(),
        Value::Bool(py_truthy(&access)),
    );
    validated
}

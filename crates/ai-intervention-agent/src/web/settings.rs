//! A stand-in for the configuration loader, until the configuration slice brings the real one.
//!
//! The Web UI reads the `[network_security]`, `[web_ui]` and `[mdns]` sections on its requests, so
//! a server that starts must have them. This loader reads the TOML file that the environment
//! names. The `[network_security]` section is read key by key, with the rules of
//! `ConfigManager.get_network_security_config`, because the access checks depend on them. The other
//! sections are taken as they are and stay at their defaults when the values do not fit the types.
//! The loader does not clamp numbers, does not read environment overrides and does not watch the
//! file. The configuration slice does all of that and replaces this module.

use std::path::Path;

use serde::de::DeserializeOwned;
use serde_json::{Map, Number, Value};
use toml_edit::{DocumentMut, Item};

use crate::config::{Config, NetworkSecurityConfig};
use crate::pycompat;

use super::access::{
    DEFAULT_TRUSTED_PROXY_HOPS, LOOPBACK_ALLOWED_NETWORKS, validate_trusted_proxy_hops,
};
use super::auth::clean_api_token;
use super::net::canonical_ip_entry;

/// The variable that names the configuration file, as in the Python `config_manager`.
pub const CONFIG_FILE_ENV: &str = "AI_INTERVENTION_AGENT_CONFIG_FILE";

/// The configuration of the file that [`CONFIG_FILE_ENV`] names, or the defaults without one.
pub fn load_from_env() -> Config {
    match std::env::var_os(CONFIG_FILE_ENV) {
        Some(path) => load(Path::new(&path)),
        None => Config::default(),
    }
}

/// The configuration of a file. A file that cannot be read gives the most careful network
/// settings, as Python does when it has no earlier good copy.
pub fn load(path: &Path) -> Config {
    match std::fs::read_to_string(path) {
        Ok(text) => parse(&text),
        Err(error) => {
            tracing::warn!("could not read {}: {error}", path.display());
            let mut config = Config::default();
            if path.exists() {
                config.network_security = most_careful();
            }
            config
        }
    }
}

/// The configuration in `text`.
pub fn parse(text: &str) -> Config {
    let mut config = Config::default();
    let Ok(document) = text.parse::<DocumentMut>() else {
        tracing::error!("the configuration file is not valid TOML: only this computer is let in");
        config.network_security = most_careful();
        return config;
    };
    let root = table_to_json(document.as_table());
    section(&root, "notification", &mut config.notification);
    section(&root, "web_ui", &mut config.web_ui);
    section(&root, "mdns", &mut config.mdns);
    section(&root, "feedback", &mut config.feedback);
    config.network_security = network_security(root.get("network_security"));
    config
}

fn section<T: DeserializeOwned>(root: &Map<String, Value>, name: &str, target: &mut T) {
    let Some(value) = root.get(name) else {
        return;
    };
    match serde_json::from_value::<T>(value.clone()) {
        Ok(parsed) => *target = parsed,
        Err(error) => tracing::warn!("the [{name}] section does not fit: {error}"),
    }
}

/// What the Web UI does when it cannot trust the settings: only this computer gets in. Python
/// returns this when it has no good copy from an earlier read.
fn most_careful() -> NetworkSecurityConfig {
    NetworkSecurityConfig {
        allowed_networks: LOOPBACK_ALLOWED_NETWORKS.map(String::from).to_vec(),
        ..NetworkSecurityConfig::default()
    }
}

/// `get_network_security_config` for a section that the file may or may not have.
fn network_security(found: Option<&Value>) -> NetworkSecurityConfig {
    let defaults = NetworkSecurityConfig::default();
    let map = match found {
        None => return defaults,
        Some(Value::Object(map)) => map,
        // A section that is no table: the intent is unknown, so nothing may be opened up.
        Some(_) => return most_careful(),
    };
    // A block list that has an entry nobody can read cannot block that address, which would let
    // one more address in. The section is then treated as unreadable.
    if blocked_list_is_unreadable(map.get("blocked_ips")) {
        return most_careful();
    }
    let strings = |value: Option<&Value>| -> Option<Vec<String>> {
        match value {
            Some(Value::Array(items)) => Some(
                items
                    .iter()
                    .filter_map(|item| item.as_str().map(str::to_owned))
                    .collect(),
            ),
            _ => None,
        }
    };
    let access_control_enabled = coerce_bool(
        map.get("access_control_enabled")
            .or_else(|| map.get("enable_access_control")),
        defaults.access_control_enabled,
    );
    NetworkSecurityConfig {
        bind_interface: map
            .get("bind_interface")
            .and_then(Value::as_str)
            .map_or(defaults.bind_interface, str::to_owned),
        // Not a list: only this computer, because a typing slip must not open the network.
        allowed_networks: match map.get("allowed_networks") {
            None => defaults.allowed_networks,
            Some(value) => strings(Some(value))
                .unwrap_or_else(|| LOOPBACK_ALLOWED_NETWORKS.map(String::from).to_vec()),
        },
        blocked_ips: strings(map.get("blocked_ips")).unwrap_or_default(),
        trusted_hosts: strings(map.get("trusted_hosts")).unwrap_or_default(),
        trusted_proxy_hops: proxy_hops(map.get("trusted_proxy_hops")),
        access_control_enabled,
        api_token: map
            .get("api_token")
            .and_then(Value::as_str)
            .map(clean_api_token)
            .unwrap_or_default(),
        api_token_rotated_at: map
            .get("api_token_rotated_at")
            .and_then(Value::as_str)
            .map(pycompat::strip)
            .filter(|stamp| stamp.ends_with('Z') || stamp.ends_with("+00:00"))
            .map(str::to_owned)
            .unwrap_or_default(),
        extra: Map::new(),
    }
}

/// `blocked_ips_problem`: not a list, or an entry that is no string, no address and no network.
fn blocked_list_is_unreadable(blocked: Option<&Value>) -> bool {
    match blocked {
        None => false,
        Some(Value::Array(items)) => items.iter().any(|item| match item {
            Value::String(text) => {
                let text = pycompat::strip(text);
                !text.is_empty() && canonical_ip_entry(text).is_none()
            }
            _ => true,
        }),
        Some(_) => true,
    }
}

/// `validate_trusted_proxy_hops`: a whole number from 0 to 8. A boolean, a string, a fraction or
/// a number out of range gives the default.
fn proxy_hops(value: Option<&Value>) -> i64 {
    let whole = match value {
        Some(Value::Number(number)) => number.as_i64(),
        _ => None,
    };
    i64::from(whole.map_or(DEFAULT_TRUSTED_PROXY_HOPS, validate_trusted_proxy_hops))
}

/// `ConfigManager._coerce_bool`.
fn coerce_bool(value: Option<&Value>, default: bool) -> bool {
    match value {
        None | Some(Value::Null) => default,
        Some(Value::Bool(flag)) => *flag,
        Some(Value::Number(number)) => number.as_f64().is_none_or(|n| n != 0.0),
        Some(Value::String(text)) => match pycompat::strip(text).to_lowercase().as_str() {
            "true" | "1" | "yes" | "y" | "on" => true,
            "false" | "0" | "no" | "n" | "off" => false,
            _ => default,
        },
        Some(Value::Array(items)) => !items.is_empty(),
        Some(Value::Object(map)) => !map.is_empty(),
    }
}

fn table_to_json(table: &toml_edit::Table) -> Map<String, Value> {
    table
        .iter()
        .filter_map(|(key, item)| item_to_json(item).map(|value| (key.to_owned(), value)))
        .collect()
}

fn item_to_json(item: &Item) -> Option<Value> {
    match item {
        Item::None => None,
        Item::Value(value) => Some(value_to_json(value)),
        Item::Table(table) => Some(Value::Object(table_to_json(table))),
        Item::ArrayOfTables(tables) => Some(Value::Array(
            tables
                .iter()
                .map(|table| Value::Object(table_to_json(table)))
                .collect(),
        )),
    }
}

fn value_to_json(value: &toml_edit::Value) -> Value {
    match value {
        toml_edit::Value::String(text) => Value::String(text.value().clone()),
        toml_edit::Value::Integer(number) => Value::Number((*number.value()).into()),
        toml_edit::Value::Float(number) => {
            Number::from_f64(*number.value()).map_or(Value::Null, Value::Number)
        }
        toml_edit::Value::Boolean(flag) => Value::Bool(*flag.value()),
        toml_edit::Value::Datetime(stamp) => Value::String(stamp.value().to_string()),
        toml_edit::Value::Array(items) => Value::Array(items.iter().map(value_to_json).collect()),
        toml_edit::Value::InlineTable(table) => Value::Object(
            table
                .iter()
                .map(|(key, value)| (key.to_owned(), value_to_json(value)))
                .collect(),
        ),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn sections_are_read_and_the_rest_stays_default() {
        let config = parse(
            "[network_security]\n\
             bind_interface = \"0.0.0.0\"\n\
             blocked_ips = [\"10.1.2.3\"]\n\
             trusted_proxy_hops = 2\n\
             api_token = \"0123456789abcdef-token\"\n\
             [web_ui]\n\
             language = \"zh-CN\"\n",
        );
        assert_eq!(config.network_security.bind_interface, "0.0.0.0");
        assert_eq!(config.network_security.blocked_ips, ["10.1.2.3"]);
        assert_eq!(config.network_security.trusted_proxy_hops, 2);
        assert_eq!(config.network_security.api_token, "0123456789abcdef-token");
        assert_eq!(config.web_ui.language, "zh-CN");
        assert_eq!(config.mdns, Config::default().mdns);
    }

    #[test]
    fn a_short_token_counts_as_not_set() {
        let config = parse("[network_security]\napi_token = \"short\"\n");
        assert_eq!(config.network_security.api_token, "");
    }

    #[test]
    fn a_token_that_is_no_string_counts_as_not_set() {
        let config = parse("[network_security]\napi_token = 12345678901234567890\n");
        assert_eq!(config.network_security.api_token, "");
    }

    #[test]
    fn a_wrong_type_spoils_one_key_and_not_the_section() {
        let config = parse(
            "[network_security]\ntrusted_proxy_hops = \"many\"\nblocked_ips = [\"10.1.2.3\"]\n",
        );
        assert_eq!(config.network_security.trusted_proxy_hops, 1);
        assert_eq!(config.network_security.blocked_ips, ["10.1.2.3"]);
    }

    #[test]
    fn allowed_networks_that_are_no_list_leave_this_computer_only() {
        let config = parse("[network_security]\nallowed_networks = \"10.0.0.0/8\"\n");
        assert_eq!(
            config.network_security.allowed_networks,
            ["127.0.0.0/8", "::1/128"]
        );
    }

    #[test]
    fn a_block_list_with_an_unreadable_entry_spoils_the_section() {
        let config = parse(
            "[network_security]\n\
             allowed_networks = [\"10.0.0.0/8\"]\n\
             blocked_ips = [\"10.9.9.9\", \"bad\"]\n\
             api_token = \"0123456789abcdef-token\"\n",
        );
        assert_eq!(config.network_security, most_careful());
        assert_eq!(config.network_security.api_token, "");
    }

    #[test]
    fn blanks_in_the_block_list_are_not_a_problem() {
        let config = parse("[network_security]\nblocked_ips = [\"  \", \"10.9.9.9\"]\n");
        assert_ne!(config.network_security, most_careful());
    }

    #[test]
    fn a_section_that_is_no_table_leaves_this_computer_only() {
        let config = parse("network_security = \"x\"\n");
        assert_eq!(config.network_security, most_careful());
    }

    #[test]
    fn access_control_reads_the_old_key_and_loose_booleans() {
        let old = parse("[network_security]\nenable_access_control = false\n");
        assert!(!old.network_security.access_control_enabled);
        let text = parse("[network_security]\naccess_control_enabled = \"off\"\n");
        assert!(!text.network_security.access_control_enabled);
        let junk = parse("[network_security]\naccess_control_enabled = \"maybe\"\n");
        assert!(junk.network_security.access_control_enabled);
    }

    #[test]
    fn a_broken_file_leaves_this_computer_only() {
        let config = parse("[network_security\n");
        assert_eq!(config.network_security, most_careful());
        assert_eq!(config.web_ui, Config::default().web_ui);
    }
}

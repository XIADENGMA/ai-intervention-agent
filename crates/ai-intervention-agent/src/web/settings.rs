//! A stand-in for the configuration loader, until the configuration slice brings the real one.
//!
//! The Web UI reads the `[network_security]`, `[web_ui]` and `[mdns]` sections on its requests, so
//! a server that starts must have them. This loader reads the TOML file that the environment
//! names, takes each section as it is, and leaves a section at its defaults when the file does not
//! have it or the values do not fit the types. It does not clamp numbers, does not read
//! environment overrides and does not watch the file. The configuration slice does all of that
//! and replaces this module.

use std::path::Path;

use serde::de::DeserializeOwned;
use serde_json::{Map, Number, Value};
use toml_edit::{DocumentMut, Item};

use crate::config::Config;

use super::auth::clean_api_token;

/// The variable that names the configuration file, as in the Python `config_manager`.
pub const CONFIG_FILE_ENV: &str = "AI_INTERVENTION_AGENT_CONFIG_FILE";

/// The configuration of the file that [`CONFIG_FILE_ENV`] names, or the defaults without one.
pub fn load_from_env() -> Config {
    match std::env::var_os(CONFIG_FILE_ENV) {
        Some(path) => load(Path::new(&path)),
        None => Config::default(),
    }
}

/// The configuration of a file. A file that cannot be read gives the defaults, which listen to
/// this computer only.
pub fn load(path: &Path) -> Config {
    match std::fs::read_to_string(path) {
        Ok(text) => parse(&text),
        Err(error) => {
            tracing::warn!("could not read {}: {error}", path.display());
            Config::default()
        }
    }
}

/// The configuration in `text`.
pub fn parse(text: &str) -> Config {
    let Ok(document) = text.parse::<DocumentMut>() else {
        tracing::warn!("the configuration file is not valid TOML, the defaults are used");
        return Config::default();
    };
    let root = table_to_json(document.as_table());
    let mut config = Config::default();
    section(&root, "notification", &mut config.notification);
    section(&root, "web_ui", &mut config.web_ui);
    section(&root, "mdns", &mut config.mdns);
    section(&root, "network_security", &mut config.network_security);
    section(&root, "feedback", &mut config.feedback);
    config.network_security.api_token = clean_api_token(&config.network_security.api_token);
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
    fn a_section_with_the_wrong_types_stays_default() {
        let config = parse("[network_security]\ntrusted_proxy_hops = \"many\"\n");
        assert_eq!(config.network_security, Config::default().network_security);
    }

    #[test]
    fn a_broken_file_gives_the_defaults() {
        assert_eq!(parse("[network_security\n"), Config::default());
    }
}

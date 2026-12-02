//! The address that the test push puts into its click link.
//!
//! This is `resolve_external_base_url()` of `server_config.py`, the form that takes no argument.
//! The rules live in one place, `web::system_host::base_url`, which reads the sections of the
//! configuration as Python does. This module only hands the sections over.

use serde_json::{Map, Value};

use crate::config::{Config, ConfigHandle};
use crate::web::system_host::base_url::{self, Sections};
use crate::web::system_host::config_view;

/// The address of the Web UI that another device can open, from the live configuration. An empty
/// string means that no address could be worked out.
pub fn resolve_external_base_url_of(config: &ConfigHandle) -> String {
    let web_ui = config_view::section(config, "web_ui");
    let mdns = config_view::section(config, "mdns");
    let network_security = config_view::section(config, "network_security");
    base_url::resolve_external_base_url(
        None,
        &Sections {
            web_ui: &web_ui,
            mdns: &mdns,
            network_security: &network_security,
        },
        false,
    )
}

/// The same for a typed configuration, which always holds a value for each key.
pub fn resolve_external_base_url(config: &Config) -> String {
    let all = serde_json::to_value(config).unwrap_or(Value::Null);
    let section = |name: &str| -> Map<String, Value> {
        match all.get(name) {
            Some(Value::Object(map)) => map.clone(),
            _ => Map::new(),
        }
    };
    let web_ui = section("web_ui");
    let mdns = section("mdns");
    let network_security = section("network_security");
    base_url::resolve_external_base_url(
        None,
        &Sections {
            web_ui: &web_ui,
            mdns: &mdns,
            network_security: &network_security,
        },
        false,
    )
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::config::BoolOrText;

    fn config(edit: impl FnOnce(&mut Config)) -> Config {
        let mut config = Config::default();
        edit(&mut config);
        config
    }

    #[test]
    fn the_default_settings_give_the_loopback_address_with_the_port_of_the_file() {
        assert_eq!(
            resolve_external_base_url(&Config::default()),
            "http://127.0.0.1:8080"
        );
    }

    #[test]
    fn an_explicit_address_loses_its_trailing_slashes() {
        let config = config(|c| c.web_ui.external_base_url = " https://aiia.example.com// ".into());
        assert_eq!(
            resolve_external_base_url(&config),
            "https://aiia.example.com"
        );
    }

    #[test]
    fn a_wildcard_listen_address_turns_mdns_on_under_auto() {
        let config = config(|c| c.network_security.bind_interface = "0.0.0.0".into());
        assert_eq!(resolve_external_base_url(&config), "http://ai.local:8080");
    }

    #[test]
    fn mdns_off_gives_the_address_a_client_connects_to() {
        let config = config(|c| {
            c.network_security.bind_interface = "::".into();
            c.mdns.enabled = BoolOrText::Bool(false);
        });
        assert_eq!(resolve_external_base_url(&config), "http://localhost:8080");
    }

    #[test]
    fn an_ipv6_listen_address_gets_brackets() {
        let config = config(|c| {
            c.network_security.bind_interface = "fe80::1".into();
            c.mdns.enabled = BoolOrText::Bool(false);
            c.web_ui.port = 9001;
        });
        assert_eq!(resolve_external_base_url(&config), "http://[fe80::1]:9001");
    }

    #[test]
    fn the_handle_gives_the_same_answer_as_the_typed_config() {
        let typed = config(|c| c.network_security.bind_interface = "0.0.0.0".into());
        let handle = ConfigHandle::new(typed.clone());
        assert_eq!(
            resolve_external_base_url_of(&handle),
            resolve_external_base_url(&typed)
        );
    }
}

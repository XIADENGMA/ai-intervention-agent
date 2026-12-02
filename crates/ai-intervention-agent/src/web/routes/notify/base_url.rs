//! The address that the test push puts into its click link.
//!
//! This is `resolve_external_base_url()` of `server_config.py`, the form that takes no argument.
//! Python reads three sections of the merged configuration. The typed configuration always holds
//! a value for each key, so the fallbacks of `.get(key, default)` never apply here.

use serde_json::Value;

use crate::config::{BoolOrText, Config};
use crate::mcp::urls::get_target_base_url;
use crate::pycompat;
use crate::service::mdns::utils::{mdns_enabled, normalize_mdns_hostname};

/// The address of the Web UI that another device can open. The `external_base_url` setting wins
/// when it names a web address. Otherwise it is the mDNS name when mDNS is on, else the listen
/// address with the port of `web_ui.port`, which is not the port of the command line.
///
/// An empty string means that no address could be worked out.
pub fn resolve_external_base_url(config: &Config) -> String {
    let explicit = pycompat::strip(&config.web_ui.external_base_url);
    if explicit.starts_with("http://") || explicit.starts_with("https://") {
        return explicit.trim_end_matches('/').to_owned();
    }

    let host = &config.network_security.bind_interface;
    if host.is_empty() {
        return String::new();
    }
    let port = config.web_ui.port;

    let enabled_setting = match &config.mdns.enabled {
        BoolOrText::Bool(flag) => Value::Bool(*flag),
        BoolOrText::Text(text) => Value::String(text.clone()),
    };
    let hostname_setting = pycompat::strip(&config.mdns.hostname).trim_matches('/');
    let mdns_hostname = normalize_mdns_hostname(&Value::String(hostname_setting.to_owned()));
    if mdns_enabled(&enabled_setting, host)
        && !mdns_hostname.is_empty()
        && !mdns_hostname.contains("://")
    {
        format!("http://{mdns_hostname}:{port}")
    } else {
        get_target_base_url(host, port)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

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
    fn an_explicit_address_without_a_scheme_is_ignored() {
        let config = config(|c| c.web_ui.external_base_url = "aiia.example.com".into());
        assert_eq!(resolve_external_base_url(&config), "http://127.0.0.1:8080");
    }

    #[test]
    fn the_scheme_is_matched_in_lower_case_only() {
        let config = config(|c| c.web_ui.external_base_url = "HTTP://aiia.example.com".into());
        assert_eq!(resolve_external_base_url(&config), "http://127.0.0.1:8080");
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
    fn a_host_name_without_a_dot_gets_local_and_slashes_are_dropped() {
        let config = config(|c| {
            c.mdns.enabled = BoolOrText::Text("yes".into());
            c.mdns.hostname = " /aiia/ ".into();
        });
        assert_eq!(resolve_external_base_url(&config), "http://aiia.local:8080");
    }

    #[test]
    fn an_empty_listen_address_gives_nothing() {
        let config = config(|c| c.network_security.bind_interface = String::new());
        assert_eq!(resolve_external_base_url(&config), "");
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
}

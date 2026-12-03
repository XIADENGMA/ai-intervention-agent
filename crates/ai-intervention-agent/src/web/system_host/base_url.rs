//! `resolve_external_base_url` and `suggest_lan_base_url` of `server_config.py`: the address that
//! another device can use to reach this Web UI.
//!
//! The functions read the sections of the config that the caller hands over, as maps. The
//! values are whatever the file holds, so each one is read the way Python reads it.

use serde_json::{Map, Value};

use crate::config::pyint::parse_int;
use crate::config::pyrepr::{py_str, py_truthy};
use crate::mcp::urls::{get_target_base_url, is_loopback_url};
use crate::pycompat::strip;
use crate::service::mdns::network::NetworkProbe;
use crate::service::mdns::utils::{
    detect_best_publish_ipv4, mdns_enabled, normalize_mdns_hostname,
};

/// The address and settings of one Web UI: `WebUIConfig.model_construct(host=..., port=...,
/// external_base_url=...)`.
#[derive(Debug, Clone, Copy)]
pub struct OwnAddress<'a> {
    pub host: &'a str,
    pub port: i64,
    pub external_base_url: &'a str,
}

/// The sections that the functions read.
#[derive(Debug, Clone, Copy)]
pub struct Sections<'a> {
    pub web_ui: &'a Map<String, Value>,
    pub mdns: &'a Map<String, Value>,
    pub network_security: &'a Map<String, Value>,
}

/// `str(value or "").strip()`.
fn stripped_text(value: Option<&Value>) -> String {
    match value {
        Some(Value::String(text)) => strip(text).to_owned(),
        Some(other) if py_truthy(other) => strip(&py_str(other)).to_owned(),
        _ => String::new(),
    }
}

/// `int(value)` for a value from a config file. `None` is `TypeError` or `ValueError`.
fn int_of(value: &Value) -> Option<i64> {
    match value {
        Value::Bool(flag) => Some(i64::from(*flag)),
        Value::Number(number) => number.as_i64().or_else(|| {
            number
                .as_f64()
                .filter(|f| f.is_finite())
                .map(|f| f.trunc() as i64)
        }),
        Value::String(text) => parse_int(text).and_then(|n| i64::try_from(n).ok()),
        _ => None,
    }
}

/// `resolve_external_base_url(own, for_external_use=...)`: the base URL that other devices use.
///
/// The first of these wins. The `external_base_url` of the command line, then the one of
/// `[web_ui]`, when it starts with `http://` or `https://` (a trailing `/` is cut). Else
/// `http://<mDNS name>:<port>` when mDNS is on for the listen address, else the address that
/// the MCP process would use. With `for_external_use` a loopback answer becomes empty.
///
/// With no `own` the listen address and port come from the config, as for a caller that has no
/// Web UI of its own.
pub fn resolve_external_base_url(
    own: Option<&OwnAddress<'_>>,
    sections: &Sections<'_>,
    for_external_use: bool,
) -> String {
    let own_url = own.map_or_else(String::new, |own| strip(own.external_base_url).to_owned());
    let explicit = if own_url.is_empty() {
        stripped_text(sections.web_ui.get("external_base_url"))
    } else {
        own_url
    };
    let mut resolved = String::new();
    if !explicit.is_empty() {
        if explicit.starts_with("http://") || explicit.starts_with("https://") {
            resolved = explicit.trim_end_matches('/').to_owned();
        } else {
            tracing::warn!(
                "web_ui.external_base_url must start with http:// or https://, ignored: {explicit:?}"
            );
        }
    }

    if resolved.is_empty() {
        let (host, port) = match own {
            Some(own) => (own.host.to_owned(), own.port),
            None => {
                let default_host = Value::from("127.0.0.1");
                let host = sections
                    .network_security
                    .get("bind_interface")
                    .unwrap_or_else(|| sections.web_ui.get("host").unwrap_or(&default_host));
                let Some(port) = int_of(sections.web_ui.get("port").unwrap_or(&Value::from(8080)))
                else {
                    return String::new();
                };
                (py_str(host), port)
            }
        };
        if host.is_empty() {
            return String::new();
        }

        let auto = Value::from("auto");
        let on = mdns_enabled(sections.mdns.get("enabled").unwrap_or(&auto), &host);
        // The name that the Web UI publishes: a name without a dot gets `.local`, an empty one
        // is `ai.local`. A link to `http://ai:8080` would point at nothing.
        let default_name = Value::from("ai.local");
        let setting = match sections.mdns.get("hostname").unwrap_or(&default_name) {
            Value::String(text) => Value::String(strip(text).trim_matches('/').to_owned()),
            other => other.clone(),
        };
        let name = normalize_mdns_hostname(&setting);
        resolved = if on && !name.is_empty() && !name.contains("://") {
            format!("http://{name}:{port}")
        } else {
            get_target_base_url(&host, port)
        };
    }

    if for_external_use && !resolved.is_empty() && is_loopback_url(&resolved) {
        tracing::debug!(
            "resolve_external_base_url(for_external_use): dropped the loopback address {resolved:?}"
        );
        return String::new();
    }
    resolved
}

/// `suggest_lan_base_url(port)`: `http://<LAN IPv4>:<port>` for the address that other devices
/// on the network can reach, or `None` when the port is not a port or no such address exists.
pub fn suggest_lan_base_url(
    port: i64,
    sections: &Sections<'_>,
    network: &dyn NetworkProbe,
) -> Option<String> {
    if !(1..=65535).contains(&port) {
        return None;
    }
    let default_host = Value::from("127.0.0.1");
    let bind = sections
        .network_security
        .get("bind_interface")
        .unwrap_or_else(|| sections.web_ui.get("host").unwrap_or(&default_host));
    let address = detect_best_publish_ipv4(&py_str(bind), network)?;
    if address.is_empty() {
        return None;
    }
    Some(format!("http://{address}:{port}"))
}

#[cfg(test)]
mod tests {
    use serde_json::json;

    use super::*;
    use crate::service::mdns::fakes::ScriptedNetwork;

    fn map(value: Value) -> Map<String, Value> {
        value.as_object().cloned().expect("an object")
    }

    fn resolve(own: Option<OwnAddress<'_>>, web_ui: Value, mdns: Value, external: bool) -> String {
        let (web_ui, mdns, network_security) = (map(web_ui), map(mdns), Map::new());
        let sections = Sections {
            web_ui: &web_ui,
            mdns: &mdns,
            network_security: &network_security,
        };
        resolve_external_base_url(own.as_ref(), &sections, external)
    }

    fn own<'a>(host: &'a str, external: &'a str) -> Option<OwnAddress<'a>> {
        Some(OwnAddress {
            host,
            port: 8081,
            external_base_url: external,
        })
    }

    #[test]
    fn an_explicit_address_wins_and_loses_its_trailing_slash() {
        let none = json!({});
        assert_eq!(
            resolve(
                own("127.0.0.1", " https://ui.example/ "),
                json!({}),
                none.clone(),
                false
            ),
            "https://ui.example"
        );
        assert_eq!(
            resolve(
                own("127.0.0.1", ""),
                json!({"external_base_url": "http://a:1//"}),
                none.clone(),
                false
            ),
            "http://a:1"
        );
        // A value that is no URL is ignored, and the listen address is used.
        assert_eq!(
            resolve(own("127.0.0.1", "ui.example"), json!({}), none, false),
            "http://127.0.0.1:8081"
        );
    }

    #[test]
    fn mdns_gives_the_name_when_it_is_on_for_the_listen_address() {
        let auto = json!({"enabled": "auto", "hostname": " /ai/ "});
        assert_eq!(
            resolve(own("0.0.0.0", ""), json!({}), auto.clone(), false),
            "http://ai.local:8081"
        );
        assert_eq!(
            resolve(own("127.0.0.1", ""), json!({}), auto, false),
            "http://127.0.0.1:8081"
        );
        let on = json!({"enabled": true, "hostname": "box"});
        assert_eq!(
            resolve(own("127.0.0.1", ""), json!({}), on, false),
            "http://box.local:8081"
        );
    }

    #[test]
    fn for_external_use_drops_a_loopback_answer() {
        let off = json!({"enabled": false});
        assert_eq!(
            resolve(own("0.0.0.0", ""), json!({}), off.clone(), true),
            ""
        );
        assert_eq!(
            resolve(own("0.0.0.0", ""), json!({}), off, false),
            "http://localhost:8081"
        );
        assert_eq!(resolve(own("", ""), json!({}), json!({}), false), "");
    }

    #[test]
    fn without_a_web_ui_the_config_names_the_address() {
        let web_ui = map(json!({"port": "9090", "host": "10.0.0.5"}));
        let mdns = map(json!({"enabled": false}));
        let network_security = map(json!({"bind_interface": "192.168.1.9"}));
        let sections = Sections {
            web_ui: &web_ui,
            mdns: &mdns,
            network_security: &network_security,
        };
        assert_eq!(
            resolve_external_base_url(None, &sections, false),
            "http://192.168.1.9:9090"
        );
        let broken = map(json!({"port": [1]}));
        let sections = Sections {
            web_ui: &broken,
            mdns: &mdns,
            network_security: &network_security,
        };
        assert_eq!(resolve_external_base_url(None, &sections, false), "");
    }

    #[test]
    fn the_lan_suggestion_needs_a_port_and_an_address() {
        let web_ui = Map::new();
        let mdns = Map::new();
        let bound = map(json!({"bind_interface": "192.168.1.9"}));
        let sections = Sections {
            web_ui: &web_ui,
            mdns: &mdns,
            network_security: &bound,
        };
        let network = ScriptedNetwork::default();
        assert_eq!(
            suggest_lan_base_url(8081, &sections, &network),
            Some("http://192.168.1.9:8081".to_owned())
        );
        assert_eq!(suggest_lan_base_url(0, &sections, &network), None);
        assert_eq!(suggest_lan_base_url(65536, &sections, &network), None);
        // A loopback listen address and a computer with no card: nothing to suggest.
        let loopback = Map::new();
        let sections = Sections {
            web_ui: &web_ui,
            mdns: &mdns,
            network_security: &loopback,
        };
        assert_eq!(suggest_lan_base_url(8081, &sections, &network), None);
    }
}

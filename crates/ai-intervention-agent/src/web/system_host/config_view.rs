//! The config sections as maps, the way `get_section` hands them out.
//!
//! The routes of this group read a section whole and write it back whole, and they keep the
//! keys that the typed config does not know. The manager holds those keys. A handle that has no
//! manager (a test, or a binary that does not open a file) holds the typed config, and the
//! typed config serializes to the same keys.

use serde_json::{Map, Value};

use crate::config::ConfigHandle;

/// `get_section(name)`: a copy of one section.
pub fn section(config: &ConfigHandle, name: &str) -> Map<String, Value> {
    if let Some(manager) = config.manager() {
        return manager.get_section(name);
    }
    match serde_json::to_value(&*config.snapshot()) {
        Ok(Value::Object(mut sections)) => match sections.remove(name) {
            Some(Value::Object(map)) => map,
            _ => Map::new(),
        },
        _ => Map::new(),
    }
}

/// `get_network_security_config()`: the section that holds the API token.
pub fn network_security(config: &ConfigHandle) -> Map<String, Value> {
    match config.manager() {
        Some(manager) => manager.get_network_security_config(),
        None => section(config, "network_security"),
    }
}

#[cfg(test)]
mod tests {
    use serde_json::json;

    use super::*;
    use crate::config::Config;

    #[test]
    fn a_handle_without_a_manager_gives_the_typed_sections() {
        let handle = ConfigHandle::new(Config::default());
        let web_ui = section(&handle, "web_ui");
        assert_eq!(web_ui.get("port"), Some(&json!(8080)));
        assert_eq!(web_ui.get("ios_a2hs_hint_dismissed"), Some(&json!(false)));
        let netsec = network_security(&handle);
        assert_eq!(netsec.get("api_token"), Some(&json!("")));
        assert_eq!(netsec.get("bind_interface"), Some(&json!("127.0.0.1")));
        assert!(section(&handle, "nope").is_empty());
    }
}

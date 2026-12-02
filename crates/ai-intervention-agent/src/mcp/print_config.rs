//! `--print-config`: the effective configuration as JSON.

use std::io::Write;
use std::path::Path;

use serde_json::{Map, Value, json};

use super::config_file::{ConfigSource, read_raw};
use super::pyjson;
use super::redact::redact_sensitive;
use super::settings::{ENV_WEB_UI_HOST, ENV_WEB_UI_LANGUAGE, ENV_WEB_UI_PORT, WebUiSettings};
use crate::config::Config;
use crate::pycompat::strip;

/// Whether the file is the one that ships with the project: no path at all, or a path inside
/// the checkout the program was built from. A file that the user put elsewhere is not.
pub fn is_using_default_config(config_file: Option<&Path>, project_root: Option<&Path>) -> bool {
    let Some(path) = config_file.filter(|path| !path.as_os_str().is_empty()) else {
        return true;
    };
    let Some(root) = project_root else {
        return false;
    };
    // Python resolves both sides. The build directory is stored as cargo saw it, which may be a
    // link, so it needs the same treatment as the file.
    let resolved = path.canonicalize().unwrap_or_else(|_| path.to_path_buf());
    let root = root.canonicalize().unwrap_or_else(|_| root.to_path_buf());
    resolved.starts_with(&root) && resolved != root
}

/// The three overrides that are set to something other than blanks, with the blanks cut off.
fn active_overrides(env: &(dyn Fn(&str) -> Option<String> + Send + Sync)) -> Map<String, Value> {
    [ENV_WEB_UI_HOST, ENV_WEB_UI_PORT, ENV_WEB_UI_LANGUAGE]
        .into_iter()
        .filter_map(|name| {
            let raw = env(name)?;
            let stripped = strip(&raw);
            (!stripped.is_empty()).then(|| (name.to_owned(), json!(stripped)))
        })
        .collect()
}

/// The file's sections with the keys that it lacks filled in from the defaults. The keys of the
/// file keep their order and their values, even when a value has the wrong type. The new keys
/// come after them.
fn merge(defaults: &Map<String, Value>, current: Map<String, Value>) -> Map<String, Value> {
    let mut merged = current;
    for (key, default) in defaults {
        match (merged.get_mut(key), default) {
            (None, _) => {
                merged.insert(key.clone(), default.clone());
            }
            (Some(Value::Object(existing)), Value::Object(inner)) => {
                *existing = merge(inner, std::mem::take(existing));
            }
            _ => {}
        }
    }
    merged
}

/// The payload that `--print-config` prints.
pub fn payload(
    source: &dyn ConfigSource,
    config_file: Option<&Path>,
    project_root: Option<&Path>,
    env: &(dyn Fn(&str) -> Option<String> + Send + Sync),
) -> Value {
    let config = source.snapshot();
    let defaults = match serde_json::to_value(Config::default()) {
        Ok(Value::Object(map)) => map,
        _ => Map::new(),
    };
    let from_file = config_file.and_then(read_raw).unwrap_or_default();
    let mut merged = merge(&defaults, from_file);
    // The section with the address and the token never shows.
    merged.shift_remove("network_security");
    let mut sections: Map<String, Value> = merged
        .into_iter()
        .filter(|(_, value)| value.is_object())
        .collect();

    let mut web_ui = match sections.get("web_ui") {
        Some(Value::Object(section)) => section.clone(),
        _ => Map::new(),
    };
    if let Ok((merged, _)) = WebUiSettings::from_config(&config, env) {
        web_ui.insert("host".to_owned(), json!(merged.host));
        web_ui.insert("port".to_owned(), json!(merged.port));
        web_ui.insert("language".to_owned(), json!(merged.language));
    }
    sections.insert("web_ui".to_owned(), Value::Object(web_ui.clone()));

    let mut payload = Map::new();
    payload.insert(
        "config_file_path".to_owned(),
        config_file.map_or(Value::Null, |path| json!(path.to_string_lossy())),
    );
    payload.insert(
        "using_defaults".to_owned(),
        json!(is_using_default_config(config_file, project_root)),
    );
    payload.insert(
        "web_ui".to_owned(),
        redact_sensitive(&Value::Object(web_ui)),
    );
    payload.insert(
        "sections".to_owned(),
        redact_sensitive(&Value::Object(sections)),
    );
    payload.insert(
        "env_overrides".to_owned(),
        Value::Object(active_overrides(env)),
    );
    Value::Object(payload)
}

/// Print the payload to `out` and return the exit status.
pub fn run(
    source: &dyn ConfigSource,
    config_file: Option<&Path>,
    project_root: Option<&Path>,
    env: &(dyn Fn(&str) -> Option<String> + Send + Sync),
    out: &mut dyn Write,
) -> i32 {
    let text = pyjson::dumps_indented(&payload(source, config_file, project_root, env), false, 2);
    match writeln!(out, "{text}").and_then(|()| out.flush()) {
        Ok(()) => 0,
        Err(_) => 1,
    }
}

#[cfg(test)]
mod tests {
    use std::sync::Arc;

    use crate::config::{Config, ConfigHandle};

    use super::*;

    fn handle(configure: impl FnOnce(&mut Config)) -> ConfigHandle {
        let mut config = Config::default();
        configure(&mut config);
        ConfigHandle::new(config)
    }

    fn no_env(_: &str) -> Option<String> {
        None
    }

    #[test]
    fn the_payload_has_its_keys_in_order_and_leaves_out_the_network_section() {
        let value = payload(&handle(|_| {}), None, None, &no_env);
        let keys: Vec<&str> = value
            .as_object()
            .map(|map| map.keys().map(String::as_str).collect())
            .unwrap_or_default();
        assert_eq!(
            keys,
            [
                "config_file_path",
                "using_defaults",
                "web_ui",
                "sections",
                "env_overrides"
            ]
        );
        assert_eq!(value["config_file_path"], Value::Null);
        assert_eq!(value["using_defaults"], true);
        assert!(value["sections"].get("network_security").is_none());
        assert_eq!(value["sections"]["web_ui"], value["web_ui"]);
        assert_eq!(value["env_overrides"], json!({}));
    }

    #[test]
    fn the_overrides_replace_the_address_and_secrets_are_hidden() {
        let source = handle(|config| {
            config.notification.bark_device_key = "abc".to_owned();
        });
        let env = |name: &str| match name {
            ENV_WEB_UI_PORT => Some(" 9191 ".to_owned()),
            ENV_WEB_UI_HOST => Some("  ".to_owned()),
            _ => None,
        };
        let value = payload(&source, Some(Path::new("/tmp/x.toml")), None, &env);
        assert_eq!(value["web_ui"]["port"], 9191);
        assert_eq!(value["env_overrides"], json!({ENV_WEB_UI_PORT: "9191"}));
        assert_eq!(
            value["sections"]["notification"]["bark_device_key"],
            "***REDACTED***"
        );
        assert_eq!(value["using_defaults"], false);
    }

    #[test]
    fn the_keys_of_the_file_keep_their_order_and_missing_ones_follow() {
        let dir = tempfile::tempdir().expect("temp dir");
        let path = dir.path().join("config.toml");
        std::fs::write(
            &path,
            "[web_ui]\nport = \"not a number\"\nzzz = 1\n[network_security]\napi_token = \"t\"\n[extra]\nk = 1\n",
        )
        .expect("write");
        let value = payload(&handle(|_| {}), Some(&path), None, &no_env);
        let keys: Vec<&str> = value["web_ui"]
            .as_object()
            .map(|map| map.keys().map(String::as_str).collect())
            .unwrap_or_default();
        assert_eq!(&keys[..2], ["port", "zzz"]);
        assert!(keys.contains(&"host"));
        assert!(keys.contains(&"language"));
        assert_eq!(value["sections"]["extra"], json!({"k": 1}));
        assert!(value["sections"].get("network_security").is_none());
        assert_eq!(value["config_file_path"], path.to_string_lossy().as_ref());
    }

    #[test]
    fn a_broken_override_leaves_the_section_as_the_file_has_it() {
        let env = |name: &str| (name == ENV_WEB_UI_PORT).then(|| "nope".to_owned());
        let value = payload(&handle(|_| {}), None, None, &env);
        assert_eq!(value["web_ui"]["port"], Config::default().web_ui.port);
    }

    #[test]
    fn a_file_inside_the_checkout_counts_as_the_default() {
        let root = Path::new("/nonexistent/project");
        assert!(is_using_default_config(None, Some(root)));
        assert!(is_using_default_config(Some(Path::new("")), Some(root)));
        assert!(is_using_default_config(
            Some(&root.join("config.toml")),
            Some(root)
        ));
        assert!(!is_using_default_config(
            Some(Path::new("/nonexistent/other/config.toml")),
            Some(root)
        ));
        assert!(!is_using_default_config(
            Some(Path::new("/x/config.toml")),
            None
        ));
    }

    /// Python resolves the package root and the file the same way, so a checkout that is reached
    /// through a link still contains its own file. The temp directory of macOS is such a link.
    #[cfg(unix)]
    #[test]
    fn a_checkout_reached_through_a_symlink_still_counts() {
        let dir = tempfile::tempdir().expect("temp dir");
        let real = dir.path().join("real");
        std::fs::create_dir(&real).expect("create the checkout");
        std::fs::write(real.join("config.toml"), "").expect("write the file");
        let link = dir.path().join("link");
        std::os::unix::fs::symlink(&real, &link).expect("link the checkout");
        assert!(is_using_default_config(
            Some(&real.join("config.toml")),
            Some(&link)
        ));
        assert!(is_using_default_config(
            Some(&link.join("config.toml")),
            Some(&real)
        ));
    }

    #[test]
    fn the_run_prints_indented_json_with_a_newline() {
        let mut out = Vec::new();
        let source: Arc<ConfigHandle> = Arc::new(handle(|_| {}));
        assert_eq!(run(source.as_ref(), None, None, &no_env, &mut out), 0);
        let text = String::from_utf8(out).expect("utf8");
        assert!(text.starts_with("{\n  \"config_file_path\": null,\n"));
        assert!(text.ends_with("}\n"));
    }
}

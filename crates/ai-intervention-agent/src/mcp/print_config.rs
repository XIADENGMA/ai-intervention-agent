//! `--print-config`: the effective configuration as JSON.

use std::io::Write;
use std::path::Path;

use serde_json::{Map, Value, json};

use super::redact::redact_sensitive;
use super::settings::{ENV_WEB_UI_HOST, ENV_WEB_UI_LANGUAGE, ENV_WEB_UI_PORT, WebUiSettings};
use crate::config::pyjson::dumps_indent2;
use crate::config::{Config, ConfigManager};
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

/// The payload that `--print-config` prints.
///
/// The sections are those that the manager holds, which is the file merged over the defaults,
/// and `config` is the validated view of the same file. The `web_ui` section shows the host,
/// the port and the language that the Web UI would use, which is where the environment wins.
pub fn payload(
    manager: &ConfigManager,
    config: &Config,
    project_root: Option<&Path>,
    env: &(dyn Fn(&str) -> Option<String> + Send + Sync),
) -> Value {
    let config_file = manager.config_file();
    let mut sections: Map<String, Value> = manager
        .get_all()
        .into_iter()
        .filter(|(_, value)| value.is_object())
        .collect();

    let mut web_ui = match sections.get("web_ui") {
        Some(Value::Object(section)) => section.clone(),
        _ => Map::new(),
    };
    if let Ok((merged, _)) = WebUiSettings::from_config(config, env) {
        web_ui.insert("host".to_owned(), json!(merged.host));
        web_ui.insert("port".to_owned(), json!(merged.port));
        web_ui.insert("language".to_owned(), json!(merged.language));
    }
    sections.insert("web_ui".to_owned(), Value::Object(web_ui.clone()));

    let mut payload = Map::new();
    payload.insert(
        "config_file_path".to_owned(),
        json!(config_file.to_string_lossy()),
    );
    payload.insert(
        "using_defaults".to_owned(),
        json!(is_using_default_config(Some(&config_file), project_root)),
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
    manager: &ConfigManager,
    config: &Config,
    project_root: Option<&Path>,
    env: &(dyn Fn(&str) -> Option<String> + Send + Sync),
    out: &mut dyn Write,
) -> i32 {
    let text = dumps_indent2(&payload(manager, config, project_root, env));
    match writeln!(out, "{text}").and_then(|()| out.flush()) {
        Ok(()) => 0,
        Err(_) => 1,
    }
}

#[cfg(test)]
mod tests {
    use std::sync::Arc;

    use crate::clock::ManualClock;
    use crate::config::ConfigHandle;
    use crate::config::env::MapEnv;
    use crate::config::paths::{PathContext, Platform};
    use crate::config::timers::ManualTimers;

    use super::*;

    /// A config file in a temp dir and the manager and handle that opened it.
    struct Rig {
        dir: tempfile::TempDir,
        handle: Arc<ConfigHandle>,
    }

    impl Rig {
        /// `None` leaves the file out, so the manager creates it.
        fn open(text: Option<&str>) -> Self {
            let dir = tempfile::tempdir().expect("temp dir");
            let path = dir.path().join("config.toml");
            if let Some(text) = text {
                std::fs::write(&path, text).expect("write the config");
            }
            let env = MapEnv::default();
            let ctx = PathContext {
                platform: Platform::current(),
                env: &env,
                cwd: Some(dir.path().to_path_buf()),
                exe: None,
            };
            let manager = ConfigManager::open_in(
                &path.to_string_lossy(),
                &ctx,
                Arc::new(ManualClock::new(1_800_000_000.0)),
                Arc::new(ManualTimers::new()),
            );
            Self {
                dir,
                handle: ConfigHandle::with_manager(manager),
            }
        }

        fn payload(
            &self,
            project_root: Option<&Path>,
            env: &(dyn Fn(&str) -> Option<String> + Send + Sync),
        ) -> Value {
            let manager = self.handle.manager().expect("a handle on a manager");
            payload(manager, &self.handle.snapshot(), project_root, env)
        }
    }

    fn no_env(_: &str) -> Option<String> {
        None
    }

    #[test]
    fn the_payload_has_its_keys_in_order_and_leaves_out_the_network_section() {
        let rig = Rig::open(None);
        let value = rig.payload(Some(rig.dir.path()), &no_env);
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
        let path = rig.dir.path().join("config.toml");
        assert_eq!(value["config_file_path"], path.to_string_lossy().as_ref());
        assert_eq!(value["using_defaults"], true);
        assert!(value["sections"].get("network_security").is_none());
        assert_eq!(value["sections"]["web_ui"], value["web_ui"]);
        assert_eq!(value["env_overrides"], json!({}));
    }

    #[test]
    fn the_overrides_replace_the_address_and_secrets_are_hidden() {
        let rig = Rig::open(Some("[notification]\nbark_device_key = \"abc\"\n"));
        let env = |name: &str| match name {
            ENV_WEB_UI_PORT => Some(" 9191 ".to_owned()),
            ENV_WEB_UI_HOST => Some("  ".to_owned()),
            _ => None,
        };
        let value = rig.payload(None, &env);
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
        let rig = Rig::open(Some(
            "[web_ui]\nport = \"not a number\"\nzzz = 1\n[network_security]\napi_token = \"t\"\n[extra]\nk = 1\n",
        ));
        let value = rig.payload(None, &no_env);
        let keys: Vec<&str> = value["web_ui"]
            .as_object()
            .map(|map| map.keys().map(String::as_str).collect())
            .unwrap_or_default();
        assert_eq!(&keys[..2], ["port", "zzz"]);
        assert!(keys.contains(&"host"));
        assert!(keys.contains(&"language"));
        assert_eq!(value["web_ui"]["port"], Config::default().web_ui.port);
        assert_eq!(value["sections"]["extra"], json!({"k": 1}));
        assert!(value["sections"].get("network_security").is_none());
    }

    #[test]
    fn a_broken_override_leaves_the_port_of_the_file() {
        let rig = Rig::open(Some("[web_ui]\nport = 8123\n"));
        let env = |name: &str| (name == ENV_WEB_UI_PORT).then(|| "nope".to_owned());
        let value = rig.payload(None, &env);
        assert_eq!(value["web_ui"]["port"], 8123);
        assert_eq!(value["env_overrides"], json!({ENV_WEB_UI_PORT: "nope"}));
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
        let rig = Rig::open(None);
        let manager = rig.handle.manager().expect("a handle on a manager");
        let mut out = Vec::new();
        let status = run(manager, &rig.handle.snapshot(), None, &no_env, &mut out);
        assert_eq!(status, 0);
        let text = String::from_utf8(out).expect("utf8");
        assert!(text.starts_with("{\n  \"config_file_path\": \""));
        assert!(text.ends_with("}\n"));
    }
}

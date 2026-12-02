//! A small stand-in for the configuration loader.
//!
//! The loader of the `config` slice finds, merges and validates the file. Until it exists, the
//! MCP process reads `config.toml` by itself: the path from `AI_INTERVENTION_AGENT_CONFIG_FILE`,
//! else `config.toml` in the working directory, else the one in the user configuration
//! directory. Missing keys take their defaults from the typed `Config`. A change of the file
//! shows in the next `snapshot`. A file that cannot be read or does not fit the types leaves
//! the defaults in place and logs a warning.

use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};
use std::time::SystemTime;

use serde_json::{Map, Value};

use crate::config::{Config, ConfigHandle};

pub const ENV_CONFIG_FILE: &str = "AI_INTERVENTION_AGENT_CONFIG_FILE";

const CONFIG_FILE_NAME: &str = "config.toml";

fn user_config_dir() -> Option<PathBuf> {
    let home = std::env::var_os("HOME").map(PathBuf::from);
    if cfg!(target_os = "macos") {
        return home.map(|home| home.join("Library/Application Support/ai-intervention-agent"));
    }
    let base = std::env::var_os("XDG_CONFIG_HOME")
        .filter(|value| !value.is_empty())
        .map(PathBuf::from)
        .or_else(|| home.map(|home| home.join(".config")))?;
    Some(base.join("ai-intervention-agent"))
}

/// Where the configuration file is, or would be.
pub fn locate() -> Option<PathBuf> {
    if let Some(over) = std::env::var_os(ENV_CONFIG_FILE).filter(|value| !value.is_empty()) {
        let path = PathBuf::from(&over);
        let text = over.to_string_lossy();
        if path.is_dir() || text.ends_with('/') || text.ends_with('\\') {
            return Some(path.join(CONFIG_FILE_NAME));
        }
        return Some(path);
    }
    let local = PathBuf::from(CONFIG_FILE_NAME);
    if local.exists() {
        return Some(local);
    }
    user_config_dir().map(|dir| dir.join(CONFIG_FILE_NAME))
}

fn item_to_json(item: &toml_edit::Item) -> Value {
    match item {
        toml_edit::Item::None => Value::Null,
        toml_edit::Item::Value(value) => value_to_json(value),
        toml_edit::Item::Table(table) => table_to_json(table),
        toml_edit::Item::ArrayOfTables(tables) => {
            Value::Array(tables.iter().map(|table| table_to_json(table)).collect())
        }
    }
}

fn table_to_json(table: &dyn toml_edit::TableLike) -> Value {
    let mut map = Map::new();
    for (key, item) in table.iter() {
        map.insert(key.to_owned(), item_to_json(item));
    }
    Value::Object(map)
}

fn value_to_json(value: &toml_edit::Value) -> Value {
    match value {
        toml_edit::Value::String(text) => Value::String(text.value().clone()),
        toml_edit::Value::Integer(number) => Value::from(*number.value()),
        toml_edit::Value::Float(number) => {
            serde_json::Number::from_f64(*number.value()).map_or(Value::Null, Value::Number)
        }
        toml_edit::Value::Boolean(flag) => Value::Bool(*flag.value()),
        toml_edit::Value::Datetime(stamp) => Value::String(stamp.value().to_string()),
        toml_edit::Value::Array(items) => Value::Array(items.iter().map(value_to_json).collect()),
        toml_edit::Value::InlineTable(table) => table_to_json(table),
    }
}

/// The file at `path` as JSON, with the sections and the keys in the order of the file.
/// `None` when it is missing or unusable. A byte order mark at the start is skipped, as Python's
/// `utf-8-sig` does.
pub fn read_raw(path: &Path) -> Option<Map<String, Value>> {
    let text = match std::fs::read_to_string(path) {
        Ok(text) => text,
        Err(err) if err.kind() == std::io::ErrorKind::NotFound => return None,
        Err(err) => {
            tracing::warn!("无法读取配置文件 {}: {err}", path.display());
            return None;
        }
    };
    let document: toml_edit::DocumentMut = match text.trim_start_matches('\u{feff}').parse() {
        Ok(document) => document,
        Err(err) => {
            tracing::warn!("配置文件 {} 不是合法的 TOML: {err}", path.display());
            return None;
        }
    };
    match table_to_json(document.as_table()) {
        Value::Object(map) => Some(map),
        _ => None,
    }
}

/// Read and type the file at `path`. `None` when it is missing or unusable.
fn read_config(path: &Path) -> Option<Config> {
    let raw = read_raw(path)?;
    match serde_json::from_value::<Config>(Value::Object(raw)) {
        Ok(config) => Some(config),
        Err(err) => {
            tracing::warn!(
                "配置文件 {} 的内容不符合预期，使用默认值: {err}",
                path.display()
            );
            None
        }
    }
}

type Stamp = Option<(SystemTime, u64)>;

fn stamp_of(path: &Path) -> Stamp {
    let meta = std::fs::metadata(path).ok()?;
    Some((meta.modified().ok()?, meta.len()))
}

/// Where the MCP process reads its configuration from.
pub trait ConfigSource: Send + Sync {
    /// The configuration now. It does not change under the caller's hands.
    fn snapshot(&self) -> Arc<Config>;
}

impl ConfigSource for ConfigHandle {
    fn snapshot(&self) -> Arc<Config> {
        ConfigHandle::snapshot(self)
    }
}

impl ConfigSource for ConfigFile {
    fn snapshot(&self) -> Arc<Config> {
        ConfigFile::snapshot(self)
    }
}

/// The configuration file and the configuration read from it.
pub struct ConfigFile {
    path: Option<PathBuf>,
    handle: ConfigHandle,
    seen: Mutex<Option<Stamp>>,
}

impl ConfigFile {
    pub fn new(path: Option<PathBuf>) -> Self {
        Self {
            path,
            handle: ConfigHandle::default(),
            seen: Mutex::new(None),
        }
    }

    /// The file that `locate` finds.
    pub fn locate() -> Self {
        Self::new(locate())
    }

    pub fn path(&self) -> Option<&Path> {
        self.path.as_deref()
    }

    /// The current configuration, read again when the file changed since the last call.
    pub fn snapshot(&self) -> Arc<Config> {
        if let Some(path) = &self.path {
            let stamp = stamp_of(path);
            let mut seen = self
                .seen
                .lock()
                .unwrap_or_else(std::sync::PoisonError::into_inner);
            if *seen != Some(stamp) {
                *seen = Some(stamp);
                self.handle.replace(read_config(path).unwrap_or_default());
            }
        }
        self.handle.snapshot()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reads_the_file_and_follows_changes() {
        let dir = tempfile::tempdir().expect("temp dir");
        let path = dir.path().join("config.toml");
        std::fs::write(
            &path,
            "[web_ui]\nport = 9191\n[feedback]\nbackend_max_wait = 123\nunknown_key = 1\n",
        )
        .expect("write");
        let file = ConfigFile::new(Some(path.clone()));
        let config = file.snapshot();
        assert_eq!(config.web_ui.port, 9191);
        assert_eq!(config.feedback.backend_max_wait, 123);
        assert_eq!(
            config.feedback.extra.get("unknown_key"),
            Some(&Value::from(1))
        );

        std::fs::write(&path, "[web_ui]\nport = 9292\n# longer than before\n").expect("write");
        assert_eq!(file.snapshot().web_ui.port, 9292);
    }

    #[test]
    fn a_missing_or_broken_file_leaves_the_defaults() {
        let dir = tempfile::tempdir().expect("temp dir");
        let missing = ConfigFile::new(Some(dir.path().join("none.toml")));
        assert_eq!(*missing.snapshot(), Config::default());

        let broken = dir.path().join("broken.toml");
        std::fs::write(&broken, "[web_ui\nport =").expect("write");
        assert_eq!(*ConfigFile::new(Some(broken)).snapshot(), Config::default());

        let mistyped = dir.path().join("mistyped.toml");
        std::fs::write(&mistyped, "[web_ui]\nport = \"x\"\n").expect("write");
        assert_eq!(
            *ConfigFile::new(Some(mistyped)).snapshot(),
            Config::default()
        );
    }
}

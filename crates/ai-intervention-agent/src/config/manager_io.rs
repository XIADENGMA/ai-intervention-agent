//! Export, import, backup and restore of the config. A port of
//! `config_modules/io_operations.py`.

use std::fs;
use std::path::{Path, PathBuf};

use serde_json::{Map, Value};

use super::error::ConfigError;
use super::files;
use super::manager::{
    ConfigManager, NETWORK_SECURITY, is_toml, make_parent_dir, without_network_security,
    write_failure,
};
use super::pyjson::dumps_indent2;
use super::timefmt::export_stamp;
use super::toml_engine::dump_toml;

/// `_deep_merge`: tables merge, any other value replaces what is there.
pub(super) fn deep_merge(base: &mut Map<String, Value>, update: &Map<String, Value>) {
    for (key, value) in update {
        match (base.get_mut(key), value) {
            (Some(Value::Object(inner)), Value::Object(incoming)) => deep_merge(inner, incoming),
            _ => {
                base.insert(key.clone(), value.clone());
            }
        }
    }
}

fn table_of(value: Option<&Value>) -> Option<Map<String, Value>> {
    match value {
        Some(Value::Object(map)) => Some(map.clone()),
        _ => None,
    }
}

impl ConfigManager {
    /// The restored config as text in the format of the file, written over it. Returns the text.
    fn write_restored(
        &self,
        file: &Path,
        restored: &Map<String, Value>,
    ) -> Result<String, ConfigError> {
        make_parent_dir(file)?;
        let content: String = if is_toml(file) {
            dump_toml(restored)?
        } else {
            dumps_indent2(&Value::Object(restored.clone()))
        };
        self.shared.atomic_write_config(file, &content)?;
        Ok(content)
    }

    /// The config in memory with a time stamp and a version, as a table. With
    /// `include_network_security` the section of that name is added next to the config, because
    /// the config itself never holds it. The stamp is UTC.
    pub fn export_config(&self, include_network_security: bool) -> Map<String, Value> {
        let mut st = self.shared.lock();
        let mut data = Map::new();
        data.insert(
            "exported_at".to_owned(),
            Value::from(export_stamp(self.shared.clock.unix_seconds())),
        );
        data.insert("version".to_owned(), Value::from("1.0"));
        data.insert(
            "config".to_owned(),
            Value::Object(without_network_security(st.config.clone())),
        );
        if include_network_security {
            let section = self.shared.network_security_config(&mut st);
            data.insert(NETWORK_SECURITY.to_owned(), Value::Object(section));
        }
        data
    }

    /// Bring a config in, merged into the one in memory or in place of it. `config_data` is an
    /// export (with a `config` key) or a bare config. A `network_security` table goes through
    /// its own validation and write. The section is not written with `save` off. `false` when
    /// the data is not a table, or the section could not be written. What was merged stays in
    /// memory then.
    ///
    /// With `save` the imported top-level keys wait for the write as whole sections. When the
    /// write comes, each of them replaces its section in memory. A section that was merged
    /// loses the keys that the import did not name, until the next load of the file. Python
    /// does that too.
    pub fn import_config(&self, config_data: &Value, merge: bool, save: bool) -> bool {
        let Value::Object(top) = config_data else {
            tracing::error!("import failed: the config data must be a table");
            return false;
        };
        let mut network_security = table_of(top.get(NETWORK_SECURITY));
        let actual = if top.contains_key("config") {
            top.get("config")
        } else {
            Some(config_data)
        };
        let Some(Value::Object(actual)) = actual else {
            tracing::error!("import failed: the config data must be a table (the config key)");
            return false;
        };
        if network_security.is_none() {
            network_security = table_of(actual.get(NETWORK_SECURITY));
        }
        let mut without_ns = actual.clone();
        without_ns.shift_remove(NETWORK_SECURITY);

        {
            let mut st = self.shared.lock();
            if merge {
                deep_merge(&mut st.config, &without_ns);
                tracing::info!("config merged in");
            } else {
                st.config = without_ns.clone();
                tracing::info!("config replaced by the import");
            }
            if save {
                for (key, value) in &without_ns {
                    st.pending.insert(key.clone(), value.clone());
                }
                if let Err(error) = self.shared.schedule_save(&mut st) {
                    tracing::error!("import failed: {error}");
                    return false;
                }
            }
        }

        if let Some(section) = network_security
            && let Err(error) =
                self.set_network_security_config(&Value::Object(section), save, false)
        {
            tracing::error!("importing network_security failed: {error}");
            return false;
        }
        self.shared.trigger_callbacks();
        true
    }

    /// Write [`export_config`](Self::export_config) with the section, as JSON, to `backup_path`
    /// or to the config file's name with `.backup` added. The file holds the API token, so only
    /// the owner can read it, also when an older backup of mode 0644 is overwritten. Returns the
    /// path.
    pub fn backup_config(&self, backup_path: Option<&Path>) -> Result<PathBuf, ConfigError> {
        let path = match backup_path {
            Some(path) => path.to_path_buf(),
            None => {
                let mut name = self.config_file().into_os_string();
                name.push(".backup");
                PathBuf::from(name)
            }
        };
        let text = dumps_indent2(&Value::Object(self.export_config(true)));
        files::write_text_owner_only(&path, &text, true)
            .map_err(|source| write_failure(&path, source))?;
        tracing::info!("config backed up to {}", path.display());
        Ok(path)
    }

    /// Replace the config file with a backup and load it. The file is written fresh from the
    /// backup, so its comments are gone. `false` when the backup is missing or is no table, or
    /// when anything fails on the way.
    pub fn restore_config(&self, backup_path: &Path) -> bool {
        let backup = match fs::read(backup_path) {
            Ok(bytes) => match String::from_utf8(bytes) {
                Ok(text) => serde_json::from_str::<Value>(&text).map_err(|e| e.to_string()),
                Err(error) => Err(error.to_string()),
            },
            Err(error) if error.kind() == std::io::ErrorKind::NotFound => {
                tracing::error!("backup file does not exist: {}", backup_path.display());
                return false;
            }
            Err(error) => Err(error.to_string()),
        };
        let backup = match backup {
            Ok(Value::Object(map)) => map,
            Ok(_) => {
                tracing::error!("restoring failed: the backup must hold a table");
                return false;
            }
            Err(error) => {
                tracing::error!("the backup file cannot be read: {error}");
                return false;
            }
        };
        let restored = if backup.contains_key("config") {
            let Some(mut restored) = table_of(backup.get("config")) else {
                tracing::error!("restoring failed: the config in the backup must be a table");
                return false;
            };
            if let Some(section) = table_of(backup.get(NETWORK_SECURITY)) {
                restored.insert(NETWORK_SECURITY.to_owned(), Value::Object(section));
            }
            restored
        } else {
            backup
        };

        {
            let mut st = self.shared.lock();
            match self.write_restored(&st.config_file, &restored) {
                Ok(content) => st.original_content = Some(content),
                Err(error) => {
                    tracing::error!("restoring the config failed: {error}");
                    return false;
                }
            }
            self.shared.update_file_mtime(&mut st);
            self.shared.load_config(&mut st);
            self.shared.invalidate_all_caches(&mut st);
        }
        self.shared.trigger_callbacks();
        tracing::info!("config restored from {}", backup_path.display());
        true
    }
}

//! The `network_security` section of the manager. A port of `config_modules/network_security.py`.
//!
//! The section decides who may reach the server, so it is handled apart from the rest. It is not
//! held in memory with the other sections. A read goes to the file, with a copy that is valid for
//! 30 seconds. A write changes that one section in the text of the file. A file that cannot be
//! read gives the last section that worked, or a section that lets this machine in and nobody
//! else, and never a wider one.

use std::path::Path;

use serde_json::{Map, Value};

use crate::pycompat::strip;

use super::error::ConfigError;
use super::files::{self, AtomicWrite};
use super::manager::{
    ConfigManager, NETWORK_SECURITY, NetworkSecurityCache, Shared, State, exists, into_table,
    is_toml, make_parent_dir, parse_content, read_config_text, validate_config_structure,
    write_failure,
};
use super::netsec::{network_security_when_unreadable, validate_network_security};
use super::network::blocked_ips_problem;
use super::pyjson::dumps_indent2;
use super::pyrepr::py_type_name;
use super::sections::section_defaults;
use super::toml_engine::{dump_toml, is_config_content_error, save_network_security_toml};

/// How long a read of the section is reused.
const CACHE_TTL_SECONDS: f64 = 30.0;

/// The fields that `update_network_security_config` takes. Any other key is ignored.
const UPDATABLE_FIELDS: [&str; 7] = [
    "bind_interface",
    "allowed_networks",
    "blocked_ips",
    "trusted_hosts",
    "trusted_proxy_hops",
    "api_token",
    "api_token_rotated_at",
];

impl Shared {
    /// `get_network_security_config`.
    pub(super) fn network_security_config(&self, st: &mut State) -> Map<String, Value> {
        let now = self.clock.monotonic_seconds();
        if let Some(cache) = &st.ns_cache
            && now - cache.stored_at < CACHE_TTL_SECONDS
        {
            tracing::debug!("cached network_security config used");
            return cache.value.clone();
        }
        match self.read_network_security(st, now) {
            Ok(section) => section,
            Err(error) => Self::network_security_when_unreadable(st, &error),
        }
    }

    fn read_network_security(
        &self,
        st: &mut State,
        now: f64,
    ) -> Result<Map<String, Value>, ConfigError> {
        let defaults = || Value::Object(section_defaults(NETWORK_SECURITY).unwrap_or_default());
        if !exists(&st.config_file)? {
            let result = validate_network_security(&defaults());
            st.ns_cache = Some(NetworkSecurityCache {
                value: result.clone(),
                stored_at: now,
            });
            return Ok(result);
        }
        let content = read_config_text(&st.config_file)?;
        let full = into_table(parse_content(&st.config_file, &content)?)?;
        validate_config_structure(&st.config_file, &content)?;

        let section = match full.get(NETWORK_SECURITY) {
            None | Some(Value::Null) => Map::new(),
            Some(Value::Object(section)) => section.clone(),
            Some(other) => {
                // The type and not the content: that line may be a token pasted in the wrong
                // place.
                return Err(ConfigError::Content(format!(
                    "network_security 不是表（table），实际类型 {}；要写成 [network_security] \
                     再在下面写各项",
                    py_type_name(other)
                )));
            }
        };
        if let Some(problem) =
            blocked_ips_problem(section.get("blocked_ips").unwrap_or(&Value::Null))
        {
            // The problem has types and positions only, never an entry of the list.
            return Err(ConfigError::Content(format!(
                "network_security.blocked_ips {problem}；读不懂的地址拦不住，\
                 这一段先不当成一份能用的配置"
            )));
        }
        let raw = if section.is_empty() {
            tracing::debug!("no network_security in the config file, the defaults are used");
            defaults()
        } else {
            Value::Object(section)
        };
        let validated = validate_network_security(&raw);
        st.ns_cache = Some(NetworkSecurityCache {
            value: validated.clone(),
            stored_at: now,
        });
        st.ns_last_good = Some(validated.clone());
        tracing::debug!("network_security config cache updated");
        Ok(validated)
    }

    /// `_network_security_when_unreadable`. The server does not know what the user wants, so
    /// it opens nothing: a server that already runs keeps the section it has, and a fresh one
    /// listens on this machine only and lets this machine in only.
    fn network_security_when_unreadable(st: &State, error: &ConfigError) -> Map<String, Value> {
        let file = st.config_file.display();
        // A mistake in the file is told in one line and the trace stays for DEBUG. A file that
        // cannot be read at all carries the trace on the error line. `exc_info` is the field
        // that stands for the trace that Python's logging writes below a line.
        let content_error = is_config_content_error(error);
        if st.ns_last_good.is_some() {
            if content_error {
                tracing::error!(
                    "读取 network_security 配置失败，沿用上一次读到的配置，\
                     {file} 修好后自动恢复: {error}"
                );
            } else {
                tracing::error!(
                    exc_info = ?error,
                    "读取 network_security 配置失败，沿用上一次读到的配置，\
                     {file} 修好后自动恢复: {error}"
                );
            }
        } else if content_error {
            tracing::error!(
                "读取 network_security 配置失败，又没有上一份可用的配置，按最保守的方式运行：\
                 只监听本机（127.0.0.1）、只放行本机访问。{file} 修好后访问控制\
                 自动恢复，监听地址在下次启动服务时恢复: {error}"
            );
        } else {
            tracing::error!(
                exc_info = ?error,
                "读取 network_security 配置失败，又没有上一份可用的配置，按最保守的方式运行：\
                 只监听本机（127.0.0.1）、只放行本机访问。{file} 修好后访问控制\
                 自动恢复，监听地址在下次启动服务时恢复: {error}"
            );
        }
        if content_error {
            tracing::debug!(exc_info = ?error, "读取 network_security 配置失败的调用栈");
        }
        network_security_when_unreadable(st.ns_last_good.as_ref())
    }

    /// `_save_network_security_config_immediate`: write the section into the file now. A file
    /// that another program changed is read again first, and only this section is changed in
    /// what comes in, so the edit of the other program stays.
    fn save_network_security_immediate(
        &self,
        st: &mut State,
        validated: &Map<String, Value>,
    ) -> Result<(), ConfigError> {
        if st.on_disk_invalid {
            return Err(ConfigError::UnreadableOnDisk(st.config_file.clone()));
        }
        match exists(&st.config_file) {
            Ok(true) => {}
            Ok(false) => {
                if let Err(error) = self.create_default_config_file(st) {
                    tracing::debug!(
                        "the default config file cannot be created, the read below decides: {error}"
                    );
                }
            }
            Err(error) => tracing::debug!("the config file cannot be examined: {error}"),
        }

        let content = if exists(&st.config_file)? {
            read_config_text(&st.config_file).map_err(|error| match error {
                ConfigError::Content(message) => {
                    ConfigError::Other(format!("cannot read the config file: {message}"))
                }
                other => other,
            })?
        } else {
            String::new()
        };

        if content != st.original_content.as_deref().unwrap_or("") {
            self.reload(st);
            if st.on_disk_invalid {
                return Err(ConfigError::UnreadableOnDisk(st.config_file.clone()));
            }
        }

        if is_toml(&st.config_file) {
            let original = st.original_content.as_deref().unwrap_or("");
            let new_content = if !content.is_empty() || !original.is_empty() {
                save_network_security_toml(st.original_content.as_deref(), validated)?
            } else {
                let only = Map::from_iter([(
                    NETWORK_SECURITY.to_owned(),
                    Value::Object(validated.clone()),
                )]);
                dump_toml(&only)?
            };
            self.atomic_write_config(&st.config_file, &new_content)?;
            st.original_content = Some(new_content);
            self.update_file_mtime(st);
            return Ok(());
        }

        let mut full = if strip(&content).is_empty() {
            Map::new()
        } else {
            match serde_json::from_str::<Value>(&content) {
                Ok(Value::Object(map)) => map,
                _ => Map::new(),
            }
        };
        full.insert(
            NETWORK_SECURITY.to_owned(),
            Value::Object(validated.clone()),
        );
        let new_content = dumps_indent2(&Value::Object(full));
        self.atomic_write_config(&st.config_file, &new_content)?;
        st.original_content = Some(new_content);
        self.update_file_mtime(st);
        Ok(())
    }

    /// `_atomic_write_config`.
    pub(super) fn atomic_write_config(
        &self,
        path: &Path,
        content: &str,
    ) -> Result<(), ConfigError> {
        make_parent_dir(path)?;
        files::atomic_write_text(
            path,
            content,
            AtomicWrite {
                keep_existing_mode: true,
                ..AtomicWrite::default()
            },
        )
        .map_err(|source| write_failure(path, source))
    }

    fn remember_network_security(&self, st: &mut State, validated: Map<String, Value>) {
        st.ns_cache = Some(NetworkSecurityCache {
            value: validated.clone(),
            stored_at: self.clock.monotonic_seconds(),
        });
        st.ns_last_good = Some(validated);
    }
}

impl ConfigManager {
    /// The `network_security` section, validated. See the module text for what a file that
    /// cannot be read gives.
    pub fn get_network_security_config(&self) -> Map<String, Value> {
        let mut st = self.shared.lock();
        self.shared.network_security_config(&mut st)
    }

    /// Replace the whole section. `config` is validated: every item that is wrong gets its
    /// safe default. With `save` the file is written at once, not after the pause.
    pub fn set_network_security_config(
        &self,
        config: &Value,
        save: bool,
        trigger_callbacks: bool,
    ) -> Result<(), ConfigError> {
        let validated = validate_network_security(config);
        {
            let mut st = self.shared.lock();
            if save {
                self.shared
                    .save_network_security_immediate(&mut st, &validated)?;
            }
            self.shared.invalidate_all_caches(&mut st);
            self.shared.remember_network_security(&mut st, validated);
        }
        if trigger_callbacks {
            self.shared.trigger_callbacks();
        }
        Ok(())
    }

    /// Change some items of the section. A key that is not an item of the section is ignored,
    /// and `enable_access_control` is the old name of `access_control_enabled`.
    pub fn update_network_security_config(
        &self,
        updates: &Map<String, Value>,
        save: bool,
        trigger_callbacks: bool,
    ) -> Result<(), ConfigError> {
        {
            let mut st = self.shared.lock();
            let mut merged = self.shared.network_security_config(&mut st);
            for (key, value) in updates {
                if UPDATABLE_FIELDS.contains(&key.as_str()) {
                    merged.insert(key.clone(), value.clone());
                } else if key == "access_control_enabled" || key == "enable_access_control" {
                    merged.insert("access_control_enabled".to_owned(), value.clone());
                } else {
                    tracing::warn!("unknown network_security field ignored: {key}");
                }
            }
            let validated = validate_network_security(&Value::Object(merged));
            if save {
                self.shared
                    .save_network_security_immediate(&mut st, &validated)?;
            }
            self.shared.invalidate_all_caches(&mut st);
            self.shared.remember_network_security(&mut st, validated);
        }
        if trigger_callbacks {
            self.shared.trigger_callbacks();
        }
        Ok(())
    }
}

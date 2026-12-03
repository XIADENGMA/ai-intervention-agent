//! The config manager. A port of `ConfigManager` in `config_manager.py`.
//!
//! The manager owns the config file. It loads it with the defaults merged in, serves reads
//! from memory, takes changes, and writes them back after a pause of three seconds, so that a
//! burst of changes makes one write. The text of the file is changed in place, so the comments
//! of the person who wrote it stay. The `network_security` section is never held in memory. It
//! is read from the file and written to it directly, and a file that cannot be read gives the
//! last good section, or loopback only.
//!
//! One mutex guards all state. Python used a re-entrant lock and called public methods from
//! inside the lock. Here the inner steps take the locked state as an argument, so no step locks
//! twice. Callbacks run after the lock is released.
//!
//! Left out on purpose: the per-section cache with its time to live and its statistics. It sat
//! in front of a validation that costs microseconds, and nothing outside the tests of the cache
//! asked for it. [`ConfigManager::cache_epoch`] stays, because a reader that keeps derived data
//! needs to know that the config was replaced.

use std::fs;
use std::io;
use std::panic::{AssertUnwindSafe, catch_unwind};
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex, MutexGuard, Weak};
use std::time::Duration;

use serde_json::{Map, Value};

use crate::clock::{Clock, SystemClock};
use crate::pycompat::strip;

use super::error::ConfigError;
use super::files::{self, AtomicWrite, ReadError};
use super::jsonc;
use super::paths::{self, DEFAULT_CONFIG_TEMPLATE, PathContext};
use super::pyjson::{dumps_indent2, py_equal};
use super::pyrepr::{py_str, py_truthy};
use super::redact::sanitize_config_value_for_log;
use super::sections::{default_config, validate_section};
use super::timers::{Job, ThreadTimers, TimerHandle, Timers};
use super::toml_engine::{self, dump_toml, is_config_content_error, save_toml_with_comments};
use super::utils::{apply_legacy_key_aliases, clamp_value, truncate_string};
use super::watcher::WatcherState;

pub(super) const NETWORK_SECURITY: &str = "network_security";

/// The pause between a change and the write. Changes in the pause share one write.
const SAVE_DELAY: Duration = Duration::from_secs(3);

/// A function that runs after the config changed. It takes no arguments and reads what it
/// needs from the manager.
pub type ConfigCallback = Arc<dyn Fn() + Send + Sync>;

/// The section as it was read, and when. A copy is valid for 30 seconds or until a change.
pub(super) struct NetworkSecurityCache {
    pub(super) value: Map<String, Value>,
    pub(super) stored_at: f64,
}

pub(super) struct State {
    pub(super) config_file: PathBuf,
    /// The config in memory, without `network_security`.
    pub(super) config: Map<String, Value>,
    /// The text of the file as this process last read or wrote it.
    pub(super) original_content: Option<String>,
    /// Keys set with a save that the write has not applied yet.
    pub(super) pending: Map<String, Value>,
    pub(super) save_timer: Option<TimerHandle>,
    /// The file on disk could not be read as a config. Nothing is written over it.
    pub(super) on_disk_invalid: bool,
    pub(super) ns_cache: Option<NetworkSecurityCache>,
    /// The section that is in force. It outlives a cache reset, because a file that turns
    /// unreadable is when it is needed most.
    pub(super) ns_last_good: Option<Map<String, Value>>,
    pub(super) last_file_mtime: f64,
    pub(super) callbacks: Vec<ConfigCallback>,
    pub(super) epoch: u64,
    pub(super) watcher: WatcherState,
}

pub(super) struct Shared {
    pub(super) state: Mutex<State>,
    /// The caller named the file, so an old format file is not migrated.
    pub(super) explicit_path: bool,
    pub(super) clock: Arc<dyn Clock>,
    timers: Arc<dyn Timers>,
    me: Weak<Shared>,
}

/// The manager of one config file. A copy is another handle on the same manager.
#[derive(Clone)]
pub struct ConfigManager {
    pub(super) shared: Arc<Shared>,
}

impl Drop for Shared {
    /// The program ends without an explicit shutdown: a change that waits for its write is
    /// still written, as Python's exit hook does.
    fn drop(&mut self) {
        self.shutdown();
    }
}

const NULL: Value = Value::Null;

pub(super) fn is_toml(path: &Path) -> bool {
    path.extension()
        .is_some_and(|extension| extension.to_string_lossy().to_lowercase() == "toml")
}

fn read_failure(path: &Path, source: io::Error) -> ConfigError {
    ConfigError::Read {
        path: path.to_path_buf(),
        source,
    }
}

pub(super) fn write_failure(path: &Path, source: io::Error) -> ConfigError {
    ConfigError::Write {
        path: path.to_path_buf(),
        source,
    }
}

pub(super) fn exists(path: &Path) -> Result<bool, ConfigError> {
    paths::path_exists(path).map_err(|source| read_failure(path, source))
}

pub(super) fn read_config_text(path: &Path) -> Result<String, ConfigError> {
    files::read_text_utf8_sig(path).map_err(|error| match error {
        ReadError::Io(source) => read_failure(path, source),
        ReadError::NotUtf8(message) => ConfigError::Content(message),
    })
}

/// The parsed file: TOML for a `.toml` file, JSON for the others. JSON can be any value, which
/// the callers check where Python would fail on its first use.
pub(super) fn parse_content(path: &Path, content: &str) -> Result<Value, ConfigError> {
    if is_toml(path) {
        return toml_engine::parse_toml(content).map(Value::Object);
    }
    serde_json::from_str(content).map_err(|error| ConfigError::Content(error.to_string()))
}

pub(super) fn into_table(value: Value) -> Result<Map<String, Value>, ConfigError> {
    match value {
        Value::Object(map) => Ok(map),
        other => Err(ConfigError::Other(format!(
            "the config is a {}, not a table",
            super::pyrepr::py_type_name(&other)
        ))),
    }
}

pub(super) fn without_network_security(mut config: Map<String, Value>) -> Map<String, Value> {
    if config.shift_remove(NETWORK_SECURITY).is_some() {
        tracing::debug!("network_security left out of the config");
    }
    config
}

/// `splitlines`: more line breaks than `\n`.
fn python_lines(text: &str) -> Vec<&str> {
    const BREAKS: [char; 8] = [
        '\n', '\r', '\u{0b}', '\u{0c}', '\u{1c}', '\u{1d}', '\u{1e}', '\u{85}',
    ];
    let mut lines = Vec::new();
    let mut start = 0;
    let mut chars = text.char_indices().peekable();
    while let Some((at, c)) = chars.next() {
        if BREAKS.contains(&c) || c == '\u{2028}' || c == '\u{2029}' {
            lines.push(&text[start..at]);
            start = at + c.len_utf8();
            if c == '\r'
                && let Some(&(next, '\n')) = chars.peek()
            {
                chars.next();
                start = next + 1;
            }
        }
    }
    if start < text.len() {
        lines.push(&text[start..]);
    }
    lines
}

/// `_validate_config_structure`: only a JSON file can be damaged in a way the parser accepts,
/// by a second definition of a list that must be there once. TOML refuses a key twice itself.
/// What a value is does not matter here. `network_security` is checked item by item where it
/// is read.
pub(super) fn validate_config_structure(path: &Path, content: &str) -> Result<(), ConfigError> {
    if !is_toml(path) {
        let mut seen: Vec<&str> = Vec::new();
        for (index, line) in python_lines(content).into_iter().enumerate() {
            let stripped = strip(line);
            if stripped.is_empty() || stripped.starts_with('#') {
                continue;
            }
            for name in ["allowed_networks", "blocked_ips"] {
                if stripped.contains(&format!("\"{name}\"")) && stripped.contains('[') {
                    if seen.contains(&name) {
                        return Err(ConfigError::Validation(format!(
                            "the config file is damaged: a list is defined twice, on line {}",
                            index + 1
                        )));
                    }
                    seen.push(name);
                }
            }
        }
    }
    tracing::debug!("config file structure is valid");
    Ok(())
}

/// `_merge_config`: add the defaults that are missing, the values of the file win.
fn merge_config(default: &Map<String, Value>, current: &Map<String, Value>) -> Map<String, Value> {
    let mut result = current.clone();
    for (key, default_value) in default {
        if key == NETWORK_SECURITY {
            continue;
        }
        match (result.get(key), default_value) {
            (None, _) => {
                result.insert(key.clone(), default_value.clone());
            }
            (Some(Value::Object(existing)), Value::Object(defaults)) => {
                let merged = merge_config(defaults, existing);
                result.insert(key.clone(), Value::Object(merged));
            }
            _ => {}
        }
    }
    result.shift_remove(NETWORK_SECURITY);
    result
}

/// `config_data.get(key)` through dots, descending through tables only.
pub(super) fn lookup<'a>(config: &'a Map<String, Value>, key: &str) -> Option<&'a Value> {
    let mut parts = key.split('.');
    let mut value = config.get(parts.next()?)?;
    for part in parts {
        match value {
            Value::Object(map) => value = map.get(part)?,
            _ => return None,
        }
    }
    Some(value)
}

/// `_set_config_value`: set a dotted key, making the tables on the way. Python raises a
/// `TypeError` where the way runs through a value that is no table. What was made before that
/// point stays.
pub(super) fn set_config_value(
    config: &mut Map<String, Value>,
    key: &str,
    value: Value,
) -> Result<(), ConfigError> {
    let mut table = config;
    let mut parts = key.split('.').peekable();
    while let Some(part) = parts.next() {
        if parts.peek().is_none() {
            table.insert(part.to_owned(), value);
            return Ok(());
        }
        if !table.contains_key(part) {
            table.insert(part.to_owned(), Value::Object(Map::new()));
        }
        match table.get_mut(part) {
            Some(Value::Object(inner)) => table = inner,
            _ => {
                return Err(ConfigError::Other(format!(
                    "cannot set {key}: {part} is not a table"
                )));
            }
        }
    }
    Ok(())
}

/// The modification time as Python's `st_mtime`: whole seconds plus the nanoseconds as a
/// fraction, in one `f64`.
pub(super) fn mtime_seconds(path: &Path) -> io::Result<f64> {
    let modified = fs::metadata(path)?.modified()?;
    Ok(match modified.duration_since(std::time::UNIX_EPOCH) {
        Ok(after) => after.as_secs() as f64 + f64::from(after.subsec_nanos()) * 1e-9,
        Err(before) => {
            let before = before.duration();
            -(before.as_secs() as f64 + f64::from(before.subsec_nanos()) * 1e-9)
        }
    })
}

impl State {
    fn new(config_file: PathBuf) -> Self {
        Self {
            config_file,
            config: Map::new(),
            original_content: None,
            pending: Map::new(),
            save_timer: None,
            on_disk_invalid: false,
            ns_cache: None,
            ns_last_good: None,
            last_file_mtime: 0.0,
            callbacks: Vec::new(),
            epoch: 0,
            watcher: WatcherState::default(),
        }
    }
}

impl Shared {
    pub(super) fn lock(&self) -> MutexGuard<'_, State> {
        self.state.lock().unwrap_or_else(|e| e.into_inner())
    }

    fn config_file_has_content(st: &State) -> bool {
        fs::metadata(&st.config_file).is_ok_and(|meta| meta.len() > 0)
    }

    /// `_update_file_mtime`.
    pub(super) fn update_file_mtime(&self, st: &mut State) {
        let result = exists(&st.config_file).and_then(|there| {
            if there {
                mtime_seconds(&st.config_file)
                    .map(Some)
                    .map_err(|source| read_failure(&st.config_file, source))
            } else {
                Ok(None)
            }
        });
        match result {
            Ok(Some(mtime)) => st.last_file_mtime = mtime,
            Ok(None) => {}
            Err(error) => {
                tracing::warn!("cannot read the modification time of the config: {error}")
            }
        }
    }

    /// `invalidate_all_caches`: the next read of `network_security` goes to the file, and the
    /// epoch moves so that a reader of derived data knows.
    pub(super) fn invalidate_all_caches(&self, st: &mut State) {
        st.ns_cache = None;
        st.epoch += 1;
        tracing::debug!("all config caches invalidated");
    }

    pub(super) fn trigger_callbacks(&self) {
        let callbacks = self.lock().callbacks.clone();
        for callback in callbacks {
            if catch_unwind(AssertUnwindSafe(|| callback())).is_err() {
                tracing::error!("a config change callback panicked, the others still run");
            }
        }
    }

    /// `_migrate_jsonc_to_toml`: an old JSON or JSONC file becomes `config.toml` on the template,
    /// and the old file is kept as `<name>.bak`. `true` when it was done.
    fn migrate_jsonc_to_toml(&self, st: &mut State) -> bool {
        match self.try_migrate(st) {
            Ok(()) => true,
            Err(error) => {
                tracing::error!("JSONC to TOML migration failed: {error}");
                false
            }
        }
    }

    fn try_migrate(&self, st: &mut State) -> Result<(), ConfigError> {
        let old = st.config_file.clone();
        let new = old.with_extension("toml");
        let content = read_config_text(&old)?;
        let is_jsonc = old
            .extension()
            .is_some_and(|extension| extension.to_string_lossy().to_lowercase() == "jsonc");
        let parsed = if is_jsonc {
            jsonc::parse_jsonc(&content)
        } else {
            serde_json::from_str(&content)
        }
        .map_err(|error| ConfigError::Content(error.to_string()))?;
        let mut data = into_table(parsed)?;
        if let Some(Value::Object(mdns)) = data.get_mut("mdns")
            && mdns.get("enabled").is_none_or(Value::is_null)
        {
            mdns.insert("enabled".to_owned(), Value::from("auto"));
        }
        apply_legacy_key_aliases(&mut data);
        let text = toml_engine::overlay_on_template(DEFAULT_CONFIG_TEMPLATE, &data)?;
        files::write_text_owner_only(&new, &text, false)
            .map_err(|source| write_failure(&new, source))?;
        let mut backup_name = old.as_os_str().to_owned();
        backup_name.push(".bak");
        let backup = PathBuf::from(backup_name);
        fs::rename(&old, &backup).map_err(|source| write_failure(&old, source))?;
        tracing::info!(
            "config migrated: {} -> {} (backup: {})",
            old.display(),
            new.display(),
            backup.display()
        );
        st.config_file = new;
        Ok(())
    }

    /// `_load_config`: what is on disk replaces what is in memory. Changes that were not
    /// written are dropped and the waiting save is cancelled, because it would write the old
    /// memory over what a person just edited.
    pub(super) fn load_config(&self, st: &mut State) {
        if !st.pending.is_empty() {
            let mut keys: Vec<&str> = st.pending.keys().map(String::as_str).collect();
            keys.sort_unstable();
            tracing::warn!(
                "{} change(s) in memory were not saved and are replaced by the file, the file \
                 wins: {keys:?}",
                keys.len()
            );
            st.pending.clear();
        }
        if let Some(timer) = st.save_timer.take() {
            timer.cancel();
            tracing::debug!("a waiting save was cancelled, memory is replaced by the file");
        }

        let had_previous = !st.config.is_empty();
        let previous_config = st.config.clone();
        let previous_original = st.original_content.clone();
        let Err(error) = self.read_into(st) else {
            return;
        };

        // The texts are those of Python and of the troubleshooting guide, which quotes them for
        // the person who searches the log. `exc_info` is the field that stands for the trace
        // that Python's logging writes below a line.
        let content_error = is_config_content_error(&error);
        if content_error {
            // A mistake in the file is fixed in one line of the file. The error line names the
            // file and the place, and the trace stays for DEBUG.
            tracing::error!("加载配置文件失败: {}: {error}", st.config_file.display());
            tracing::debug!(exc_info = ?error, "加载配置文件失败的调用栈");
        } else {
            tracing::error!(exc_info = ?error, "加载配置文件失败: {error}");
        }
        if content_error && Self::config_file_has_content(st) {
            st.on_disk_invalid = true;
        }
        if had_previous {
            st.config = previous_config;
            st.original_content = previous_original;
            tracing::warn!("加载配置失败，已保留上一次成功加载的内存配置（避免回退到默认值）");
        } else {
            st.config = without_network_security(default_config());
            st.original_content = None;
            if st.on_disk_invalid {
                tracing::warn!(
                    "先用默认配置运行，不会改写这个配置文件；修好并保存后会自动重新加载"
                );
            }
        }
    }

    fn read_into(&self, st: &mut State) -> Result<(), ConfigError> {
        if exists(&st.config_file)? && !is_toml(&st.config_file) && !self.explicit_path {
            self.migrate_jsonc_to_toml(st);
        }
        if exists(&st.config_file)? {
            let content = read_config_text(&st.config_file)?;
            let full = into_table(parse_content(&st.config_file, &content)?)?;
            tracing::info!("config file loaded: {}", st.config_file.display());
            validate_config_structure(&st.config_file, &content)?;
            st.original_content = Some(content);
            st.config = full
                .into_iter()
                .filter(|(key, _)| key != NETWORK_SECURITY)
                .collect();
            apply_legacy_key_aliases(&mut st.config);
        } else {
            st.config = without_network_security(default_config());
            st.original_content = None;
            self.create_default_config_file(st)?;
            tracing::info!("default config file created: {}", st.config_file.display());
        }
        let defaults = without_network_security(default_config());
        st.config = merge_config(&defaults, &st.config);
        st.on_disk_invalid = false;
        Ok(())
    }

    /// `_create_default_config_file`: the template with its comments for a TOML file, the
    /// defaults as JSON for another. When that fails, JSON text goes to the same path, which
    /// Python does too, even where the name ends in `.toml`.
    pub(super) fn create_default_config_file(&self, st: &mut State) -> Result<(), ConfigError> {
        let outcome = self.write_default_file(st);
        let Err(error) = outcome else {
            return Ok(());
        };
        tracing::error!("cannot create the default config file: {error}");
        let defaults = without_network_security(default_config());
        let content = dumps_indent2(&Value::Object(defaults));
        match files::write_text_owner_only(&st.config_file, &content, false) {
            Ok(()) => {
                st.original_content = Some(content);
                tracing::info!(
                    "JSON config file created as a fallback: {}",
                    st.config_file.display()
                );
                Ok(())
            }
            Err(fallback) => {
                tracing::error!("the fallback config file cannot be created either: {fallback}");
                Err(write_failure(&st.config_file, fallback))
            }
        }
    }

    fn write_default_file(&self, st: &mut State) -> Result<(), ConfigError> {
        make_parent_dir(&st.config_file)?;
        if is_toml(&st.config_file) {
            fs::write(&st.config_file, DEFAULT_CONFIG_TEMPLATE)
                .map_err(|source| write_failure(&st.config_file, source))?;
            files::restrict_to_owner(&st.config_file);
            st.original_content = Some(DEFAULT_CONFIG_TEMPLATE.to_owned());
            tracing::info!(
                "default config file created from the template: {}",
                st.config_file.display()
            );
        } else {
            let defaults = without_network_security(default_config());
            let content = dumps_indent2(&Value::Object(defaults));
            files::write_text_owner_only(&st.config_file, &content, false)
                .map_err(|source| write_failure(&st.config_file, source))?;
            st.original_content = Some(content);
            tracing::info!("default config file created: {}", st.config_file.display());
        }
        Ok(())
    }

    /// `_schedule_save`: one timer at a time. A new change takes the place of the one waiting.
    pub(super) fn schedule_save(&self, st: &mut State) -> Result<(), ConfigError> {
        if let Some(timer) = st.save_timer.take() {
            timer.cancel();
        }
        let me = self.me.clone();
        let job: Job = Box::new(move || {
            if let Some(shared) = me.upgrade() {
                shared.delayed_save();
            }
        });
        let timer = self.timers.after(SAVE_DELAY, job).map_err(|source| {
            ConfigError::Other(format!("cannot start the save timer: {source}"))
        })?;
        st.save_timer = Some(timer);
        tracing::debug!("config save scheduled in {} s", SAVE_DELAY.as_secs());
        Ok(())
    }

    /// `_delayed_save`: the timer's job.
    fn delayed_save(&self) {
        let mut st = self.lock();
        st.save_timer = None;
        let result = self
            .apply_pending(&mut st)
            .and_then(|()| self.save_config_immediate(&mut st));
        match result {
            Ok(()) => tracing::debug!("delayed config save done"),
            Err(error) => tracing::error!("delayed config save failed: {error}"),
        }
    }

    /// The keys that wait are set again, in the order they came. A key set to a value and then
    /// changed through a whole section is set to the old value again here. Python does that
    /// too.
    fn apply_pending(&self, st: &mut State) -> Result<(), ConfigError> {
        if st.pending.is_empty() {
            return Ok(());
        }
        tracing::debug!("applying {} pending config change(s)", st.pending.len());
        let pending: Vec<(String, Value)> = st
            .pending
            .iter()
            .map(|(key, value)| (key.clone(), value.clone()))
            .collect();
        for (key, value) in pending {
            set_config_value(&mut st.config, &key, value)?;
        }
        st.pending.clear();
        Ok(())
    }

    /// `force_save`.
    pub(super) fn force_save(&self, st: &mut State) -> Result<(), ConfigError> {
        if let Some(timer) = st.save_timer.take() {
            timer.cancel();
        }
        self.apply_pending(st)?;
        self.save_config_immediate(st)?;
        tracing::debug!("forced config save done");
        Ok(())
    }

    /// `_json_to_save`: the JSON text keeps the `network_security` section of the last text
    /// read or written, in its place. Memory does not hold it, and without this every save
    /// would delete it.
    fn json_to_save(st: &State) -> Map<String, Value> {
        let text = st
            .original_content
            .as_deref()
            .filter(|text| !text.is_empty());
        let previous = serde_json::from_str::<Value>(text.unwrap_or("{}")).ok();
        let Some(Value::Object(previous)) = previous else {
            return st.config.clone();
        };
        if !previous.contains_key(NETWORK_SECURITY) {
            return st.config.clone();
        }
        let mut data = Map::new();
        for (key, old) in &previous {
            if key == NETWORK_SECURITY {
                data.insert(key.clone(), old.clone());
            } else if let Some(current) = st.config.get(key) {
                data.insert(key.clone(), current.clone());
            }
        }
        for (key, value) in &st.config {
            if !data.contains_key(key) {
                data.insert(key.clone(), value.clone());
            }
        }
        data
    }

    /// `_changed_on_disk_since_last_seen`: the file is not what this process last read or
    /// wrote. A file that cannot be read cannot be compared, so it counts as not changed. One
    /// that is not UTF-8 was not written here.
    pub(super) fn changed_on_disk_since_last_seen(st: &State) -> bool {
        match files::read_text_utf8_sig(&st.config_file) {
            Err(ReadError::NotUtf8(_)) => true,
            Err(ReadError::Io(_)) => false,
            Ok(on_disk) => on_disk != st.original_content.as_deref().unwrap_or(""),
        }
    }

    /// `_save_config_immediate`: write the file now, atomically, unless the text is the same
    /// as before, or the file on disk cannot be read, or another program changed it. A file
    /// that cannot be read is never overwritten. One that another program changed is read
    /// again instead, because the save may hold memory that is older than the file.
    pub(super) fn save_config_immediate(&self, st: &mut State) -> Result<(), ConfigError> {
        if st.on_disk_invalid {
            tracing::warn!(
                "{} cannot be parsed (see the load error before), writing is skipped so that \
                 your content stays; it is loaded again after a fix, and deleting it makes the \
                 next start create the defaults",
                st.config_file.display()
            );
            return Ok(());
        }
        let result = self.write_config(st);
        if let Err(error) = &result {
            tracing::error!("cannot save the config file: {error}");
        }
        result
    }

    fn write_config(&self, st: &mut State) -> Result<(), ConfigError> {
        make_parent_dir(&st.config_file)?;
        let toml = is_toml(&st.config_file);
        let has_original = st
            .original_content
            .as_deref()
            .is_some_and(|text| !text.is_empty());
        let content = if toml && has_original {
            save_toml_with_comments(st.original_content.as_deref(), &st.config)?
        } else if toml {
            dump_toml(&st.config)?
        } else {
            dumps_indent2(&Value::Object(Self::json_to_save(st)))
        };

        if st.original_content.as_deref() == Some(content.as_str()) && exists(&st.config_file)? {
            tracing::debug!(
                "config content unchanged, not written: {}",
                st.config_file.display()
            );
            return Ok(());
        }
        if Self::changed_on_disk_since_last_seen(st) {
            tracing::warn!(
                "the config file changed after this process last read or wrote it (another \
                 program or a manual edit), so unsaved changes here are dropped and it is \
                 loaded again: {}",
                st.config_file.display()
            );
            self.reload(st);
            return Ok(());
        }
        files::atomic_write_text(
            &st.config_file,
            &content,
            AtomicWrite {
                keep_existing_mode: true,
                ..AtomicWrite::default()
            },
        )
        .map_err(|source| write_failure(&st.config_file, source))?;
        st.original_content = Some(content);
        tracing::debug!(
            "config file written atomically: {}",
            st.config_file.display()
        );

        self.validate_saved_config(st)?;
        self.update_file_mtime(st);
        Ok(())
    }

    /// `_validate_saved_config`: what was written still parses.
    fn validate_saved_config(&self, st: &State) -> Result<(), ConfigError> {
        let result = read_config_text(&st.config_file).and_then(|content| {
            parse_content(&st.config_file, &content)?;
            validate_config_structure(&st.config_file, &content)
        });
        match &result {
            Ok(()) => tracing::debug!("saved config file checked"),
            Err(error) => tracing::error!("the saved config file does not pass the check: {error}"),
        }
        result
    }

    /// `reload`: memory is replaced by the file and the caches are reset.
    pub(super) fn reload(&self, st: &mut State) {
        tracing::info!("reloading the config file");
        self.load_config(st);
        self.invalidate_all_caches(st);
    }

    /// `get_section` for a section that is held in memory.
    pub(super) fn section(&self, st: &mut State, section: &str) -> Map<String, Value> {
        if section == NETWORK_SECURITY {
            return self.network_security_config(st);
        }
        let raw = lookup(&st.config, section).cloned().unwrap_or(Value::Null);
        validate_section(section, &raw)
    }

    /// `shutdown`: a change that waits for its write is written, the watcher stops, the timer
    /// is cancelled. It writes only when something waits. Memory holds the defaults for every
    /// key that a short file lacks, so a save without a change would add them to the file, and
    /// other programs would see an edit that nobody made.
    pub(super) fn shutdown(&self) {
        {
            let mut st = self.lock();
            if (st.save_timer.is_some() || !st.pending.is_empty())
                && let Err(error) = self.force_save(&mut st)
            {
                tracing::debug!("the save at shutdown failed, ignored: {error}");
            }
        }
        self.stop_file_watcher();
        if let Some(timer) = self.lock().save_timer.take() {
            timer.cancel();
        }
    }
}

pub(super) fn make_parent_dir(path: &Path) -> Result<(), ConfigError> {
    match path.parent() {
        Some(parent) if !parent.as_os_str().is_empty() => {
            fs::create_dir_all(parent).map_err(|source| write_failure(parent, source))
        }
        _ => Ok(()),
    }
}

impl ConfigManager {
    /// `ConfigManager(config_file)` for this process: the real environment, clock and timers.
    pub fn open(config_file: &str) -> Self {
        Self::open_in(
            config_file,
            &PathContext::process(),
            Arc::new(SystemClock::new()),
            Arc::new(ThreadTimers),
        )
    }

    /// Open with the pieces a test replaces. The file watcher does not start here.
    pub fn open_in(
        config_file: &str,
        ctx: &PathContext<'_>,
        clock: Arc<dyn Clock>,
        timers: Arc<dyn Timers>,
    ) -> Self {
        let explicit_path = paths::is_explicit_config_path(config_file, ctx);
        let path = paths::find_config_file(ctx, config_file, clock.unix_seconds());
        let shared = Arc::new_cyclic(|me| Shared {
            state: Mutex::new(State::new(path)),
            explicit_path,
            clock,
            timers,
            me: me.clone(),
        });
        {
            let mut st = shared.lock();
            shared.load_config(&mut st);
            shared.update_file_mtime(&mut st);
        }
        Self { shared }
    }

    pub fn config_file(&self) -> PathBuf {
        self.shared.lock().config_file.clone()
    }

    /// The value at a dotted key, or `None`.
    pub fn get(&self, key: &str) -> Option<Value> {
        lookup(&self.shared.lock().config, key).cloned()
    }

    /// The value at a dotted key, or `default`.
    pub fn get_or(&self, key: &str, default: Value) -> Value {
        self.get(key).unwrap_or(default)
    }

    /// Set a dotted key. A value that equals the one in memory changes nothing. With `save`
    /// the write follows after the pause; without it the change stays in memory. A key under
    /// `network_security` goes to its own writer.
    pub fn set(&self, key: &str, value: Value, save: bool) -> Result<(), ConfigError> {
        if key == NETWORK_SECURITY {
            if !value.is_object() {
                return Err(ConfigError::Validation(
                    "network_security must be an object (dict)".to_owned(),
                ));
            }
            return self.set_network_security_config(&value, save, true);
        }
        if let Some(field) = key.strip_prefix("network_security.") {
            if field.is_empty() || field.contains('.') {
                return Err(ConfigError::Validation(
                    "only a first-level field can be set: network_security.<field>".to_owned(),
                ));
            }
            let updates = Map::from_iter([(field.to_owned(), value)]);
            return self.update_network_security_config(&updates, save, true);
        }

        {
            let mut st = self.shared.lock();
            if py_equal(lookup(&st.config, key).unwrap_or(&NULL), &value) {
                tracing::debug!(
                    "config value unchanged, skipped: {key} = {}",
                    sanitize_config_value_for_log(key, &value)
                );
                return Ok(());
            }
            let shown = sanitize_config_value_for_log(key, &value);
            if save {
                st.pending.insert(key.to_owned(), value.clone());
                set_config_value(&mut st.config, key, value)?;
                self.shared.schedule_save(&mut st)?;
            } else {
                set_config_value(&mut st.config, key, value)?;
                st.pending.shift_remove(key);
            }
            if key.split('.').next().is_some_and(str::is_empty) {
                self.shared.invalidate_all_caches(&mut st);
            }
            tracing::debug!("config updated: {key} = {shown}");
        }
        self.shared.trigger_callbacks();
        Ok(())
    }

    /// Set several dotted keys at once, the ones that differ, with one write.
    pub fn update(&self, updates: &Map<String, Value>, save: bool) -> Result<(), ConfigError> {
        let mut ns_updates = Map::new();
        let mut other = Map::new();
        for (key, value) in updates {
            if key == NETWORK_SECURITY
                && let Value::Object(fields) = value
            {
                for (field, inner) in fields {
                    ns_updates.insert(field.clone(), inner.clone());
                }
            } else if let Some(field) = key.strip_prefix("network_security.") {
                if field.is_empty() || field.contains('.') {
                    return Err(ConfigError::Validation(
                        "only first-level fields can be updated: network_security.<field>"
                            .to_owned(),
                    ));
                }
                ns_updates.insert(field.to_owned(), value.clone());
            } else {
                other.insert(key.clone(), value.clone());
            }
        }
        if !ns_updates.is_empty() {
            self.update_network_security_config(&ns_updates, save, true)?;
            if other.is_empty() {
                return Ok(());
            }
        }

        {
            let mut st = self.shared.lock();
            let actual: Map<String, Value> = other
                .into_iter()
                .filter(|(key, value)| !py_equal(lookup(&st.config, key).unwrap_or(&NULL), value))
                .collect();
            if actual.is_empty() {
                tracing::debug!("no config value differs in the batch, nothing saved");
                return Ok(());
            }
            if save {
                for (key, value) in &actual {
                    st.pending.insert(key.clone(), value.clone());
                }
                for (key, value) in &actual {
                    set_config_value(&mut st.config, key, value.clone())?;
                    tracing::debug!(
                        "config updated: {key} = {}",
                        sanitize_config_value_for_log(key, value)
                    );
                }
                self.shared.schedule_save(&mut st)?;
            } else {
                for (key, value) in &actual {
                    set_config_value(&mut st.config, key, value.clone())?;
                    st.pending.shift_remove(key);
                    tracing::debug!(
                        "config updated: {key} = {}",
                        sanitize_config_value_for_log(key, value)
                    );
                }
            }
            let sections: Vec<&str> = actual
                .keys()
                .filter_map(|key| key.split('.').next())
                .filter(|section| !section.is_empty())
                .collect();
            if sections.is_empty() || sections.contains(&NETWORK_SECURITY) {
                self.shared.invalidate_all_caches(&mut st);
            }
            tracing::debug!("batch update done, {} value(s)", actual.len());
        }
        self.shared.trigger_callbacks();
        Ok(())
    }

    /// Replace some keys of a section. The section is validated first, so the whole section
    /// with its defaults goes into memory and to the file when the first key changes.
    pub fn update_section(
        &self,
        section: &str,
        updates: &Map<String, Value>,
        save: bool,
    ) -> Result<(), ConfigError> {
        if section == NETWORK_SECURITY {
            return self.update_network_security_config(updates, save, true);
        }
        {
            let mut st = self.shared.lock();
            let mut current = self.shared.section(&mut st, section);
            let mut has_changes = false;
            for (key, new_value) in updates {
                let old = current.get(key).unwrap_or(&NULL);
                if !py_equal(old, new_value) {
                    has_changes = true;
                    let full_key = format!("{section}.{key}");
                    tracing::debug!(
                        "config key {full_key} changed: {} -> {}",
                        sanitize_config_value_for_log(&full_key, old),
                        sanitize_config_value_for_log(&full_key, new_value)
                    );
                }
            }
            if !has_changes {
                tracing::debug!("config section {section} did not change, nothing saved");
                return Ok(());
            }
            for (key, value) in updates {
                current.insert(key.clone(), value.clone());
            }
            set_config_value(&mut st.config, section, Value::Object(current))?;
            if save {
                self.shared.schedule_save(&mut st)?;
            }
            tracing::debug!("config section updated: {section}");
        }
        self.shared.trigger_callbacks();
        Ok(())
    }

    /// A section as it is read: validated and complete, a copy. `network_security` comes from
    /// its own reader.
    pub fn get_section(&self, section: &str) -> Map<String, Value> {
        let mut st = self.shared.lock();
        self.shared.section(&mut st, section)
    }

    /// Every section in memory, a copy, without `network_security`.
    pub fn get_all(&self) -> Map<String, Value> {
        without_network_security(self.shared.lock().config.clone())
    }

    /// Write now what waits, without the pause.
    pub fn force_save(&self) -> Result<(), ConfigError> {
        let mut st = self.shared.lock();
        self.shared.force_save(&mut st)
    }

    /// Read the file again. Memory is replaced and the change callbacks do not run.
    pub fn reload(&self) {
        let mut st = self.shared.lock();
        self.shared.reload(&mut st);
    }

    /// Write what waits and stop the timer and the watcher. Safe to call twice.
    pub fn shutdown(&self) {
        self.shared.shutdown();
    }

    /// The file on disk cannot be read as a config now. Nothing is written over it. A caller
    /// that changes the config uses this to tell the user that the change took effect but is not
    /// in the file.
    pub fn on_disk_config_invalid(&self) -> bool {
        self.shared.lock().on_disk_invalid
    }

    /// How often the whole config was replaced. A reader that keeps data derived from the
    /// config notes it with the data and compares again later.
    pub fn cache_epoch(&self) -> u64 {
        self.shared.lock().epoch
    }

    /// Run `callback` after every change. The same callback is held once.
    pub fn register_config_change_callback(&self, callback: ConfigCallback) {
        let mut st = self.shared.lock();
        if !st
            .callbacks
            .iter()
            .any(|known| Arc::ptr_eq(known, &callback))
        {
            st.callbacks.push(callback);
            tracing::debug!("config change callback registered");
        }
    }

    pub fn unregister_config_change_callback(&self, callback: &ConfigCallback) {
        let mut st = self.shared.lock();
        if let Some(at) = st
            .callbacks
            .iter()
            .position(|known| Arc::ptr_eq(known, callback))
        {
            st.callbacks.remove(at);
            tracing::debug!("config change callback removed");
        }
    }

    /// Run the callbacks now.
    pub fn trigger_config_change_callbacks(&self) {
        self.shared.trigger_callbacks();
    }

    /// `get_int`: the value at `key` as an integer, or `default` when it cannot be read as
    /// one. A float is cut towards zero, a text such as `"12"` is read. With bounds the value
    /// is held inside them. An integer beyond 64 bits is held to the range of `i64`.
    pub fn get_int(&self, key: &str, default: i64, min: Option<i64>, max: Option<i64>) -> i64 {
        let raw = self.get(key);
        let converted = match raw.as_ref().unwrap_or(&Value::from(default)) {
            Value::Number(number) => number
                .as_i64()
                .map(i128::from)
                .or_else(|| number.as_u64().map(i128::from))
                .or_else(|| number.as_f64().map(|float| float.trunc() as i128)),
            Value::Bool(flag) => Some(i128::from(*flag)),
            Value::String(text) => super::pyint::parse_int(text),
            _ => None,
        };
        let Some(converted) = converted else {
            tracing::warn!("config '{key}' cannot be read as an integer, the default is used");
            return default;
        };
        let value =
            i64::try_from(converted).unwrap_or(if converted < 0 { i64::MIN } else { i64::MAX });
        match (min, max) {
            (Some(min), Some(max)) => clamp_value(value, min, max, key, true),
            (Some(min), None) => value.max(min),
            (None, Some(max)) => value.min(max),
            (None, None) => value,
        }
    }

    /// `get_float`: as [`get_int`](Self::get_int) for a float. A text reads as `float()` does,
    /// so `"inf"` is infinity.
    pub fn get_float(&self, key: &str, default: f64, min: Option<f64>, max: Option<f64>) -> f64 {
        let raw = self.get(key);
        let converted = match raw.as_ref().unwrap_or(&Value::from(default)) {
            Value::Number(number) => number.as_f64(),
            Value::Bool(flag) => Some(f64::from(u8::from(*flag))),
            Value::String(text) => crate::pycompat::float_from_str(text),
            _ => None,
        };
        let Some(value) = converted else {
            tracing::warn!("config '{key}' cannot be read as a float, the default is used");
            return default;
        };
        match (min, max) {
            (Some(min), Some(max)) => clamp_value(value, min, max, key, true),
            (Some(min), None) => {
                if min > value {
                    min
                } else {
                    value
                }
            }
            (None, Some(max)) => {
                if max < value {
                    max
                } else {
                    value
                }
            }
            (None, None) => value,
        }
    }

    /// `get_bool`: a bool is itself, a text is true for `true`, `1`, `yes` and `on` in any
    /// case, and any other value is true when it is not empty or zero.
    pub fn get_bool(&self, key: &str, default: bool) -> bool {
        match self.get(key) {
            None => default,
            Some(Value::Bool(flag)) => flag,
            Some(Value::String(text)) => {
                matches!(text.to_lowercase().as_str(), "true" | "1" | "yes" | "on")
            }
            Some(other) => py_truthy(&other),
        }
    }

    /// `get_str`: the value as text, as `str()` writes it, cut to `max_length` characters. An
    /// empty or blank text gives `default`.
    pub fn get_str(&self, key: &str, default: &str, max_length: Option<usize>) -> String {
        let value = self
            .get(key)
            .map_or_else(|| default.to_owned(), |value| py_str(&value));
        match max_length {
            Some(limit) => truncate_string(Some(&value), limit, key, Some(default), true),
            None => value,
        }
    }
}

//! The live configuration, as the rest of the program reads it.
//!
//! A handle holds a typed [`Config`] that readers take as a snapshot. A handle made with a
//! manager rebuilds the snapshot whenever the manager's config changes, from a request, from an
//! edit of the file or from a restore, and tells the subscribers. A handle made from a plain
//! [`Config`] has no file. It keeps the config in memory, which is what tests of other parts
//! want.

use std::path::PathBuf;
use std::sync::{Arc, Mutex, RwLock};

use serde_json::{Map, Value};
use tokio::sync::broadcast;

use super::error::ConfigError;
use super::manager::{ConfigCallback, ConfigManager};
use super::model::Config;
use super::sections::{SECTION_NAMES, typed_config, validate_section};

/// How many changes a subscriber can fall behind before it loses the oldest ones.
const CHANGE_BACKLOG: usize = 32;

/// One change of the config, as a subscriber sees it.
#[derive(Debug, Clone, PartialEq)]
pub struct ConfigChange {
    /// The config after the change.
    pub config: Arc<Config>,
    /// The keys whose value differs from the config before, as `section.key`, in the order of
    /// the sections. A key that an unknown part of a section gained or lost is named too.
    pub changed: Vec<String>,
}

/// The live configuration. Readers take a snapshot and never block a writer for long.
pub struct ConfigHandle {
    current: RwLock<Arc<Config>>,
    manager: Option<ConfigManager>,
    changes: broadcast::Sender<ConfigChange>,
    /// Callbacks of a handle that has no manager, to stand in for the manager's own list.
    local_callbacks: Mutex<Vec<ConfigCallback>>,
}

/// The sections of a config as the validators take them.
fn sections_of(config: &Config) -> Map<String, Value> {
    match serde_json::to_value(config) {
        Ok(Value::Object(map)) => map,
        _ => Map::new(),
    }
}

/// The config the manager holds now: every section validated, `network_security` from its own
/// reader.
fn config_of(manager: &ConfigManager) -> Config {
    let sections: Map<String, Value> = SECTION_NAMES
        .iter()
        .map(|name| ((*name).to_owned(), Value::Object(manager.get_section(name))))
        .collect();
    typed_config(&sections)
}

fn changed_keys(before: &Config, after: &Config) -> Vec<String> {
    let before = sections_of(before);
    let mut changed = Vec::new();
    for (section, now) in sections_of(after) {
        match (before.get(&section), &now) {
            (Some(Value::Object(then)), Value::Object(now)) => {
                for (key, value) in now {
                    if then.get(key) != Some(value) {
                        changed.push(format!("{section}.{key}"));
                    }
                }
                for key in then.keys().filter(|key| !now.contains_key(*key)) {
                    changed.push(format!("{section}.{key}"));
                }
            }
            (then, now) => {
                if then != Some(now) {
                    changed.push(section);
                }
            }
        }
    }
    changed
}

impl ConfigHandle {
    /// A handle without a file. `update` changes the config in memory only.
    pub fn new(config: Config) -> Self {
        Self {
            current: RwLock::new(Arc::new(config)),
            manager: None,
            changes: broadcast::channel(CHANGE_BACKLOG).0,
            local_callbacks: Mutex::new(Vec::new()),
        }
    }

    /// A handle on a manager. Whatever changes the manager's config changes the snapshot.
    pub fn with_manager(manager: ConfigManager) -> Arc<Self> {
        let handle = Arc::new(Self {
            current: RwLock::new(Arc::new(config_of(&manager))),
            manager: Some(manager.clone()),
            changes: broadcast::channel(CHANGE_BACKLOG).0,
            local_callbacks: Mutex::new(Vec::new()),
        });
        // The manager holds the callback, so the callback holds the handle only weakly.
        let weak = Arc::downgrade(&handle);
        let callback: ConfigCallback = Arc::new(move || {
            if let Some(handle) = weak.upgrade() {
                handle.refresh();
            }
        });
        manager.register_config_change_callback(callback);
        handle
    }

    /// Open the config file and make a handle on it. This is the program's way in. The file
    /// watcher is not started: call [`ConfigManager::start_file_watcher`] on [`manager`] from
    /// a runtime.
    ///
    /// [`manager`]: Self::manager
    pub fn open(config_file: &str) -> Arc<Self> {
        Self::with_manager(ConfigManager::open(config_file))
    }

    /// The manager behind the handle, if there is one.
    pub fn manager(&self) -> Option<&ConfigManager> {
        self.manager.as_ref()
    }

    /// The configuration now. It does not change under the caller's hands.
    pub fn snapshot(&self) -> Arc<Config> {
        Arc::clone(&self.current.read().unwrap_or_else(|e| e.into_inner()))
    }

    /// The path of the config file. `None` for a handle without a manager.
    pub fn path(&self) -> Option<PathBuf> {
        self.manager.as_ref().map(ConfigManager::config_file)
    }

    /// Changes from now on. A subscriber that falls behind by more than 32 changes gets a
    /// `Lagged` error and reads [`snapshot`](Self::snapshot) again.
    pub fn subscribe(&self) -> broadcast::Receiver<ConfigChange> {
        self.changes.subscribe()
    }

    /// Run `callback` inside every change of a handle that has no manager, after the snapshot
    /// took the new config and before the change returns, as the manager does for its own
    /// callbacks. A handle with a manager keeps its callbacks on the manager
    /// ([`ConfigManager::register_config_change_callback`]).
    pub fn register_local_change_callback(&self, callback: ConfigCallback) {
        self.local_callbacks
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .push(callback);
    }

    /// The file on disk cannot be read as a config now, so changes are held in memory only.
    pub fn on_disk_config_invalid(&self) -> bool {
        self.manager
            .as_ref()
            .is_some_and(ConfigManager::on_disk_config_invalid)
    }

    /// Publish a new configuration and tell the subscribers when it differs. On a handle with a
    /// manager the next change of the manager takes the place of it.
    pub fn replace(&self, config: Config) {
        self.publish(config);
    }

    /// Read the file again and return the config. A handle without a manager has nothing to
    /// read and returns its config as it is.
    pub fn reload(&self) -> Arc<Config> {
        if let Some(manager) = &self.manager {
            manager.reload();
            self.refresh();
        }
        self.snapshot()
    }

    /// Change some keys of one section and return the new config with the keys whose value
    /// changed. The section is validated as it is read, so a value that is out of range reads
    /// back clamped and a key of the wrong type reads back as its default. A section that is
    /// not one of the five is refused.
    ///
    /// With a manager the change is written to the file after the usual pause. Without one it
    /// stays in memory.
    pub fn update(
        &self,
        section: &str,
        changes: &Map<String, Value>,
    ) -> Result<(Arc<Config>, Vec<String>), ConfigError> {
        if !SECTION_NAMES.contains(&section) {
            return Err(ConfigError::Validation(format!(
                "unknown config section: {section}"
            )));
        }
        let before = self.snapshot();
        match &self.manager {
            Some(manager) => {
                manager.update_section(section, changes, true)?;
                self.refresh();
            }
            None => {
                let mut sections = sections_of(&before);
                let mut merged = match sections.get(section) {
                    Some(Value::Object(current)) => current.clone(),
                    _ => Map::new(),
                };
                for (key, value) in changes {
                    merged.insert(key.clone(), value.clone());
                }
                let validated = validate_section(section, &Value::Object(merged));
                sections.insert(section.to_owned(), Value::Object(validated));
                self.publish(typed_config(&sections));
            }
        }
        let after = self.snapshot();
        let changed = changed_keys(&before, &after);
        Ok((after, changed))
    }

    /// Rebuild the snapshot from the manager.
    fn refresh(&self) {
        if let Some(manager) = &self.manager {
            self.publish(config_of(manager));
        }
    }

    fn publish(&self, config: Config) {
        let (shared, changed) = {
            let mut current = self.current.write().unwrap_or_else(|e| e.into_inner());
            if **current == config {
                return;
            }
            let changed = changed_keys(&current, &config);
            let shared = Arc::new(config);
            *current = Arc::clone(&shared);
            (shared, changed)
        };
        // Nobody listening is fine.
        let _ = self.changes.send(ConfigChange {
            config: shared,
            changed,
        });
        // The write lock is gone, so a callback can read the snapshot.
        let callbacks = self
            .local_callbacks
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .clone();
        for callback in callbacks {
            callback();
        }
    }
}

impl Default for ConfigHandle {
    fn default() -> Self {
        Self::new(Config::default())
    }
}

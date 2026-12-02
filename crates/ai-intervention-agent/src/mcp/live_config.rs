//! The configuration of the MCP process while it runs.
//!
//! Python opens its configuration when the module `config_manager` is imported: the default file
//! is created when none exists, and a left-over `config.jsonc` is migrated. The first
//! `get_config()` starts the file watcher, and `atexit` calls `shutdown()`. [`LiveConfig`] does
//! the same for this process, in the same order. It holds the manager and the handle that the
//! rest of the server reads. When it is dropped it shuts the manager down, so every way out of
//! the process writes what waits and stops the watcher.

use std::sync::Arc;
use std::time::Duration;

use crate::config::watcher::{DEFAULT_INTERVAL, Pace, RuntimePace};
use crate::config::{ConfigHandle, ConfigManager};

/// The name that `ConfigManager()` takes in Python. The search for the file starts from it.
pub const CONFIG_FILE_NAME: &str = "config.toml";

pub struct LiveConfig {
    manager: ConfigManager,
    handle: Arc<ConfigHandle>,
}

impl LiveConfig {
    /// Open `config.toml` where the process finds it. A missing file is created and a legacy
    /// file is migrated now. The file watcher does not run until [`watch`](Self::watch).
    pub fn open() -> Self {
        Self::with_manager(ConfigManager::open(CONFIG_FILE_NAME))
    }

    /// Wrap a manager that the caller opened, for a test that picks the file, the clock and the
    /// timers.
    pub fn with_manager(manager: ConfigManager) -> Self {
        let handle = ConfigHandle::with_manager(manager.clone());
        Self { manager, handle }
    }

    /// Start the file watcher on the current runtime, two seconds between two looks.
    pub fn watch(&self) {
        self.watch_with(DEFAULT_INTERVAL, RuntimePace);
    }

    /// [`watch`](Self::watch) with an interval and a pace of the caller. A server without a
    /// watcher still serves the configuration that it read at the start, so a failure is a
    /// warning and not an exit.
    pub fn watch_with(&self, interval: Duration, pace: impl Pace) {
        if let Err(error) = self.manager.start_file_watcher_with(interval, pace) {
            tracing::warn!("the config file is not watched: {error}");
        }
    }

    /// What the server reads its settings from.
    pub fn handle(&self) -> &Arc<ConfigHandle> {
        &self.handle
    }

    pub fn manager(&self) -> &ConfigManager {
        &self.manager
    }
}

impl Drop for LiveConfig {
    fn drop(&mut self) {
        self.manager.shutdown();
    }
}

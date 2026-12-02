//! Typed configuration: sections, validation, the TOML file with its comments, environment
//! overrides and hot reload.
//!
//! [`model`] holds the typed sections. [`ConfigHandle`] is what the rest of the program reads:
//! a cheap snapshot of the current [`Config`]. Whoever loads or reloads the file publishes the
//! new value with [`ConfigHandle::replace`].

pub mod casefold;
pub mod coerce;
pub mod dirs;
pub mod env;
pub mod error;
pub mod ip;
pub mod isofmt;
pub mod model;
pub mod netsec;
pub mod network;
pub mod paths;
pub mod prompt_switching;
pub mod pyint;
pub mod pyrepr;
pub mod redact;
pub mod sections;
pub mod timefmt;
pub mod toml_engine;
pub mod utils;

use std::sync::{Arc, RwLock};

pub use model::{
    BoolOrText, Config, FeedbackConfig, MdnsConfig, NetworkSecurityConfig, NotificationConfig,
    WebUiConfig,
};

/// The live configuration. Readers take a snapshot and never block a writer for long.
pub struct ConfigHandle {
    current: RwLock<Arc<Config>>,
}

impl ConfigHandle {
    pub fn new(config: Config) -> Self {
        Self {
            current: RwLock::new(Arc::new(config)),
        }
    }

    /// The configuration now. It does not change under the caller's hands.
    pub fn snapshot(&self) -> Arc<Config> {
        Arc::clone(&self.current.read().unwrap_or_else(|e| e.into_inner()))
    }

    /// Publish a new configuration.
    pub fn replace(&self, config: Config) {
        *self.current.write().unwrap_or_else(|e| e.into_inner()) = Arc::new(config);
    }
}

impl Default for ConfigHandle {
    fn default() -> Self {
        Self::new(Config::default())
    }
}

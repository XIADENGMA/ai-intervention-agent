//! Typed configuration: sections, validation, the TOML file with its comments, environment
//! overrides and hot reload.
//!
//! [`ConfigManager`] owns the file: it loads it with the defaults merged in, takes changes,
//! writes them back without losing the comments, and reloads when another program edits it.
//! [`model`] holds the typed sections. [`ConfigHandle`] is what the rest of the program reads:
//! a cheap snapshot of the current [`Config`], rebuilt whenever the manager's config changes.

pub mod casefold;
pub mod coerce;
pub mod dirs;
pub mod env;
pub mod error;
pub mod files;
pub mod handle;
pub mod ip;
pub mod isofmt;
pub mod jsonc;
pub mod manager;
mod manager_io;
mod manager_netsec;
pub mod model;
pub mod netsec;
pub mod network;
pub mod paths;
mod printable_table;
pub mod prompt_switching;
pub mod pyint;
pub mod pyjson;
pub mod pyrepr;
pub mod redact;
pub mod sections;
pub mod timefmt;
pub mod timers;
pub mod toml_engine;
pub mod utils;
pub mod watcher;

pub use handle::{ConfigChange, ConfigHandle};
pub use manager::{ConfigCallback, ConfigManager};
pub use model::{
    BoolOrText, Config, FeedbackConfig, MdnsConfig, NetworkSecurityConfig, NotificationConfig,
    WebUiConfig,
};

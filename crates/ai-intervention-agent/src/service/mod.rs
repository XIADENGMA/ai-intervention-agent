//! Web UI process lifecycle: start lock, lease, replacing an older Web UI, mDNS.
//!
//! The MCP process side of it lives here too: the manager that finds, starts and replaces the Web
//! UI, and the keeper that renews the lease of this process on it.

pub mod client;
pub mod error;
pub mod keeper;
pub mod manager;
pub mod mdns;
pub mod spawn;
pub mod start_lock;
pub mod version;

/// The logger of `service_manager.py`, written as a `tracing` target. The logging layer turns
/// `::` into `.`, so a line shows the name that the Python line showed.
pub(crate) const MANAGER_LOGGER: &str = "ai_intervention_agent::service_manager";

/// The logger of `web_ui_lease_keeper.py`, written the same way.
pub(crate) const KEEPER_LOGGER: &str = "ai_intervention_agent::web_ui_lease_keeper";

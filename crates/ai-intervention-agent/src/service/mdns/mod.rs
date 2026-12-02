//! mDNS: publish the Web UI as `http://ai.local:<port>` on the local network, and publish it
//! again when the network changes.
//!
//! This is the port of `web_ui_mdns.py` and `web_ui_mdns_utils.py`. The files follow the
//! concerns of the Python code:
//!
//! - [`utils`]: the settings readers, the rules for interface names, and the choice of the
//!   address to publish.
//! - [`network`]: the cards and the default route, behind [`network::NetworkProbe`].
//! - [`watch`]: the loop that sees the network change and asks for a refresh.
//! - [`record`]: the published record, with the checks that `zeroconf` makes.
//! - [`pyrepr`]: Python's `repr` for text, which the error messages of `zeroconf` quote.
//! - [`publisher`]: the seam to the library that speaks mDNS, with the `mdns-sd` responder.
//! - [`lifecycle`]: publishing, withdrawing, refreshing, and the tasks that run them.
//! - [`fakes`]: test doubles for the seams above.
//!
//! The Web UI process calls [`lifecycle::MdnsService::start`] once the port is bound and
//! [`lifecycle::MdnsService::stop`] on the way out.

pub mod fakes;
pub mod lifecycle;
pub mod network;
pub mod publisher;
pub mod pyrepr;
pub mod record;
pub mod utils;
pub mod watch;

pub use lifecycle::{
    ConfigSource, Console, Lifecycle, MdnsService, MdnsSettings, SettingsError, SettingsSource,
    StateView, StdoutConsole,
};
pub use network::{Card, CardAddress, Family, NetworkProbe, ProbeError, SystemNetwork};
pub use publisher::{CloseError, MdnsSdPublisher, OpenError, Publisher, RegisterError, Responder};
pub use record::{RecordError, ServiceRecord};
pub use utils::{
    MDNS_DEFAULT_HOSTNAME, MDNS_FROZEN_GAP_SECONDS, MDNS_MIN_REFRESH_SPACING_SECONDS,
    MDNS_QUIET_AFTER_FAILURES, MDNS_RETRY_FIRST_SECONDS, MDNS_RETRY_MAX_SECONDS,
    MDNS_SERVICE_TYPE_HTTP, MDNS_WATCH_INTERVAL_SECONDS, MdnsOutcome, MdnsPhase, NetworkSnapshot,
    detect_best_publish_ipv4, mdns_auto_refresh, mdns_enabled, network_addresses,
    normalize_mdns_hostname,
};
pub use watch::{Backoff, Failure, Look, RefreshReason, Stop, StopSignal, watch_network};

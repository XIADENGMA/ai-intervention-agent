//! What every handler can reach.

use std::ops::Deref;
use std::sync::{Arc, OnceLock};
use std::time::Instant;

use tokio::sync::Notify;

use crate::clock::{Clock, SystemClock};
use crate::config::ConfigHandle;

use super::access::{AccessPolicy, DEFAULT_TRUSTED_PROXY_HOPS};
use super::auth::SignInFailures;
use super::cors::Cors;
use super::events::EventBus;
use super::hosts::{NetworkCards, SystemCards, TrustedHosts, build_trusted_hosts};
use super::limiter::Limiter;

/// The command-line settings that shape the request checks. They are fixed when the server
/// starts, like the constructor arguments of `WebFeedbackUI`.
#[derive(Debug, Clone)]
pub struct WebSettings {
    /// The public address of the Web UI behind a reverse proxy or under a custom domain.
    pub external_base_url: String,
    /// The mDNS host name, which is also a `Host` that the Web UI answers to.
    pub mdns_hostname: String,
    /// More `Host` values to answer to.
    pub trusted_hosts: Vec<String>,
}

impl Default for WebSettings {
    fn default() -> Self {
        Self {
            external_base_url: String::new(),
            mdns_hostname: super::hosts::MDNS_DEFAULT_HOSTNAME.to_owned(),
            trusted_hosts: Vec::new(),
        }
    }
}

/// Cheap to clone: it is one `Arc`.
#[derive(Clone)]
pub struct AppState(Arc<Shared>);

pub struct Shared {
    /// The address the server was told to listen on.
    pub host: String,
    pub port: u16,
    pub config: Arc<ConfigHandle>,
    pub settings: WebSettings,
    /// The `Host` values that the Web UI answers to (`TRUSTED_HOSTS`).
    pub trusted_hosts: TrustedHosts,
    /// The origins that Flask-CORS answers for.
    pub cors: Cors,
    /// The network cards of this computer. Read when a request needs them.
    pub cards: Arc<dyn NetworkCards>,
    pub clock: Arc<dyn Clock>,
    pub limiter: Limiter,
    /// The count of wrong tokens, per client address (`_sign_in_failures`).
    pub sign_in_failures: SignInFailures,
    pub events: EventBus,
    pub started_at: Instant,
    access: OnceLock<AccessPolicy>,
    shutdown: Notify,
}

impl AppState {
    pub fn new(host: String, port: u16, config: Arc<ConfigHandle>) -> Self {
        Self::with_parts(
            host,
            port,
            config,
            WebSettings::default(),
            Arc::new(SystemClock::new()),
            Arc::new(SystemCards),
        )
    }

    /// A state with the settings, the clock and the network cards given, which is what a test
    /// needs to move time or to pretend that the computer has other addresses.
    pub fn with_parts(
        host: String,
        port: u16,
        config: Arc<ConfigHandle>,
        settings: WebSettings,
        clock: Arc<dyn Clock>,
        cards: Arc<dyn NetworkCards>,
    ) -> Self {
        let trusted_hosts = build_trusted_hosts(
            &host,
            &settings.mdns_hostname,
            &settings.external_base_url,
            &settings.trusted_hosts,
            Arc::clone(&cards),
        );
        Self(Arc::new(Shared {
            cors: Cors::new(&host, port),
            host,
            port,
            config,
            settings,
            trusted_hosts,
            cards,
            sign_in_failures: SignInFailures::new(Arc::clone(&clock)),
            clock,
            limiter: Limiter::new(),
            events: EventBus::new(),
            started_at: Instant::now(),
            access: OnceLock::new(),
            shutdown: Notify::new(),
        }))
    }
}

impl Shared {
    /// `_ensure_network_security_config_loaded`: the access list is read once, when the first
    /// request is about to be checked. A later change of the file does not change it.
    pub fn access_policy(&self) -> &AccessPolicy {
        self.access
            .get_or_init(|| AccessPolicy::from_config(&self.config.snapshot().network_security))
    }

    /// `trusted_proxy_hops` as the code that runs before the first check sees it: the default
    /// until the access list was loaded. The rate limiter names its clients with it.
    pub fn trusted_proxy_hops_so_far(&self) -> u8 {
        self.access
            .get()
            .map_or(DEFAULT_TRUSTED_PROXY_HOPS, AccessPolicy::trusted_proxy_hops)
    }

    /// `shutdown_server`: ask the server to stop. Python sends itself SIGINT, or SIGTERM when
    /// SIGINT is ignored. Both end in the same graceful stop, and so does this call.
    pub fn shutdown_server(&self) {
        self.shutdown.notify_one();
    }

    /// Resolves once `shutdown_server` was called, even when that happened before the wait began.
    pub async fn shutdown_requested(&self) {
        self.shutdown.notified().await;
    }
}

impl Deref for AppState {
    type Target = Shared;

    fn deref(&self) -> &Shared {
        &self.0
    }
}

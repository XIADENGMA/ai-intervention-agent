//! What every handler can reach.

use std::num::NonZeroU16;
use std::ops::Deref;
use std::sync::{Arc, Mutex, OnceLock};
use std::time::Instant;

use tempfile::TempDir;
use tokio::sync::Notify;

use crate::clock::{Clock, ManualClock};
use crate::config::{Config, ConfigHandle};
use crate::notify::manager::NotificationManager;
use crate::notify::settings::SettingsHandle;
use crate::skills::SkillCache;
use crate::tasks::{DEFAULT_MAX_TASKS, TaskQueue};

use super::access::{AccessPolicy, DEFAULT_TRUSTED_PROXY_HOPS};
use super::auth::SignInFailures;
use super::config_sync::Hooks;
use super::cors::Cors;
use super::hosts::{FixedCards, NetworkCards, TrustedHosts, build_trusted_hosts};
use super::lease::LeaseBook;
use super::limiter::Limiter;
use super::single_task::{Seed, SingleTask, SingleTaskState};
use super::sse::EventBus;

/// The wall time that a state for tests starts at: 2023-11-14 22:13:20 UTC.
const TEST_START_UNIX_SECONDS: f64 = 1_700_000_000.0;

/// The address and port that a state for tests answers for.
const TEST_HOST: &str = "127.0.0.1";
const TEST_PORT: u16 = 8081;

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
    /// The build of the WebAssembly page that the server serves, or why it has none.
    pub wasm_ui: super::wasm_ui::WasmUi,
    /// `--exit-when-unused`: the server stops itself when no MCP process holds a lease. An MCP
    /// process that starts a Web UI sets it. A Web UI that a person started keeps running.
    pub exit_when_unused: bool,
    /// What `--prompt` and its companions start the single task with.
    pub seed: Seed,
}

impl Default for WebSettings {
    fn default() -> Self {
        Self {
            external_base_url: String::new(),
            mdns_hostname: super::hosts::MDNS_DEFAULT_HOSTNAME.to_owned(),
            trusted_hosts: Vec::new(),
            wasm_ui: super::wasm_ui::WasmUi::default(),
            exit_when_unused: false,
            seed: Seed::default(),
        }
    }
}

/// The access list as it was built, with the configuration it was built from.
struct AccessLoad {
    config: Arc<Config>,
    policy: Arc<AccessPolicy>,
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
    /// The one clock of the process. The queue and the notifier were built on it too. A route
    /// that asks a task for its remaining time reads the monotonic seconds from here.
    pub clock: Arc<dyn Clock>,
    /// The tasks that the AI agent asks about (`get_task_queue()` in Python).
    pub tasks: Arc<TaskQueue>,
    /// The notification channels and their queue (`notification_manager` in Python).
    pub notifier: Arc<NotificationManager>,
    pub limiter: Limiter,
    /// The count of wrong tokens, per client address (`_sign_in_failures`).
    pub sign_in_failures: SignInFailures,
    /// The bus of server-sent events (`_sse_bus` in Python).
    pub events: EventBus,
    /// The MCP processes that still use this Web UI (`_lease_book`).
    pub leases: LeaseBook,
    /// The question that the process was started for and the answer that came back
    /// (`current_prompt` and its neighbours in `WebFeedbackUI`).
    pub single_task: Arc<SingleTask>,
    /// Which callbacks of the hot reload were registered.
    pub hooks: Hooks,
    /// The catalog of `/api/skills`, which stays for thirty seconds.
    pub skills: SkillCache,
    pub started_at: Instant,
    access: Mutex<Option<AccessLoad>>,
    shutdown: Notify,
    /// The data directory of a state made by `for_tests`. It goes away with the state.
    _temp_dir: OnceLock<TempDir>,
}

impl AppState {
    /// A state with every part given, which is what `run::run` and a test need: the settings of
    /// the command line, a clock that a test moves, network cards that are not those of this
    /// computer, a queue and a notifier of their own. Build `tasks` and `notifier` on the same
    /// `clock`.
    // Each argument is a part that some caller replaces. A struct of eight fields would only
    // move the same names to another place.
    #[allow(clippy::too_many_arguments)]
    pub fn with_parts(
        host: String,
        port: u16,
        config: Arc<ConfigHandle>,
        settings: WebSettings,
        clock: Arc<dyn Clock>,
        cards: Arc<dyn NetworkCards>,
        tasks: Arc<TaskQueue>,
        notifier: Arc<NotificationManager>,
    ) -> Self {
        let trusted_hosts = build_trusted_hosts(
            &host,
            &settings.mdns_hostname,
            &settings.external_base_url,
            &settings.trusted_hosts,
            Arc::clone(&cards),
        );
        let events = EventBus::new(Arc::clone(&clock));
        let single_task = Arc::new(SingleTask::new(SingleTaskState::from(&settings.seed)));
        Self(Arc::new(Shared {
            cors: Cors::new(&host, port),
            host,
            port,
            config,
            settings,
            trusted_hosts,
            cards,
            sign_in_failures: SignInFailures::new(Arc::clone(&clock)),
            leases: LeaseBook::new(Arc::clone(&clock)),
            single_task,
            hooks: Hooks::default(),
            clock,
            tasks,
            notifier,
            limiter: Limiter::new(),
            events,
            skills: SkillCache::new(),
            started_at: Instant::now(),
            access: Mutex::new(None),
            shutdown: Notify::new(),
            _temp_dir: OnceLock::new(),
        }))
    }

    /// A state for tests, on `127.0.0.1:8081` with the default settings.
    ///
    /// The clock is a [`ManualClock`] that stands still. The network cards list no address, so the
    /// trusted hosts do not depend on the machine. The task queue keeps its snapshot in a
    /// temporary directory, and the notifier has no channel until a test registers one. The
    /// directory is deleted when the last clone of the state is dropped.
    pub fn for_tests() -> Self {
        Self::for_tests_with_clock(Arc::new(ManualClock::new(TEST_START_UNIX_SECONDS)))
    }

    /// [`for_tests`](Self::for_tests) on a clock that the test keeps, to move time.
    pub fn for_tests_with_clock(clock: Arc<ManualClock>) -> Self {
        Self::build_for_tests(
            TEST_HOST,
            TEST_PORT,
            Config::default(),
            WebSettings::default(),
            clock,
        )
    }

    /// [`for_tests`](Self::for_tests) on the address and with the settings that a recorded
    /// scenario names.
    pub fn for_tests_on(host: &str, port: u16, config: Config) -> Self {
        Self::for_tests_with_settings(host, port, config, WebSettings::default())
    }

    /// [`for_tests_on`](Self::for_tests_on) with the settings of the command line that a test
    /// names. A test that reads the main page needs this to give the server a build of the page.
    pub fn for_tests_with_settings(
        host: &str,
        port: u16,
        config: Config,
        settings: WebSettings,
    ) -> Self {
        Self::build_for_tests(
            host,
            port,
            config,
            settings,
            Arc::new(ManualClock::new(TEST_START_UNIX_SECONDS)),
        )
    }

    fn build_for_tests(
        host: &str,
        port: u16,
        config: Config,
        settings: WebSettings,
        clock: Arc<ManualClock>,
    ) -> Self {
        let dir = tempfile::tempdir().expect("the operating system gives a temporary directory");
        let clock: Arc<dyn Clock> = clock;
        let tasks = Arc::new(TaskQueue::in_data_dir(
            DEFAULT_MAX_TASKS,
            dir.path(),
            NonZeroU16::new(port),
            Arc::clone(&clock),
        ));
        let notifier = Arc::new(NotificationManager::new(
            SettingsHandle::default(),
            Arc::clone(&clock),
            Some(dir.path()),
        ));
        let state = Self::with_parts(
            host.to_owned(),
            port,
            Arc::new(ConfigHandle::new(config)),
            settings,
            clock,
            Arc::new(FixedCards::default()),
            tasks,
            notifier,
        );
        // The cell is new, so it is empty and `set` cannot fail.
        let _ = state._temp_dir.set(dir);
        state
    }
}

impl Shared {
    /// The access list. `_ensure_network_security_config_loaded` reads it when the first request
    /// is about to be checked, and `_sync_network_security_from_config` reads it again after each
    /// change of the configuration. Here the list is built when it is first asked for and again
    /// when the configuration that it came from is not the current one.
    pub fn access_policy(&self) -> Arc<AccessPolicy> {
        let mut slot = self.access.lock().unwrap_or_else(|e| e.into_inner());
        self.policy_for_current_config(&mut slot)
    }

    /// `trusted_proxy_hops` as the code that runs before the first check sees it: the default
    /// until the access list was loaded. The rate limiter names its clients with it. After the
    /// first load it follows the configuration, as the callback of Python does.
    pub fn trusted_proxy_hops_so_far(&self) -> u8 {
        let mut slot = self.access.lock().unwrap_or_else(|e| e.into_inner());
        if slot.is_none() {
            return DEFAULT_TRUSTED_PROXY_HOPS;
        }
        self.policy_for_current_config(&mut slot)
            .trusted_proxy_hops()
    }

    fn policy_for_current_config(&self, slot: &mut Option<AccessLoad>) -> Arc<AccessPolicy> {
        let config = self.config.snapshot();
        if let Some(loaded) = slot.as_ref()
            && Arc::ptr_eq(&loaded.config, &config)
        {
            return Arc::clone(&loaded.policy);
        }
        let policy = Arc::new(AccessPolicy::from_config(&config.network_security));
        *slot = Some(AccessLoad {
            config,
            policy: Arc::clone(&policy),
        });
        policy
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

#[cfg(test)]
mod tests {
    use serde_json::json;

    use crate::tasks::NewTask;

    use super::*;

    #[test]
    fn a_state_for_tests_is_on_loopback_and_has_registered_nothing() {
        let state = AppState::for_tests();
        assert_eq!(state.host, "127.0.0.1");
        assert_eq!(state.port, 8081);
        assert!(state.cards.addresses().is_empty());
        assert!(state.tasks.get_all_tasks().is_empty());
        assert_eq!(state.notifier.get_status()["providers"], json!([]));
    }

    #[test]
    fn the_snapshot_of_a_state_for_tests_goes_away_with_it() {
        let state = AppState::for_tests();
        state
            .tasks
            .add_task(NewTask::new("t1", "a question"))
            .expect("the first task fits");
        let file = state
            .tasks
            .persist_path()
            .expect("the queue persists")
            .to_path_buf();
        assert!(file.exists(), "{} was not written", file.display());
        let dir = file.parent().expect("a directory").to_path_buf();
        drop(state);
        assert!(!dir.exists(), "{} is still there", dir.display());
    }

    #[test]
    fn two_states_for_tests_share_nothing() {
        let first = AppState::for_tests();
        let second = AppState::for_tests();
        assert_ne!(first.tasks.persist_path(), second.tasks.persist_path());
        first
            .tasks
            .add_task(NewTask::new("t1", "a question"))
            .expect("the first task fits");
        assert!(second.tasks.get_all_tasks().is_empty());
    }

    fn config_with(edit: impl FnOnce(&mut Config)) -> Config {
        let mut config = Config::default();
        edit(&mut config);
        config
    }

    #[test]
    fn the_access_list_follows_the_configuration_after_it_was_loaded() {
        let state = AppState::for_tests();
        assert!(state.access_policy().is_ip_allowed("127.0.0.1"));
        assert!(state.access_policy().is_ip_allowed("192.168.1.9"));

        state.config.replace(config_with(|config| {
            config.network_security.blocked_ips = vec!["192.168.1.9".to_owned()];
        }));
        assert!(!state.access_policy().is_ip_allowed("192.168.1.9"));
        assert!(state.access_policy().is_ip_allowed("127.0.0.1"));

        state.config.replace(config_with(|config| {
            config.network_security.access_control_enabled = false;
            config.network_security.blocked_ips = vec!["192.168.1.9".to_owned()];
        }));
        assert!(state.access_policy().is_ip_allowed("192.168.1.9"));
    }

    #[test]
    fn the_hops_stay_at_the_default_until_the_access_list_was_loaded() {
        let state = AppState::for_tests();
        state.config.replace(config_with(|config| {
            config.network_security.trusted_proxy_hops = 3;
        }));
        assert_eq!(
            state.trusted_proxy_hops_so_far(),
            DEFAULT_TRUSTED_PROXY_HOPS
        );
        assert_eq!(state.access_policy().trusted_proxy_hops(), 3);
        assert_eq!(state.trusted_proxy_hops_so_far(), 3);

        state.config.replace(config_with(|config| {
            config.network_security.trusted_proxy_hops = 2;
        }));
        assert_eq!(state.trusted_proxy_hops_so_far(), 2);
    }

    #[test]
    fn a_configuration_that_did_not_change_keeps_the_access_list_that_was_built() {
        let state = AppState::for_tests();
        let first = state.access_policy();
        let second = state.access_policy();
        assert!(Arc::ptr_eq(&first, &second));
    }

    #[test]
    fn a_test_moves_the_clock_of_the_state_it_gave_away() {
        let clock = Arc::new(ManualClock::new(100.0));
        let state = AppState::for_tests_with_clock(Arc::clone(&clock));
        assert_eq!(state.clock.unix_seconds(), 100.0);
        clock.advance(7.5);
        assert_eq!(state.clock.unix_seconds(), 107.5);
        assert_eq!(state.clock.monotonic_seconds(), 7.5);
    }
}

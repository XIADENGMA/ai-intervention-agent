//! Publishing the service, withdrawing it, and publishing again after the network changes,
//! ported from `MdnsMixin` of `web_ui_mdns.py`.
//!
//! [`Lifecycle`] is the part that does the work, without threads or tasks: one call publishes,
//! one withdraws, one refreshes. [`MdnsService`] runs it the way `WebFeedbackUI.run()` does: the
//! first publish in the background, and a watcher task that follows the network.
//!
//! A publication is rebuilt, never mended. The library binds the network cards when the
//! responder starts and does not follow a Wi-Fi switch, so a refresh closes the responder and
//! opens a new one.

use std::io::Write;
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};
use std::time::Duration;

use serde_json::{Map, Value};
use thiserror::Error;
use tokio::task::JoinError;
use tracing::{debug, error, info, warn};

use super::network::{NetworkProbe, SystemNetwork};
use super::publisher::{MdnsSdPublisher, Publisher, RegisterError, Responder};
use super::pyrepr::py_repr;
use super::record::ServiceRecord;
use super::utils::{
    MDNS_QUIET_AFTER_FAILURES, MDNS_WATCH_INTERVAL_SECONDS, MdnsOutcome, MdnsPhase,
    NetworkSnapshot, mdns_auto_refresh, mdns_enabled, normalize_mdns_hostname,
};
use super::watch::{Failure, Look, RefreshReason, StopSignal, watch_network};
use crate::clock::{Clock, SystemClock};
use crate::config::{BoolOrText, ConfigHandle};
use crate::pycompat;

/// The instance name when `mdns.service_name` is missing, empty, or not text.
const DEFAULT_SERVICE_NAME: &str = "AI Intervention Agent";

/// Listen addresses that no other device can reach. Python compares the text as it is.
const LOOPBACK_HOSTS: [&str; 3] = ["127.0.0.1", "localhost", "::1"];

/// How long `stop` waits for the first publish to end, and then for the watcher.
const FIRST_PUBLISH_JOIN: Duration = Duration::from_secs(2);
const WATCHER_JOIN: Duration = Duration::from_secs(4);

/// Where the lines for the person at the terminal go. Python prints them.
pub trait Console: Send + Sync {
    fn print_line(&self, line: &str);
}

/// The standard output. A closed pipe is ignored: a missing terminal must not stop the service.
#[derive(Debug, Default, Clone, Copy)]
pub struct StdoutConsole;

impl Console for StdoutConsole {
    fn print_line(&self, line: &str) {
        let _ = writeln!(std::io::stdout().lock(), "{line}");
    }
}

/// The four settings of `[mdns]` that the lifecycle reads.
///
/// They are loose values on purpose. Python reads them from a dict and pushes them through
/// `str()` and `bool()`, and the answer for a number or a list in the file is part of the
/// behavior. A key that is missing is null, which reads the same as a missing key in Python.
#[derive(Debug, Clone, PartialEq, Default)]
pub struct MdnsSettings {
    pub enabled: Value,
    pub hostname: Value,
    pub service_name: Value,
    pub auto_refresh: Value,
}

impl MdnsSettings {
    pub fn from_object(object: &Map<String, Value>) -> Self {
        let get = |key: &str| object.get(key).cloned().unwrap_or(Value::Null);
        Self {
            enabled: get("enabled"),
            hostname: get("hostname"),
            service_name: get("service_name"),
            auto_refresh: get("auto_refresh"),
        }
    }
}

/// The settings could not be read.
#[derive(Debug, Clone, PartialEq, Eq, Error)]
#[error("{0}")]
pub struct SettingsError(pub String);

/// Where the lifecycle gets its settings. It asks each time it needs them.
pub trait SettingsSource: Send + Sync {
    /// The `mdns` section. On an error the lifecycle logs a warning and goes on with empty
    /// settings, like Python.
    fn mdns_settings(&self) -> Result<MdnsSettings, SettingsError>;

    /// The path of the config file, which the hostname conflict message names so that people
    /// know what to edit. `None` leaves the line out.
    fn config_file(&self) -> Option<String>;
}

/// The settings from the live configuration.
pub struct ConfigSource {
    handle: Arc<ConfigHandle>,
    file: Option<String>,
}

impl ConfigSource {
    pub fn new(handle: Arc<ConfigHandle>) -> Self {
        Self { handle, file: None }
    }

    /// Name the config file in the hostname conflict message.
    pub fn with_file(mut self, path: impl Into<String>) -> Self {
        self.file = Some(path.into());
        self
    }
}

impl SettingsSource for ConfigSource {
    fn mdns_settings(&self) -> Result<MdnsSettings, SettingsError> {
        let config = self.handle.snapshot();
        let mdns = &config.mdns;
        Ok(MdnsSettings {
            enabled: match &mdns.enabled {
                BoolOrText::Bool(flag) => Value::Bool(*flag),
                BoolOrText::Text(text) => Value::String(text.clone()),
            },
            hostname: Value::String(mdns.hostname.clone()),
            service_name: Value::String(mdns.service_name.clone()),
            auto_refresh: Value::Bool(mdns.auto_refresh),
        })
    }

    fn config_file(&self) -> Option<String> {
        self.file.clone()
    }
}

/// What the lifecycle holds while a service is published.
struct Publication {
    responder: Box<dyn Responder>,
    record: ServiceRecord,
    hostname: String,
    publish_ip: String,
    /// The network when the service was published. The watcher compares it with the network now.
    from: NetworkSnapshot,
}

#[derive(Default)]
struct State {
    publication: Option<Publication>,
    /// The network of the last failure that is worth a retry. A bad setting is not recorded.
    failed_on: Option<NetworkSnapshot>,
    /// Failures in a row. At `MDNS_QUIET_AFTER_FAILURES` the reasons go to the debug log only.
    failures: u32,
    /// The settings of the first publish. A refresh uses them again, so that `mdns.*` only
    /// changes with a restart.
    config_used: Option<MdnsSettings>,
}

/// A read-only look at the state, for diagnostics and tests.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct StateView {
    /// A responder is running.
    pub active: bool,
    pub hostname: Option<String>,
    pub publish_ip: Option<String>,
    pub published_from: Option<NetworkSnapshot>,
    pub failed_on: Option<NetworkSnapshot>,
    pub failures: u32,
}

enum Say {
    Info,
    Warn,
    Error,
}

/// The publishing logic, one step per call. Every step blocks. Call them from a thread that may
/// block, or use [`MdnsService`].
///
/// A step holds the state lock from start to end, so a withdraw that arrives during a publish
/// waits for it. That is how a service that stops during a slow publish does not leave a record
/// behind.
pub struct Lifecycle {
    host: String,
    port: u16,
    settings: Arc<dyn SettingsSource>,
    publisher: Arc<dyn Publisher>,
    network: Arc<dyn NetworkProbe>,
    console: Arc<dyn Console>,
    state: Mutex<State>,
    /// Set while the service stops. A publish that ends after that withdraws itself.
    stop: Mutex<Option<StopSignal>>,
}

impl Lifecycle {
    /// A lifecycle for a Web UI that listens on `host:port`, with the real network, the
    /// `mdns-sd` responder and the standard output.
    pub fn new(host: impl Into<String>, port: u16, settings: Arc<dyn SettingsSource>) -> Self {
        Self {
            host: host.into(),
            port,
            settings,
            publisher: Arc::new(MdnsSdPublisher::new()),
            network: Arc::new(SystemNetwork),
            console: Arc::new(StdoutConsole),
            state: Mutex::new(State::default()),
            stop: Mutex::new(None),
        }
    }

    pub fn with_publisher(mut self, publisher: Arc<dyn Publisher>) -> Self {
        self.publisher = publisher;
        self
    }

    pub fn with_network(mut self, network: Arc<dyn NetworkProbe>) -> Self {
        self.network = network;
        self
    }

    pub fn with_console(mut self, console: Arc<dyn Console>) -> Self {
        self.console = console;
        self
    }

    pub fn host(&self) -> &str {
        &self.host
    }

    pub fn port(&self) -> u16 {
        self.port
    }

    fn state(&self) -> MutexGuard<'_, State> {
        // The state is plain data and stays consistent after a panic elsewhere.
        self.state.lock().unwrap_or_else(PoisonError::into_inner)
    }

    /// Set or clear the signal that tells a publish that the service is stopping.
    pub fn set_stop_signal(&self, signal: Option<StopSignal>) {
        *self.stop.lock().unwrap_or_else(PoisonError::into_inner) = signal;
    }

    fn stop_requested(&self) -> bool {
        self.stop
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .as_ref()
            .is_some_and(StopSignal::is_set)
    }

    /// The `mdns` settings now. A source that fails gives empty settings and a warning.
    pub fn settings(&self) -> MdnsSettings {
        match self.settings.mdns_settings() {
            Ok(settings) => settings,
            Err(error) => {
                warn!("无法加载 mdns 配置，已降级为不发布 mDNS: {error}");
                MdnsSettings::default()
            }
        }
    }

    /// Whether `settings` ask for mDNS on this listen address.
    pub fn should_enable(&self, settings: &MdnsSettings) -> bool {
        mdns_enabled(&settings.enabled, &self.host)
    }

    /// The network now: the address that would be published, and every address of a real card.
    pub fn network_now(&self) -> NetworkSnapshot {
        NetworkSnapshot::take(&self.host, self.network.as_ref())
    }

    /// What the publisher is doing, and the picture of the network that it relies on.
    pub fn phase(&self) -> (MdnsPhase, Option<NetworkSnapshot>) {
        let state = self.state();
        if let Some(publication) = &state.publication {
            return (MdnsPhase::Published, Some(publication.from.clone()));
        }
        if let Some(failed_on) = &state.failed_on {
            return (MdnsPhase::Failed, Some(failed_on.clone()));
        }
        (MdnsPhase::Idle, None)
    }

    pub fn view(&self) -> StateView {
        let state = self.state();
        StateView {
            active: state.publication.is_some(),
            hostname: state.publication.as_ref().map(|p| p.hostname.clone()),
            publish_ip: state.publication.as_ref().map(|p| p.publish_ip.clone()),
            published_from: state.publication.as_ref().map(|p| p.from.clone()),
            failed_on: state.failed_on.clone(),
            failures: state.failures,
        }
    }

    /// Publish once. With `settings` of `None` the current settings are read, and kept for
    /// the refreshes that follow.
    pub fn publish(&self, settings: Option<&MdnsSettings>) -> MdnsOutcome {
        let mut state = self.state();
        self.publish_locked(&mut state, settings)
    }

    /// Withdraw the record, close the responder and forget the publication. Does nothing when
    /// nothing is published. Failures are logged at debug level and ignored.
    pub fn teardown(&self) {
        let mut state = self.state();
        self.teardown_locked(&mut state);
    }

    /// Publish again: withdraw the old record, then publish for the network found now.
    pub fn refresh(&self, reason: RefreshReason) -> MdnsOutcome {
        let mut state = self.state();
        info!("mDNS 重新发布（{}）", reason.describe());
        if reason == RefreshReason::Wake {
            state.failures = 0;
        }
        self.teardown_locked(&mut state);
        let used = state.config_used.clone();
        self.publish_locked(&mut state, used.as_ref())
    }

    /// What `_stop_mdns` does once the tasks are gone: forget the stop signal, count failures
    /// from zero for the next run, and withdraw the record.
    pub fn shut_down(&self) {
        self.set_stop_signal(None);
        let mut state = self.state();
        state.failures = 0;
        self.teardown_locked(&mut state);
    }

    fn say(&self, state: &State, level: Say, text: &str, lines: &[String]) {
        if state.failures >= MDNS_QUIET_AFTER_FAILURES {
            debug!("{text}");
            return;
        }
        match level {
            Say::Info => info!("{text}"),
            Say::Warn => warn!("{text}"),
            Say::Error => error!("{text}"),
        }
        for line in lines {
            self.console.print_line(line);
        }
    }

    fn retry_later(state: &mut State, network: NetworkSnapshot) -> MdnsOutcome {
        state.failed_on = Some(network);
        state.failures = state.failures.saturating_add(1);
        MdnsOutcome::Retry
    }

    fn publish_locked(&self, state: &mut State, settings: Option<&MdnsSettings>) -> MdnsOutcome {
        if state.publication.is_some() {
            return MdnsOutcome::Published;
        }

        let failed_before = state.failed_on.take();
        let read;
        let settings = match settings {
            Some(settings) => settings,
            None => {
                read = self.settings();
                state.config_used = Some(read.clone());
                &read
            }
        };
        if !self.should_enable(settings) {
            return MdnsOutcome::Off;
        }

        if LOOPBACK_HOSTS.contains(&self.host.as_str()) {
            warn!(
                "mDNS 已配置启用，但 bind_interface 为本地回环地址，外部设备无法访问，已跳过发布"
            );
            return MdnsOutcome::Off;
        }

        let hostname = normalize_mdns_hostname(&settings.hostname);
        let service_name = match &settings.service_name {
            Value::String(text) if !pycompat::strip(text).is_empty() => {
                pycompat::strip(text).to_owned()
            }
            _ => DEFAULT_SERVICE_NAME.to_owned(),
        };

        let network = self.network_now();
        if failed_before
            .as_ref()
            .is_some_and(|before| *before != network)
        {
            state.failures = 0;
        }
        let Some(publish_ip) = network.publish_ip.clone().filter(|ip| !ip.is_empty()) else {
            // Between two networks, with Wi-Fi off, or with only a VPN and virtual machines:
            // there is no address that other devices can reach. That is not a fault, so it is
            // not an error. Nothing is published, because keeping the old address would be
            // the fault. The watcher publishes as soon as an address appears.
            self.say(
                state,
                Say::Info,
                "mDNS 暂不发布：这台电脑现在没有局域网里其他设备能连上的 IPv4 地址（没连上网络，或者只有 VPN、虚拟机的网卡）；有了之后会自动发布",
                &["mDNS 暂不发布：现在没有可用的局域网 IPv4 地址，有网之后会自动发布（暂时只能通过 IP/localhost 访问）。".to_owned()],
            );
            return Self::retry_later(state, network);
        };

        let record = match ServiceRecord::new(&service_name, &hostname, &publish_ip, self.port) {
            Ok(record) => record,
            Err(error) => {
                // A bad name is a setting that a retry cannot mend, so this is `Off` and it is
                // always said, whatever the failure count.
                warn!(
                    "mDNS ServiceInfo 构造失败（service_name={}，publish_ip={}），已降级，不影响 Web UI 启动: {error}（mdns.service_name 按 UTF-8 计不能超过 63 字节，也不能含控制字符）",
                    py_repr(&service_name),
                    py_repr(&publish_ip)
                );
                self.console.print_line(&format!(
                    "mDNS 发布失败：{error}（已降级为仅通过 IP/localhost 访问）。"
                ));
                return MdnsOutcome::Off;
            }
        };

        let mut responder = match self.publisher.open() {
            Ok(responder) => responder,
            Err(error) => {
                self.say(
                    state,
                    Say::Warn,
                    &format!(
                        "Zeroconf 构造失败（端口冲突、接口不可用、IPv6 回环接口不支持 多播等），已降级为仅 IP/localhost 访问: {error}"
                    ),
                    &[format!(
                        "mDNS 不可用：Zeroconf 端点初始化失败（{error}）。已降级为仅通过 IP/localhost 访问。"
                    )],
                );
                return Self::retry_later(state, network);
            }
        };

        match responder.register(&record) {
            Ok(()) => {}
            Err(RegisterError::NameTaken) => {
                let mut lines = vec![
                    format!("mDNS 发布失败：主机名 {hostname} 可能已被局域网中其他设备占用。"),
                    "请修改配置中的 mdns.hostname（例如 ai-mymac.local），然后重启服务。"
                        .to_owned(),
                ];
                if let Some(path) = self.settings.config_file().filter(|path| !path.is_empty()) {
                    lines.push(format!("   配置文件: {path}"));
                }
                self.say(
                    state,
                    Say::Error,
                    &format!("mDNS 发布失败：主机名冲突（{hostname}）。请修改配置中的 mdns.hostname 后重试"),
                    &lines,
                );
                if let Err(error) = responder.close() {
                    debug!(
                        "hostname 冲突路径下 zc.close() 失败 (zeroconf UDP socket 可能泄漏): {}",
                        error.describe()
                    );
                }
                // On another network the device that holds the name may be gone.
                return Self::retry_later(state, network);
            }
            Err(RegisterError::Failed(message)) => {
                self.say(
                    state,
                    Say::Warn,
                    &format!("mDNS 发布失败（已降级，不影响 Web UI）：{message}"),
                    &[format!(
                        "mDNS 发布失败：{message}（已降级为仅通过 IP/localhost 访问）。"
                    )],
                );
                if let Err(error) = responder.close() {
                    debug!(
                        "mDNS 发布失败路径下 zc.close() 失败 (zeroconf UDP socket 可能泄漏): {}",
                        error.describe()
                    );
                }
                return Self::retry_later(state, network);
            }
        }

        state.publication = Some(Publication {
            responder,
            record,
            hostname: hostname.clone(),
            publish_ip: publish_ip.clone(),
            from: network,
        });
        state.failures = 0;

        let said = format!(
            "mDNS 已发布: http://{hostname}:{} (IP: {publish_ip})",
            self.port
        );
        info!("{said}");
        self.console.print_line(&said);

        if self.stop_requested() {
            // The service is leaving. Nobody would withdraw what was just published.
            self.teardown_locked(state);
            return MdnsOutcome::Off;
        }
        MdnsOutcome::Published
    }

    fn teardown_locked(&self, state: &mut State) {
        let Some(mut publication) = state.publication.take() else {
            return;
        };
        if let Err(error) = publication.responder.unregister(&publication.record) {
            debug!("注销 mDNS 服务失败（忽略）：{error}");
        }
        if let Err(error) = publication.responder.close() {
            debug!("关闭 mDNS Zeroconf 失败（忽略）：{error}");
        }
    }
}

/// Sets a flag when it goes out of scope, so a task that panics still releases its waiters.
struct SetOnDrop(StopSignal);

impl Drop for SetOnDrop {
    fn drop(&mut self) {
        self.0.set();
    }
}

#[derive(Default)]
struct Run {
    /// Set when the first publish has ended.
    first_done: Option<StopSignal>,
    /// Set when the watcher task has ended.
    watcher_done: Option<StopSignal>,
    /// Set by `stop`. The watcher and a publish in flight look at it.
    stop: Option<StopSignal>,
}

/// A [`Lifecycle`] with its tasks: the first publish and the watcher. Use inside a Tokio
/// runtime.
pub struct MdnsService {
    lifecycle: Arc<Lifecycle>,
    clock: Arc<dyn Clock>,
    interval: f64,
    run: Mutex<Run>,
}

impl MdnsService {
    pub fn new(lifecycle: Lifecycle) -> Self {
        Self {
            lifecycle: Arc::new(lifecycle),
            clock: Arc::new(SystemClock::new()),
            interval: MDNS_WATCH_INTERVAL_SECONDS,
            run: Mutex::new(Run::default()),
        }
    }

    pub fn with_clock(mut self, clock: Arc<dyn Clock>) -> Self {
        self.clock = clock;
        self
    }

    /// The time between two looks of the watcher. Tests make it short. Everything else in the
    /// watcher is measured on the clock, and stays as in Python.
    pub fn with_interval(mut self, seconds: f64) -> Self {
        self.interval = seconds;
        self
    }

    pub fn lifecycle(&self) -> &Arc<Lifecycle> {
        &self.lifecycle
    }

    fn run(&self) -> MutexGuard<'_, Run> {
        self.run.lock().unwrap_or_else(PoisonError::into_inner)
    }

    /// What `WebFeedbackUI.run()` does for mDNS: publish in the background and start the
    /// watcher.
    pub fn start(&self) {
        let first_done = StopSignal::new();
        self.run().first_done = Some(first_done.clone());
        let lifecycle = Arc::clone(&self.lifecycle);
        tokio::task::spawn_blocking(move || {
            let _done = SetOnDrop(first_done);
            lifecycle.publish(None);
        });
        self.start_auto_refresh();
    }

    /// Start the watcher. It does nothing when `mdns.auto_refresh` is false, when mDNS is off,
    /// when the Web UI listens on a loopback address, or when a watcher runs already.
    pub fn start_auto_refresh(&self) {
        if self
            .run()
            .watcher_done
            .as_ref()
            .is_some_and(|done| !done.is_set())
        {
            return;
        }
        let settings = self.lifecycle.settings();
        if !mdns_auto_refresh(&settings.auto_refresh) || !self.lifecycle.should_enable(&settings) {
            return;
        }
        if LOOPBACK_HOSTS.contains(&self.lifecycle.host()) {
            return;
        }

        let stop = StopSignal::new();
        let watcher_done = StopSignal::new();
        let first_done = {
            let mut run = self.run();
            run.stop = Some(stop.clone());
            run.watcher_done = Some(watcher_done.clone());
            run.first_done.clone()
        };
        self.lifecycle.set_stop_signal(Some(stop.clone()));

        let lifecycle = Arc::clone(&self.lifecycle);
        let clock = Arc::clone(&self.clock);
        let interval = self.interval;
        tokio::spawn(async move {
            let _done = SetOnDrop(watcher_done);
            run_watcher(lifecycle, clock, stop, first_done, interval).await;
        });
    }

    /// Stop everything and withdraw the record. The stop signal goes first, so that a publish
    /// in flight withdraws itself. Then the first publish gets two seconds and the watcher four
    /// to end, and the withdraw waits for a publish that is still running.
    pub async fn stop(&self) {
        let (stop, first_done, watcher_done) = {
            let run = self.run();
            (
                run.stop.clone(),
                run.first_done.clone(),
                run.watcher_done.clone(),
            )
        };
        if let Some(stop) = &stop {
            stop.set();
        }
        if let Some(first_done) = &first_done {
            first_done
                .wait_timeout(FIRST_PUBLISH_JOIN.as_secs_f64())
                .await;
        }
        self.run().first_done = None;
        if let Some(watcher_done) = &watcher_done {
            watcher_done.wait_timeout(WATCHER_JOIN.as_secs_f64()).await;
        }
        {
            let mut run = self.run();
            run.watcher_done = None;
            run.stop = None;
        }
        let lifecycle = Arc::clone(&self.lifecycle);
        if let Err(error) = tokio::task::spawn_blocking(move || lifecycle.shut_down()).await {
            debug!("mDNS 撤销没有做完（忽略）：{error}");
        }
    }
}

/// The body of the watcher task: wait for the first publish, then follow the network if there
/// is anything to follow.
async fn run_watcher(
    lifecycle: Arc<Lifecycle>,
    clock: Arc<dyn Clock>,
    mut stop: StopSignal,
    first_done: Option<StopSignal>,
    interval: f64,
) {
    if let Some(first_done) = &first_done {
        tokio::select! {
            () = first_done.wait_set() => {}
            () = stop.wait_set() => {}
        }
    }
    if stop.is_set() {
        return;
    }
    let look = ServiceLook { lifecycle };
    if look.phase().await.0 == MdnsPhase::Idle {
        return;
    }
    watch_network(&look, &mut stop, clock.as_ref(), interval).await;
}

/// The loop's view of a [`Lifecycle`]. Each look runs on a thread that may block.
struct ServiceLook {
    lifecycle: Arc<Lifecycle>,
}

fn join_failure(error: &JoinError) -> Failure {
    Failure(format!("JoinError: {error}"))
}

impl Look for ServiceLook {
    async fn snapshot(&self) -> Result<NetworkSnapshot, Failure> {
        let lifecycle = Arc::clone(&self.lifecycle);
        tokio::task::spawn_blocking(move || lifecycle.network_now())
            .await
            .map_err(|error| join_failure(&error))
    }

    async fn phase(&self) -> (MdnsPhase, Option<NetworkSnapshot>) {
        let lifecycle = Arc::clone(&self.lifecycle);
        match tokio::task::spawn_blocking(move || lifecycle.phase()).await {
            Ok(phase) => phase,
            Err(error) => {
                error!("读取 mDNS 状态失败：{error}");
                (MdnsPhase::Idle, None)
            }
        }
    }

    async fn refresh(&self, reason: RefreshReason) -> Result<MdnsOutcome, Failure> {
        let lifecycle = Arc::clone(&self.lifecycle);
        tokio::task::spawn_blocking(move || lifecycle.refresh(reason))
            .await
            .map_err(|error| join_failure(&error))
    }
}

#[cfg(test)]
mod tests {
    use serde_json::json;

    use super::*;
    use crate::config::Config;

    #[test]
    fn the_config_source_reads_the_defaults_of_the_mdns_section() {
        let source = ConfigSource::new(Arc::new(ConfigHandle::new(Config::default())));
        let settings = source.mdns_settings().expect("the defaults read");
        assert_eq!(settings.enabled, json!("auto"));
        assert_eq!(settings.hostname, json!("ai.local"));
        assert_eq!(settings.service_name, json!("AI Intervention Agent"));
        assert_eq!(settings.auto_refresh, json!(true));
        assert_eq!(source.config_file(), None);
    }

    #[test]
    fn the_config_source_follows_a_replaced_config_and_names_its_file() {
        let handle = Arc::new(ConfigHandle::new(Config::default()));
        let source = ConfigSource::new(Arc::clone(&handle)).with_file("/etc/aiia/config.toml");
        let mut config = Config::default();
        config.mdns.enabled = BoolOrText::Bool(false);
        config.mdns.hostname = "mac.local".into();
        config.mdns.auto_refresh = false;
        handle.replace(config);
        let settings = source.mdns_settings().expect("the new settings read");
        assert_eq!(settings.enabled, json!(false));
        assert_eq!(settings.hostname, json!("mac.local"));
        assert_eq!(settings.auto_refresh, json!(false));
        assert_eq!(
            source.config_file().as_deref(),
            Some("/etc/aiia/config.toml")
        );
    }

    #[test]
    fn settings_from_an_object_keep_the_loose_values_and_null_the_missing_keys() {
        let object = json!({"enabled": 1, "hostname": ["a"], "extra": true});
        let settings = MdnsSettings::from_object(object.as_object().expect("an object"));
        assert_eq!(settings.enabled, json!(1));
        assert_eq!(settings.hostname, json!(["a"]));
        assert_eq!(settings.service_name, Value::Null);
        assert_eq!(settings.auto_refresh, Value::Null);
    }
}

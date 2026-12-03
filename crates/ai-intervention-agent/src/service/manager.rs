//! The provider that starts the Web UI itself.
//!
//! One Web UI serves the MCP processes of every IDE window of a user. This provider uses the one
//! that answers on the configured port, replaces one of an older release that nobody uses, and
//! starts one when none runs. It keeps a lease on the Web UI while this process lives. When the
//! process ends it stops the Web UI that it started, unless another process still holds a lease.
//!
//! The flow is `ensure_web_ui_running`, `start_web_service`, `_replace_older_web_ui` and the
//! `ServiceManager` of `service_manager.py`, with the log lines and the error codes of those.

use std::collections::HashSet;
use std::io;
use std::path::PathBuf;
use std::sync::{Arc, Mutex, PoisonError};
use std::time::Duration;

use futures_util::future::BoxFuture;
use serde_json::{Value, json};
use tokio::sync::Mutex as AsyncMutex;
use tokio::time::{Instant, sleep};

use crate::clock::{Clock, SystemClock};
use crate::config::ConfigHandle;
use crate::config::pyrepr::repr_text;
use crate::mcp::settings::WebUiSettings;
use crate::mcp::urls::format_url_host;
use crate::mcp::web_client::{Target, WebClient};
use crate::mcp::webui::{EnvLookup, WebUiError, WebUiProvider, target_for};
use crate::pycompat::float_repr;
use crate::web::access::{bind_host_is_wildcard, is_loopback_address};

use super::MANAGER_LOGGER;
use super::client::{
    Checks, PORT_CHECK_TIMEOUT, WebUiNow, is_web_service_running, others_still_use_web_ui,
    reported_version,
};
use super::error::ServiceError;
use super::keeper::{LeaseKeeper, TokenSource};
use super::spawn::{
    ChildProcess, Detach, Launch, OsSpawner, Spawner, WebUiCommand, child_env, is_port_available,
    open_log, os_error_text, web_ui_log_path,
};
use super::start_lock::{LockTiming, lock_path, one_mcp_process_starts};
use super::version::{
    HealthNotes, REPLACE_BUSY, REPLACE_EXIT_WAIT_SECONDS, REPLACE_OFF, is_older_than, own_version,
};

/// Every wait of the manager. The defaults are the numbers of the Python code. A test divides
/// them, so that a start that takes fifteen seconds takes a fraction of one.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Timing {
    /// How long a started Web UI may take to answer (`max_wait`).
    pub start_wait: Duration,
    /// How many times the health is looked at during that time.
    pub start_attempts: u32,
    /// The pause between two looks in the first seconds, and after them.
    pub start_fast: Duration,
    pub start_slow: Duration,
    /// How long the short pause is used.
    pub start_fast_window: Duration,
    /// How long a Web UI gets to end after SIGTERM, and after a kill.
    pub exit_grace: Duration,
    pub kill_grace: Duration,
    /// How long the port may stay taken after the Web UI ended, how often it is looked at and
    /// how long one look may take.
    pub port_release_wait: Duration,
    pub port_release_poll: Duration,
    pub port_release_probe: Duration,
    /// The same three for the old Web UI that was asked to close.
    pub replace_exit_wait: Duration,
    pub replace_poll: Duration,
    pub replace_probe: Duration,
    /// How long the request to close the old Web UI may take.
    pub close_request: Duration,
    /// How often a process that was told to end is asked whether it did.
    pub exit_poll: Duration,
    pub lock: LockTiming,
}

impl Default for Timing {
    fn default() -> Self {
        Self {
            start_wait: Duration::from_secs(15),
            start_attempts: 200,
            start_fast: Duration::from_millis(200),
            start_slow: Duration::from_millis(500),
            start_fast_window: Duration::from_secs(3),
            exit_grace: Duration::from_secs(5),
            kill_grace: Duration::from_secs(2),
            port_release_wait: Duration::from_secs(10),
            port_release_poll: Duration::from_millis(500),
            port_release_probe: Duration::from_secs(1),
            replace_exit_wait: Duration::from_secs_f64(REPLACE_EXIT_WAIT_SECONDS),
            replace_poll: Duration::from_millis(200),
            replace_probe: Duration::from_millis(500),
            close_request: Duration::from_secs(5),
            exit_poll: Duration::from_millis(10),
            lock: LockTiming::default(),
        }
    }
}

impl Timing {
    /// Every wait divided by `divisor`. The number of looks stays.
    #[must_use]
    pub fn divided_by(self, divisor: u32) -> Self {
        let cut = |time: Duration| time / divisor;
        Self {
            start_wait: cut(self.start_wait),
            start_attempts: self.start_attempts,
            start_fast: cut(self.start_fast),
            start_slow: cut(self.start_slow),
            start_fast_window: cut(self.start_fast_window),
            exit_grace: cut(self.exit_grace),
            kill_grace: cut(self.kill_grace),
            port_release_wait: cut(self.port_release_wait),
            port_release_poll: cut(self.port_release_poll),
            port_release_probe: cut(self.port_release_probe),
            replace_exit_wait: cut(self.replace_exit_wait),
            replace_poll: cut(self.replace_poll),
            replace_probe: cut(self.replace_probe),
            close_request: cut(self.close_request),
            exit_poll: cut(self.exit_poll).max(Duration::from_millis(1)),
            lock: LockTiming {
                wait: cut(self.lock.wait),
                poll: cut(self.lock.poll).max(Duration::from_millis(1)),
            },
        }
    }
}

/// A number of seconds as Python prints it in a message: `15` for a whole number that was an
/// `int` in the source, and the float text for the rest.
fn seconds_text(time: Duration) -> String {
    if time.subsec_nanos() == 0 {
        time.as_secs().to_string()
    } else {
        float_repr(time.as_secs_f64())
    }
}

/// What came of the attempt to replace an old Web UI (`_replace_older_web_ui`).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Replacement {
    /// Nothing is left to stop: the caller starts a Web UI of this release, or finds the one that
    /// another call started.
    Replaced,
    /// A task keeps the old one for now.
    Busy,
    /// Any other case: the caller uses the Web UI as it is.
    Kept,
    /// The setting `replace_older_web_ui` is off.
    Off,
}

/// A process that this one started.
struct Registered {
    child: AsyncMutex<Box<dyn ChildProcess>>,
    pid: u32,
    host: String,
    port: i64,
    started_at: f64,
}

/// What `get_status` says about a process.
#[derive(Debug, Clone, PartialEq)]
pub struct ProcessStatus {
    pub name: String,
    pub pid: u32,
    pub running: bool,
    pub start_time: f64,
    pub host: String,
    pub port: i64,
}

/// Why the provider could not be made.
#[derive(Debug, thiserror::Error)]
pub enum SetupError {
    #[error("无法创建 Web UI 租约客户端: {0}")]
    Client(#[from] reqwest::Error),
    #[error("无法确定本程序的路径: {0}")]
    Executable(#[from] io::Error),
}

/// Everything a [`ManagedWebUi`] is made of.
pub struct Parts {
    pub config: Arc<ConfigHandle>,
    pub env: EnvLookup,
    pub http: WebClient,
    pub lease: LeaseKeeper,
    pub command: WebUiCommand,
    pub spawner: Arc<dyn Spawner>,
    pub clock: Arc<dyn Clock>,
    pub timing: Timing,
    /// Where `logs/` is made, for the standard error of the Web UI.
    pub data_dir: PathBuf,
    /// The configuration file, which names the directory of the start lock. `None`: no lock.
    pub config_file: Option<PathBuf>,
}

/// Uses the Web UI of the configured port and starts one when none runs.
pub struct ManagedWebUi {
    inner: Arc<Inner>,
}

struct Inner {
    config: Arc<ConfigHandle>,
    env: EnvLookup,
    http: WebClient,
    /// The release that a Web UI on the port is compared with (`_own_version`).
    own_version: String,
    notes: HealthNotes,
    lease: LeaseKeeper,
    command: WebUiCommand,
    spawner: Arc<dyn Spawner>,
    clock: Arc<dyn Clock>,
    timing: Timing,
    data_dir: PathBuf,
    config_file: Option<PathBuf>,
    /// `_web_service_start_lock`: one start at a time in this process.
    start_gate: AsyncMutex<()>,
    /// `_REPLACE_LOCK` with `_REPLACE_ATTEMPTED`: one replacement at a time, and one try for each
    /// address.
    replacements: AsyncMutex<HashSet<(String, i64)>>,
    /// `ServiceManager._processes`, in the order of registration.
    processes: Mutex<Vec<(String, Arc<Registered>)>>,
    /// The answer to the release of the lease that `release_lease` got, for `cleanup`.
    released: Mutex<Option<Option<Value>>>,
}

impl ManagedWebUi {
    /// A provider that compares the Web UI on the port with the release of this build.
    pub fn new(parts: Parts) -> Self {
        Self::with_version(parts, own_version())
    }

    /// A provider that compares the Web UI on the port with `own_version`. Python reads its
    /// release from the metadata of the package, and its tests replace that function. Here the
    /// release is a dependency like the others, so a test can play a Web UI that is older or
    /// newer than the process without a second build.
    pub fn with_version(parts: Parts, own_version: &str) -> Self {
        Self {
            inner: Arc::new(Inner {
                config: parts.config,
                env: parts.env,
                http: parts.http,
                own_version: own_version.to_owned(),
                notes: HealthNotes::new(),
                lease: parts.lease,
                command: parts.command,
                spawner: parts.spawner,
                clock: parts.clock,
                timing: parts.timing,
                data_dir: parts.data_dir,
                config_file: parts.config_file,
                start_gate: AsyncMutex::new(()),
                replacements: AsyncMutex::new(HashSet::new()),
                processes: Mutex::new(Vec::new()),
                released: Mutex::new(None),
            }),
        }
    }

    /// The provider of the MCP server: it starts this binary with its `web` subcommand, and its
    /// lock and logs sit beside the configuration file.
    pub fn for_this_binary(
        config: Arc<ConfigHandle>,
        env: EnvLookup,
        http: WebClient,
    ) -> Result<Self, SetupError> {
        let for_lease = Arc::clone(&config);
        let token: TokenSource =
            Arc::new(move || for_lease.snapshot().network_security.api_token.clone());
        let config_file = config.path();
        let data_dir = config_file
            .as_deref()
            .and_then(std::path::Path::parent)
            .filter(|dir| !dir.as_os_str().is_empty())
            .map_or_else(|| PathBuf::from("."), std::path::Path::to_path_buf);
        Ok(Self::new(Parts {
            lease: LeaseKeeper::new(token)?,
            command: WebUiCommand::this_binary()?,
            spawner: Arc::new(OsSpawner),
            clock: Arc::new(SystemClock::new()),
            timing: Timing::default(),
            data_dir,
            config_file,
            config,
            env,
            http,
        }))
    }

    /// `_replace_older_web_ui`: stop the Web UI at `target` when it is older than this process and
    /// nobody uses it. `theirs` is the release that it reported. Never fails.
    pub async fn replace_older_web_ui(&self, target: &Target, theirs: &str) -> Replacement {
        self.inner.replace_older_web_ui(target, theirs).await
    }

    /// `start_web_service`: start the Web UI that `settings` name and wait until it answers, one
    /// start at a time in this process and among the MCP processes of the user.
    ///
    /// `ensure_running` calls it when no Web UI of ours answers, and shows the message of its error
    /// alone. This entry keeps the error as it is, with the kind and the code that Python's
    /// exception has (`process_exited`, `start_timeout`, `port_in_use`).
    pub async fn start_web_service(
        &self,
        settings: &WebUiSettings,
        target: &Target,
    ) -> Result<(), ServiceError> {
        self.inner.start_web_service(settings, target).await
    }

    /// `health_check_service`: is the Web UI at `target` this service and healthy? The notes that
    /// it writes share their memory with `ensure_running`, so a program that is not a Web UI, or
    /// a Web UI of another release, is noted once however it is looked at.
    pub async fn health_check_service(&self, target: &Target) -> bool {
        self.inner.checks().health_check_service(target).await
    }

    /// `ServiceManager.is_process_running`.
    pub async fn is_process_running(&self, name: &str) -> bool {
        self.inner.is_process_running(name).await
    }

    /// `ServiceManager.terminate_process`: stop the process and wait for its port.
    pub async fn terminate_process(&self, name: &str) -> bool {
        self.inner.terminate_process(name).await
    }

    /// `ServiceManager.forget_process`: leave the process to itself.
    pub fn forget_process(&self, name: &str) {
        self.inner.forget_process(name);
    }

    /// `ServiceManager.get_status`.
    pub async fn status(&self) -> Vec<ProcessStatus> {
        self.inner.status().await
    }

    /// `ServiceManager.cleanup_all`, given the answer to the release of the lease.
    pub async fn cleanup_all(&self, lease_answer: Option<&Value>) {
        self.inner.cleanup_all(lease_answer).await;
    }

    /// The name that the process of the Web UI of `host` and `port` is registered under.
    pub fn service_name(host: &str, port: i64) -> String {
        format!("web_ui_{host}_{port}")
    }
}

impl WebUiProvider for ManagedWebUi {
    fn target(&self) -> Result<Target, WebUiError> {
        self.inner.load().map(|(_, target)| target)
    }

    fn ensure_running(&self) -> BoxFuture<'_, Result<Target, WebUiError>> {
        Box::pin(async move {
            let (settings, target) = self.inner.load()?;
            let inner = Arc::clone(&self.inner);
            // The Python code runs the start in a thread, which goes on when the call is
            // cancelled. A task does the same here, so that a start is not broken off half way.
            let job = tokio::spawn(async move { inner.ensure(&settings, target).await });
            job.await.unwrap_or_else(|error| {
                Err(WebUiError {
                    class: None,
                    message: format!("启动 Web UI 的任务异常结束: {error}"),
                })
            })
        })
    }

    fn release_lease(&self) -> BoxFuture<'_, Option<Value>> {
        Box::pin(async move {
            let answer = self.inner.lease.release().await;
            *self
                .inner
                .released
                .lock()
                .unwrap_or_else(PoisonError::into_inner) = Some(answer.clone());
            answer
        })
    }

    fn cleanup(&self) -> BoxFuture<'_, ()> {
        Box::pin(async move {
            let remembered = self
                .inner
                .released
                .lock()
                .unwrap_or_else(PoisonError::into_inner)
                .take();
            // `cleanup_all` gives the lease back first. A process that did not do it before
            // does it here, and the answer decides about the Web UI.
            let answer = match remembered {
                Some(answer) => answer,
                None => self.inner.lease.release().await,
            };
            self.inner.cleanup_all(answer.as_ref()).await;
        })
    }
}

impl Inner {
    fn load(&self) -> Result<(WebUiSettings, Target), WebUiError> {
        let snapshot = self.config.snapshot();
        let (settings, _) =
            WebUiSettings::from_config(&snapshot, self.env.as_ref()).map_err(|error| {
                WebUiError {
                    class: Some("ValueError"),
                    message: error.to_string(),
                }
            })?;
        let target = target_for(settings.clone(), &snapshot.network_security.api_token);
        Ok((settings, target))
    }

    fn checks(&self) -> Checks<'_> {
        Checks {
            http: &self.http,
            notes: &self.notes,
            own_version: &self.own_version,
        }
    }

    // ------------------------------------------------------------------------- ensure running

    /// `ensure_web_ui_running`.
    async fn ensure(&self, settings: &WebUiSettings, target: Target) -> Result<Target, WebUiError> {
        if self.attach(settings, &target).await {
            return Ok(target);
        }
        tracing::info!(target: MANAGER_LOGGER, "Web UI 未运行，正在启动...");
        self.start_web_service(settings, &target).await?;
        self.lease.keep(&target);
        Ok(target)
    }

    /// The first half of `ensure_web_ui_running`: is there a Web UI of ours that can be used? A
    /// `true` means that it is, and that the lease is kept. Every way to `false` is a reason to
    /// start one, and the failures are only logged.
    async fn attach(&self, settings: &WebUiSettings, target: &Target) -> bool {
        if !is_web_service_running(&target.host, target.port, PORT_CHECK_TIMEOUT).await {
            return false;
        }
        let reply = match self.http.health(target).await {
            Ok(reply) => reply,
            Err(error) => {
                tracing::debug!(
                    target: MANAGER_LOGGER,
                    "Web UI 健康检查失败，将尝试启动: {}",
                    error.message
                );
                return false;
            }
        };
        let checks = self.checks();
        if !checks.is_this_web_ui(target, &reply, false) {
            return false;
        }
        let theirs = reported_version(&reply);
        let mut outcome = Replacement::Kept;
        match is_older_than(&self.own_version, &theirs) {
            Err(error) => {
                tracing::debug!(
                    target: MANAGER_LOGGER,
                    "Web UI 健康检查失败，将尝试启动: {error}"
                );
                return false;
            }
            Ok(true) => {
                outcome = match (settings.replace_older_web_ui, theirs.as_str()) {
                    (true, Some(version)) => self.replace_older_web_ui(target, version).await,
                    _ => Replacement::Off,
                };
            }
            Ok(false) => {}
        }
        match outcome {
            Replacement::Busy => checks.warn_if_other_version(target, &theirs, Some(REPLACE_BUSY)),
            Replacement::Off => checks.warn_if_other_version(target, &theirs, Some(REPLACE_OFF)),
            Replacement::Kept => checks.warn_if_other_version(target, &theirs, None),
            Replacement::Replaced => {}
        }
        if outcome == Replacement::Replaced {
            return false;
        }
        tracing::debug!(target: MANAGER_LOGGER, "Web UI 已经在运行");
        self.lease.keep(target);
        true
    }

    // ----------------------------------------------------------------------------- replacing

    /// `_replace_older_web_ui`: stop the Web UI on the port when it is older than this process and
    /// nobody uses it. Never fails.
    async fn replace_older_web_ui(&self, target: &Target, theirs: &str) -> Replacement {
        match is_older_than(&self.own_version, &json!(theirs)) {
            Ok(true) => {}
            Ok(false) => return Replacement::Kept,
            Err(error) => return Self::replace_failed(&error.to_string()),
        }
        if !(is_loopback_address(&target.host) || bind_host_is_wildcard(&target.host)) {
            return Replacement::Kept;
        }
        let key = (target.host.clone(), target.port);
        let mut attempted = self.replacements.lock().await;
        let checks = self.checks();
        match checks.web_ui_now(target).await {
            WebUiNow::Error => return Replacement::Kept,
            WebUiNow::Gone => return Replacement::Replaced,
            WebUiNow::Up(version) if version != json!(theirs) => return Replacement::Replaced,
            WebUiNow::Up(_) => {}
        }
        if attempted.contains(&key) {
            return Replacement::Kept;
        }
        match checks.no_task_is_open(target).await {
            None => return Replacement::Kept,
            Some(false) => return Replacement::Busy,
            Some(true) => {}
        }
        attempted.insert(key);
        tracing::info!(
            target: MANAGER_LOGGER,
            "端口 {} 上的 Web UI 是 {theirs} 版，比本 MCP 服务的 {} 版旧，也没有任务在用它：停掉它，换成当前版本",
            target.port,
            self.own_version
        );
        let closed = match self
            .http
            .post_empty(target, "/api/close", Some(self.timing.close_request))
            .await
        {
            Ok(reply) => reply,
            Err(error) => return Self::replace_failed(&error.message),
        };
        if closed.status != 200 {
            tracing::warn!(
                target: MANAGER_LOGGER,
                "旧版 Web UI（{theirs}）拒绝了停止请求（HTTP {}），继续使用它",
                closed.status
            );
            return Replacement::Kept;
        }
        let deadline = Instant::now() + self.timing.replace_exit_wait;
        while Instant::now() < deadline {
            if !is_web_service_running(&target.host, target.port, self.timing.replace_probe).await {
                tracing::info!(
                    target: MANAGER_LOGGER,
                    "旧版 Web UI（{theirs}）已退出，端口 {} 已空出来",
                    target.port
                );
                return Replacement::Replaced;
            }
            sleep(self.timing.replace_poll).await;
        }
        tracing::warn!(
            target: MANAGER_LOGGER,
            "旧版 Web UI（{theirs}）在 {:.0} 秒内没有退出，端口 {} 仍被它占着，继续使用它",
            self.timing.replace_exit_wait.as_secs_f64(),
            target.port
        );
        Replacement::Kept
    }

    fn replace_failed(error: &str) -> Replacement {
        tracing::debug!(
            target: MANAGER_LOGGER,
            "换掉旧版 Web UI 失败（已忽略，继续使用它）: {error}"
        );
        Replacement::Kept
    }

    // ------------------------------------------------------------------------------ starting

    /// `start_web_service`: one start at a time in this process, and one at a time among the MCP
    /// processes of the user.
    async fn start_web_service(
        &self,
        settings: &WebUiSettings,
        target: &Target,
    ) -> Result<(), ServiceError> {
        let _in_process = self.start_gate.lock().await;
        let lock_file = self
            .config_file
            .as_deref()
            .map(|file| lock_path(file, settings.port));
        let _between_processes =
            one_mcp_process_starts(lock_file.as_deref(), settings.port, self.timing.lock).await;
        self.start_web_service_locked(settings, target).await
    }

    /// `_start_web_service_locked`.
    async fn start_web_service_locked(
        &self,
        settings: &WebUiSettings,
        target: &Target,
    ) -> Result<(), ServiceError> {
        let name = ManagedWebUi::service_name(&settings.host, settings.port);
        let checks = self.checks();
        if self.is_process_running(&name).await || checks.health_check_service(target).await {
            tracing::info!(target: MANAGER_LOGGER, "Web 服务已在运行: {}", target.base_url);
            return Ok(());
        }
        if !is_port_available(&settings.host, settings.port).await {
            let message = format!(
                "端口 {}:{} 已被占用（health-check 未识别为本服务）。常见解决方案：\
                 (1) 临时换端口：export AI_INTERVENTION_AGENT_WEB_UI_PORT=<新端口>；\
                 (2) 永久换端口：编辑 config.toml [web_ui] port=<新端口>；\
                 (3) 查看占用进程：lsof -nP -iTCP:{} -sTCP:LISTEN；\
                 详见 docs/troubleshooting.md（Web UI does not start 一节）。",
                settings.host, settings.port, settings.port
            );
            tracing::error!(target: MANAGER_LOGGER, "{message}");
            return Err(ServiceError::unavailable("port_in_use", message));
        }

        let log_path = web_ui_log_path(&self.data_dir);
        let log_file = log_path.as_deref().and_then(open_log);
        if let (Some(path), Some(_)) = (&log_path, &log_file) {
            tracing::info!(
                target: MANAGER_LOGGER,
                "Web UI 子进程日志将写入: {}",
                path.display()
            );
        }
        let has_log = log_file.is_some();

        tracing::info!(
            target: MANAGER_LOGGER,
            "启动 Web 服务进程: {}",
            self.command.line(settings)
        );
        let launch = Launch {
            program: self.command.program.clone(),
            args: self.command.arguments(settings),
            env: child_env(&std::env::vars_os().collect::<Vec<_>>()),
            log: log_file,
            detach: Detach::current(),
        };
        match self.spawner.spawn(launch) {
            Ok(child) => {
                tracing::info!(
                    target: MANAGER_LOGGER,
                    "Web 服务进程已启动，PID: {}",
                    child.id()
                );
                self.register_process(&name, child, settings);
            }
            Err(error) => return self.spawn_failed(&error, target).await,
        }

        let shown_log = if has_log { log_path.as_deref() } else { None };
        let waited = self
            .wait_for_web_ui(&name, settings, target, shown_log)
            .await;
        if waited.is_err() {
            // A failure of the start leaves no process behind.
            self.terminate_process(&name).await;
        }
        waited
    }

    /// The `except` clauses around `Popen`. `Ok` means that a Web UI is running after all.
    async fn spawn_failed(&self, error: &io::Error, target: &Target) -> Result<(), ServiceError> {
        let text = os_error_text(error, Some(&self.command.program));
        match error.kind() {
            io::ErrorKind::NotFound => {
                tracing::error!(
                    target: MANAGER_LOGGER,
                    "Web UI 的可执行文件或脚本未找到: {text}"
                );
                Err(ServiceError::unavailable(
                    "file_not_found",
                    format!("无法启动 Web 服务，文件未找到: {text}"),
                ))
            }
            io::ErrorKind::PermissionDenied => {
                tracing::error!(target: MANAGER_LOGGER, "权限不足，无法启动服务: {text}");
                Err(ServiceError::unavailable(
                    "permission_denied",
                    format!("权限不足，无法启动 Web 服务: {text}"),
                ))
            }
            _ => {
                tracing::error!(target: MANAGER_LOGGER, "启动服务进程时出错: {text}");
                if self.checks().health_check_service(target).await {
                    tracing::info!(
                        target: MANAGER_LOGGER,
                        "服务已经在运行，继续使用现有服务"
                    );
                    return Ok(());
                }
                Err(ServiceError::unavailable(
                    "start_failed",
                    format!("启动 Web 服务失败: {text}"),
                ))
            }
        }
    }

    /// The loop that waits for the health of the Web UI that was started.
    async fn wait_for_web_ui(
        &self,
        name: &str,
        settings: &WebUiSettings,
        target: &Target,
        log_path: Option<&std::path::Path>,
    ) -> Result<(), ServiceError> {
        let timing = &self.timing;
        let checks = self.checks();
        let shown = format!(
            "http://{}:{}",
            format_url_host(&settings.host),
            settings.port
        );
        let started = Instant::now();
        let mut exit_code: Option<i32> = None;
        for attempt in 0..timing.start_attempts {
            if checks.health_check_service(target).await {
                tracing::info!(
                    target: MANAGER_LOGGER,
                    "🌐 Web服务已启动: {shown}（{:.1}s）",
                    started.elapsed().as_secs_f64()
                );
                return Ok(());
            }
            exit_code = self.poll(name).await;
            if exit_code.is_some() {
                break;
            }
            let elapsed = started.elapsed();
            if elapsed >= timing.start_wait {
                break;
            }
            let interval = if elapsed < timing.start_fast_window {
                timing.start_fast
            } else {
                timing.start_slow
            };
            if attempt % 5 == 0 {
                tracing::debug!(
                    target: MANAGER_LOGGER,
                    "等待服务启动... ({:.1}s)",
                    elapsed.as_secs_f64()
                );
            }
            sleep(interval).await;
        }

        if checks.health_check_service(target).await {
            let elapsed = started.elapsed().as_secs_f64();
            match exit_code {
                Some(code) => tracing::info!(
                    target: MANAGER_LOGGER,
                    "Web 服务进程已退出（退出码 {code}），但端口 {} 上已有本服务在运行（另一个 MCP 进程起的），继续使用它",
                    settings.port
                ),
                None => tracing::info!(
                    target: MANAGER_LOGGER,
                    "🌐 Web 服务启动成功: {shown}（{elapsed:.1}s）"
                ),
            }
            return Ok(());
        }

        if let Some(code) = exit_code {
            let cause = log_path.map_or_else(String::new, |path| {
                format!("原因写在它的日志里：{}", path.display())
            });
            return Err(ServiceError::unavailable(
                "process_exited",
                format!(
                    "Web 服务进程启动后退出了（退出码 {code}），没有开始监听端口 {}。{cause}",
                    settings.port
                ),
            ));
        }
        Err(ServiceError::timeout(
            "start_timeout",
            format!(
                "Web 服务启动超时 ({}秒)，请检查端口 {} 是否被占用",
                seconds_text(timing.start_wait),
                settings.port
            ),
        ))
    }

    // ---------------------------------------------------------------------------- the registry

    fn processes(&self) -> std::sync::MutexGuard<'_, Vec<(String, Arc<Registered>)>> {
        self.processes
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
    }

    fn registered(&self, name: &str) -> Option<Arc<Registered>> {
        self.processes()
            .iter()
            .find(|(known, _)| known == name)
            .map(|(_, entry)| Arc::clone(entry))
    }

    /// `ServiceManager.register_process`.
    fn register_process(&self, name: &str, child: Box<dyn ChildProcess>, settings: &WebUiSettings) {
        let entry = Arc::new(Registered {
            pid: child.id(),
            child: AsyncMutex::new(child),
            host: settings.host.clone(),
            port: settings.port,
            started_at: self.clock.unix_seconds(),
        });
        tracing::info!(
            target: MANAGER_LOGGER,
            "已注册服务进程: {name} (PID: {})",
            entry.pid
        );
        let mut all = self.processes();
        match all.iter_mut().find(|(known, _)| known == name) {
            Some(slot) => slot.1 = entry,
            None => all.push((name.to_owned(), entry)),
        }
    }

    /// `ServiceManager.unregister_process`.
    fn unregister_process(&self, name: &str) {
        let mut all = self.processes();
        if let Some(index) = all.iter().position(|(known, _)| known == name) {
            all.remove(index);
            tracing::debug!(target: MANAGER_LOGGER, "已注销服务进程: {name}");
        }
    }

    /// `ServiceManager.forget_process`: no signal and no wait. The Web UI is in a group of its
    /// own, and it ends by itself when the last holder of a lease leaves.
    fn forget_process(&self, name: &str) {
        if self.registered(name).is_none() {
            return;
        }
        Self::release_resources(name);
        self.unregister_process(name);
    }

    /// `_cleanup_process_resources`: the pipes are the ones of Python's `Popen`, and a started
    /// Web UI has none here, so only the line is left.
    fn release_resources(name: &str) {
        tracing::debug!(target: MANAGER_LOGGER, "进程 {name} 的资源已清理");
    }

    /// The exit code of the registered process, or `None` while it runs.
    async fn poll(&self, name: &str) -> Option<i32> {
        let entry = self.registered(name)?;
        entry.child.lock().await.poll().ok().flatten()
    }

    async fn is_process_running(&self, name: &str) -> bool {
        match self.registered(name) {
            Some(entry) => matches!(entry.child.lock().await.poll(), Ok(None)),
            None => false,
        }
    }

    async fn status(&self) -> Vec<ProcessStatus> {
        let entries: Vec<(String, Arc<Registered>)> = self.processes().clone();
        let mut out = Vec::with_capacity(entries.len());
        for (name, entry) in entries {
            let running = matches!(entry.child.lock().await.poll(), Ok(None));
            out.push(ProcessStatus {
                name,
                pid: entry.pid,
                running,
                start_time: entry.started_at,
                host: entry.host.clone(),
                port: entry.port,
            });
        }
        out
    }

    // --------------------------------------------------------------------------- terminating

    /// `ServiceManager.terminate_process`. The entry stays in the registry until the end.
    async fn terminate_process(&self, name: &str) -> bool {
        let Some(entry) = self.registered(name) else {
            return true;
        };
        let outcome = self.terminate_entry(name, &entry).await;
        self.unregister_process(name);
        outcome
    }

    async fn terminate_entry(&self, name: &str, entry: &Registered) -> bool {
        let mut child = entry.child.lock().await;
        match child.poll() {
            Ok(Some(_)) => {
                tracing::debug!(target: MANAGER_LOGGER, "进程 {name} 已经结束");
                Self::release_resources(name);
                return true;
            }
            Ok(None) => {}
            Err(error) => {
                tracing::error!(
                    target: MANAGER_LOGGER,
                    "终止进程 {name} 时出错: {}",
                    os_error_text(&error, None)
                );
                Self::release_resources(name);
                return false;
            }
        }
        tracing::info!(
            target: MANAGER_LOGGER,
            "正在终止服务进程: {name} (PID: {})",
            entry.pid
        );
        let mut success = self.graceful_shutdown(child.as_mut(), name).await;
        if !success {
            success = self.force_shutdown(child.as_mut(), name).await;
        }
        drop(child);
        Self::release_resources(name);
        self.wait_for_port_release(&entry.host, entry.port).await;
        success
    }

    /// Ask the process to end, and wait. `Ok(true)` when it ended, `Ok(false)` when the time
    /// ran out.
    async fn wait_for_exit(
        &self,
        child: &mut dyn ChildProcess,
        limit: Duration,
    ) -> io::Result<bool> {
        let deadline = Instant::now() + limit;
        loop {
            if child.poll()?.is_some() {
                return Ok(true);
            }
            if Instant::now() >= deadline {
                return Ok(false);
            }
            sleep(self.timing.exit_poll).await;
        }
    }

    async fn graceful_shutdown(&self, child: &mut dyn ChildProcess, name: &str) -> bool {
        let outcome = match child.terminate() {
            Ok(()) => self.wait_for_exit(child, self.timing.exit_grace).await,
            Err(error) => Err(error),
        };
        match outcome {
            Ok(true) => {
                tracing::info!(target: MANAGER_LOGGER, "服务进程 {name} 已关闭");
                true
            }
            Ok(false) => {
                tracing::warn!(target: MANAGER_LOGGER, "服务进程 {name} 关闭超时");
                false
            }
            Err(error) => {
                tracing::error!(
                    target: MANAGER_LOGGER,
                    "关闭进程 {name} 失败: {}",
                    os_error_text(&error, None)
                );
                false
            }
        }
    }

    async fn force_shutdown(&self, child: &mut dyn ChildProcess, name: &str) -> bool {
        tracing::warn!(target: MANAGER_LOGGER, "强制终止服务进程: {name}");
        let outcome = match child.kill() {
            Ok(()) => self.wait_for_exit(child, self.timing.kill_grace).await,
            Err(error) => Err(error),
        };
        match outcome {
            Ok(true) => {
                tracing::info!(target: MANAGER_LOGGER, "服务进程 {name} 已强制终止");
                true
            }
            Ok(false) => {
                tracing::error!(target: MANAGER_LOGGER, "强制终止进程 {name} 仍然超时");
                false
            }
            Err(error) => {
                tracing::error!(
                    target: MANAGER_LOGGER,
                    "强制终止进程 {name} 失败: {}",
                    os_error_text(&error, None)
                );
                false
            }
        }
    }

    /// `_wait_for_port_release`: the Web UI that ended may hold its port a moment longer.
    async fn wait_for_port_release(&self, host: &str, port: i64) {
        let started = Instant::now();
        while started.elapsed() < self.timing.port_release_wait {
            if !is_web_service_running(host, port, self.timing.port_release_probe).await {
                tracing::debug!(target: MANAGER_LOGGER, "端口 {host}:{port} 已释放");
                return;
            }
            sleep(self.timing.port_release_poll).await;
        }
        tracing::warn!(
            target: MANAGER_LOGGER,
            "端口 {host}:{port} 在 {}秒内未释放",
            float_repr(self.timing.port_release_wait.as_secs_f64())
        );
    }

    // ----------------------------------------------------------------------------- cleaning up

    /// `ServiceManager.cleanup_all`, from the answer to the release of the lease on. A Web UI that
    /// another MCP process still holds a lease on is left alone, and any other is stopped.
    async fn cleanup_all(&self, lease_answer: Option<&Value>) {
        let names: Vec<String> = self
            .processes()
            .iter()
            .map(|(name, _)| name.clone())
            .collect();
        if names.is_empty() {
            tracing::debug!(target: MANAGER_LOGGER, "没有需要清理的进程");
        } else {
            tracing::info!(target: MANAGER_LOGGER, "开始清理所有服务进程...");
        }
        let mut errors: Vec<String> = Vec::new();
        for name in &names {
            if others_still_use_web_ui(lease_answer) {
                let leases = lease_answer
                    .and_then(|answer| answer.get("leases"))
                    .map_or_else(|| "0".to_owned(), ToString::to_string);
                tracing::info!(
                    target: MANAGER_LOGGER,
                    "还有 {leases} 个 MCP 进程在用 Web UI，保留它: {name}"
                );
                self.forget_process(name);
                continue;
            }
            tracing::debug!(target: MANAGER_LOGGER, "正在清理进程: {name}");
            if !self.terminate_process(name).await {
                errors.push(format!("进程 {name} 清理失败"));
            }
        }
        let remaining: Vec<String> = self
            .processes()
            .iter()
            .map(|(name, _)| name.clone())
            .collect();
        if !remaining.is_empty() {
            let listed: Vec<String> = remaining.iter().map(|name| repr_text(name)).collect();
            tracing::warn!(
                target: MANAGER_LOGGER,
                "仍有进程未清理完成: [{}]",
                listed.join(", ")
            );
            self.processes().clear();
            for name in &remaining {
                tracing::debug!(target: MANAGER_LOGGER, "强制移除进程记录: {name}");
            }
        }
        if errors.is_empty() {
            tracing::info!(target: MANAGER_LOGGER, "所有服务进程清理完成");
        } else {
            tracing::warn!(
                target: MANAGER_LOGGER,
                "服务进程清理完成，但有 {} 个错误:",
                errors.len()
            );
            for error in &errors {
                tracing::warn!(target: MANAGER_LOGGER, "  - {error}");
            }
        }
    }
}

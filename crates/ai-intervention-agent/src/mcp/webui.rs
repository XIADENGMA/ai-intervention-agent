//! How the MCP process gets hold of a running Web UI.
//!
//! The server asks a [`WebUiProvider`] for a Web UI that answers and keeps a lease on it. The
//! provider in this crate, [`AttachOnly`], uses a Web UI that somebody else started and says why
//! when there is none. A provider that starts the Web UI itself implements the same trait.

use std::collections::HashSet;
use std::sync::{Arc, Mutex, PoisonError};
use std::time::Duration;

use futures_util::future::BoxFuture;
use serde_json::Value;
use tokio::net::TcpStream;
use tokio::sync::{Notify, watch};
use tokio::task::JoinHandle;

use crate::constants::WEB_UI_LEASE_RENEW_SECONDS;

use super::config_file::ConfigSource;
use super::settings::WebUiSettings;
use super::taskid::uuid4;
use super::urls::{get_target_base_url, get_target_host};
use super::web_client::{Reply, Target, WebClient, token_for_host};

const PORT_CHECK_TIMEOUT: Duration = Duration::from_secs(2);
const LEASE_CONNECT_TIMEOUT: Duration = Duration::from_millis(500);
const RELEASE_JOIN_TIMEOUT: Duration = Duration::from_secs(1);

/// Reads one environment variable.
pub type EnvLookup = Arc<dyn Fn(&str) -> Option<String> + Send + Sync>;

/// The environment of this process.
pub fn process_env() -> EnvLookup {
    Arc::new(|name| std::env::var(name).ok())
}

/// A Web UI that cannot be reached, or settings that cannot be used.
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
#[error("{message}")]
pub struct WebUiError {
    /// The Python class name that a failure text shows before the message. `None` for the errors
    /// of this project, whose messages are written for people.
    pub class: Option<&'static str>,
    pub message: String,
}

impl WebUiError {
    fn unavailable(message: String) -> Self {
        Self {
            class: None,
            message,
        }
    }
}

/// Finds a Web UI for the MCP server.
pub trait WebUiProvider: Send + Sync {
    /// Where the Web UI is according to the configuration now. Nothing is checked.
    fn target(&self) -> Result<Target, WebUiError>;

    /// Make sure that a Web UI answers, keep a lease on it and say where it is.
    fn ensure_running(&self) -> BoxFuture<'_, Result<Target, WebUiError>>;

    /// Give the lease back. The answer of the Web UI, when there is one.
    fn release_lease(&self) -> BoxFuture<'_, Option<Value>>;
}

/// The address of the Web UI that the configuration and the environment name.
pub fn target_from(
    config: &dyn ConfigSource,
    env: &(dyn Fn(&str) -> Option<String> + Send + Sync),
) -> Result<Target, WebUiError> {
    let snapshot = config.snapshot();
    let (settings, _) = WebUiSettings::from_config(&snapshot, env).map_err(|err| WebUiError {
        class: Some("ValueError"),
        message: err.to_string(),
    })?;
    let target_host = get_target_host(&settings.host).to_owned();
    let token = token_for_host(&target_host, &snapshot.network_security.api_token);
    Ok(Target {
        base_url: get_target_base_url(&settings.host, settings.port),
        host: settings.host,
        target_host,
        port: settings.port,
        token,
        timeout: Duration::from_secs(u64::try_from(settings.timeout).unwrap_or(30)),
        max_retries: u32::try_from(settings.max_retries).unwrap_or(0),
    })
}

/// Whether anything accepts a connection at the address.
pub async fn is_web_service_running(target_host: &str, port: i64) -> bool {
    let Ok(port) = u16::try_from(port) else {
        return false;
    };
    let Ok(addresses) = tokio::net::lookup_host((target_host, port)).await else {
        return false;
    };
    for address in addresses {
        if let Ok(Ok(_)) =
            tokio::time::timeout(PORT_CHECK_TIMEOUT, TcpStream::connect(address)).await
        {
            return true;
        }
    }
    false
}

/// Whether the answer to `GET /api/health` is the one of this service: HTTP 200 and a JSON object
/// with `status` equal to `ok`. Another program on the port can answer 200 to any path.
pub fn is_this_web_ui(reply: &Reply) -> bool {
    reply.status == 200
        && reply
            .json()
            .is_some_and(|body| body.get("status").and_then(Value::as_str) == Some("ok"))
}

/// Renews the lease of this process on the Web UI from a background task.
///
/// The Web UI that this process started with `--exit-when-unused` leaves when no lease is alive.
/// A Web UI of an older release has no lease route and answers 404, and the keeper leaves it
/// alone until the next `keep`.
pub struct LeaseKeeper {
    holder: String,
    client: WebClient,
    source: Arc<dyn Fn() -> Result<Target, WebUiError> + Send + Sync>,
    renew_every: Duration,
    inner: Arc<LeaseShared>,
}

#[derive(Default)]
struct LeaseShared {
    state: Mutex<LeaseState>,
    wake: Notify,
}

#[derive(Default)]
struct LeaseState {
    without_leases: Option<String>,
    leased: Option<Target>,
    worker: Option<Worker>,
}

struct Worker {
    stop: watch::Sender<bool>,
    handle: JoinHandle<()>,
}

impl LeaseKeeper {
    /// `source` gives the Web UI to renew on, read again for each renewal so that a token that
    /// was changed reaches the next request.
    pub fn new(
        source: Arc<dyn Fn() -> Result<Target, WebUiError> + Send + Sync>,
    ) -> Result<Self, reqwest::Error> {
        Self::with_interval(source, Duration::from_secs_f64(WEB_UI_LEASE_RENEW_SECONDS))
    }

    fn with_interval(
        source: Arc<dyn Fn() -> Result<Target, WebUiError> + Send + Sync>,
        renew_every: Duration,
    ) -> Result<Self, reqwest::Error> {
        Ok(Self {
            holder: uuid4().replace('-', ""),
            client: WebClient::with_connect_timeout(LEASE_CONNECT_TIMEOUT)?,
            source,
            renew_every,
            inner: Arc::new(LeaseShared::default()),
        })
    }

    /// The name this process holds its lease under.
    pub fn holder(&self) -> &str {
        &self.holder
    }

    /// Keep a lease on the Web UI. Returns at once. The first renewal runs at once.
    pub fn keep(&self) {
        let mut state = self
            .inner
            .state
            .lock()
            .unwrap_or_else(PoisonError::into_inner);
        state.without_leases = None;
        if let Some(worker) = &state.worker
            && !worker.handle.is_finished()
            && !*worker.stop.borrow()
        {
            self.inner.wake.notify_one();
            return;
        }
        let (stop, stopped) = watch::channel(false);
        let handle = tokio::spawn(run_renewals(
            self.holder.clone(),
            self.client.clone(),
            Arc::clone(&self.source),
            self.renew_every,
            Arc::clone(&self.inner),
            stopped,
        ));
        state.worker = Some(Worker { stop, handle });
    }

    /// Stop renewing and give the lease back. `None` when this process holds no lease or the Web
    /// UI did not answer. The second call does nothing.
    pub async fn release(&self) -> Option<Value> {
        let (worker, leased) = {
            let mut state = self
                .inner
                .state
                .lock()
                .unwrap_or_else(PoisonError::into_inner);
            (state.worker.take(), state.leased.take())
        };
        if let Some(worker) = worker {
            let _ = worker.stop.send(true);
            self.inner.wake.notify_one();
            let _ = tokio::time::timeout(RELEASE_JOIN_TIMEOUT, worker.handle).await;
        }
        let mut target = leased?;
        if let Ok(fresh) = (self.source)()
            && fresh.base_url == target.base_url
        {
            target.token = fresh.token;
        }
        target.max_retries = 0;
        let reply = match self.client.lease(&target, true, &self.holder).await {
            Ok(reply) => reply,
            Err(err) => {
                tracing::debug!(
                    "释放租约失败（Web UI 可能已经退出）: {}",
                    WebClient::describe(&err)
                );
                return None;
            }
        };
        if reply.status != 200 {
            return None;
        }
        reply.json().filter(Value::is_object)
    }

    /// Stop renewing without telling the Web UI. The lease then ends by itself.
    pub fn abandon(&self) {
        let mut state = self
            .inner
            .state
            .lock()
            .unwrap_or_else(PoisonError::into_inner);
        state.leased = None;
        if let Some(worker) = state.worker.take() {
            let _ = worker.stop.send(true);
            self.inner.wake.notify_one();
        }
    }
}

async fn run_renewals(
    holder: String,
    client: WebClient,
    source: Arc<dyn Fn() -> Result<Target, WebUiError> + Send + Sync>,
    renew_every: Duration,
    shared: Arc<LeaseShared>,
    mut stopped: watch::Receiver<bool>,
) {
    while !*stopped.borrow() {
        renew(&holder, &client, &source, &shared, &stopped).await;
        tokio::select! {
            () = shared.wake.notified() => {}
            () = tokio::time::sleep(renew_every) => {}
            _ = stopped.changed() => {}
        }
    }
}

async fn renew(
    holder: &str,
    client: &WebClient,
    source: &Arc<dyn Fn() -> Result<Target, WebUiError> + Send + Sync>,
    shared: &LeaseShared,
    stopped: &watch::Receiver<bool>,
) {
    let Ok(mut target) = source() else {
        return;
    };
    {
        let state = shared.state.lock().unwrap_or_else(PoisonError::into_inner);
        if state.without_leases.as_deref() == Some(target.base_url.as_str()) {
            return;
        }
    }
    target.max_retries = 0;
    let reply = match client.lease(&target, false, holder).await {
        Ok(reply) => reply,
        Err(err) => {
            tracing::debug!(
                "续租失败（Web UI 可能没在运行）: {}",
                WebClient::describe(&err)
            );
            return;
        }
    };
    if reply.status == 404 {
        let mut state = shared.state.lock().unwrap_or_else(PoisonError::into_inner);
        state.without_leases = Some(target.base_url.clone());
        drop(state);
        tracing::info!(
            "Web UI 没有租约接口（版本较旧），它不会自己退出: {}",
            target.base_url
        );
        return;
    }
    if reply.status != 200 {
        tracing::debug!("续租被拒绝: HTTP {}", reply.status);
        return;
    }
    let mut state = shared.state.lock().unwrap_or_else(PoisonError::into_inner);
    if *stopped.borrow() {
        return;
    }
    let first = state
        .leased
        .as_ref()
        .is_none_or(|leased| leased.base_url != target.base_url);
    let url = target.base_url.clone();
    state.leased = Some(target);
    drop(state);
    if first {
        tracing::info!("已向 Web UI 登记租约: {url}");
    }
}

/// Uses the Web UI that is already running at the configured address and never starts one.
pub struct AttachOnly {
    config: Arc<dyn ConfigSource>,
    env: EnvLookup,
    client: WebClient,
    lease: LeaseKeeper,
    noted: Mutex<HashSet<(String, i64, &'static str)>>,
}

impl AttachOnly {
    pub fn new(
        config: Arc<dyn ConfigSource>,
        env: EnvLookup,
        client: WebClient,
    ) -> Result<Self, reqwest::Error> {
        let for_lease_config = Arc::clone(&config);
        let for_lease_env = Arc::clone(&env);
        let lease = LeaseKeeper::new(Arc::new(move || {
            target_from(for_lease_config.as_ref(), for_lease_env.as_ref())
        }))?;
        Ok(Self {
            config,
            env,
            client,
            lease,
            noted: Mutex::new(HashSet::new()),
        })
    }

    /// One warning per address and kind of problem: every tool call checks the health.
    fn note_once(&self, target: &Target, kind: &'static str, message: &str) {
        let first = self
            .noted
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .insert((target.host.clone(), target.port, kind));
        if first {
            tracing::warn!("{message}");
        }
    }

    fn port_in_use(target: &Target) -> WebUiError {
        WebUiError::unavailable(format!(
            "端口 {}:{} 已被占用（health-check 未识别为本服务）。常见解决方案：\
             (1) 临时换端口：export AI_INTERVENTION_AGENT_WEB_UI_PORT=<新端口>；\
             (2) 永久换端口：编辑 config.toml [web_ui] port=<新端口>；\
             (3) 查看占用进程：lsof -nP -iTCP:{} -sTCP:LISTEN；\
             详见 docs/troubleshooting.md（Web UI does not start 一节）。",
            target.host, target.port, target.port
        ))
    }

    fn not_running(target: &Target) -> WebUiError {
        WebUiError::unavailable(format!(
            "Web UI 没有运行：{}:{} 上没有程序在监听，而这个 MCP 服务只连接已经在运行的 Web UI，\
             不会自己启动它。请先运行 `ai-intervention-agent web --host {} --port {}` 启动 Web UI，\
             或者把 web_ui.port 改成它监听的端口。",
            target.host, target.port, target.host, target.port
        ))
    }
}

impl WebUiProvider for AttachOnly {
    fn target(&self) -> Result<Target, WebUiError> {
        target_from(self.config.as_ref(), self.env.as_ref())
    }

    fn ensure_running(&self) -> BoxFuture<'_, Result<Target, WebUiError>> {
        Box::pin(async move {
            let target = self.target()?;
            if !is_web_service_running(&target.target_host, target.port).await {
                return Err(Self::not_running(&target));
            }
            match self.client.health(&target).await {
                Ok(reply) if is_this_web_ui(&reply) => {
                    self.lease.keep();
                    return Ok(target);
                }
                Ok(reply) if reply.status == 200 => self.note_once(
                    &target,
                    "not-this-web-ui",
                    &format!(
                        "端口 {} 上有程序对 /api/health 回了 HTTP 200，但内容不是本服务的 \
                         {{\"status\": \"ok\"}}；不把它当作 Web UI。请停掉占用该端口的程序，\
                         或者把 web_ui.port 换成别的端口",
                        target.port
                    ),
                ),
                Ok(reply) => tracing::warn!("服务健康检查失败，状态码: {}", reply.status),
                Err(err) => tracing::debug!(
                    "Web UI 健康检查失败，将尝试启动: {}",
                    WebClient::describe(&err)
                ),
            }
            Err(Self::port_in_use(&target))
        })
    }

    fn release_lease(&self) -> BoxFuture<'_, Option<Value>> {
        Box::pin(self.lease.release())
    }
}

#[cfg(test)]
mod tests {
    use axum::Router;
    use axum::routing::{get, post};
    use tokio::net::TcpListener;

    use crate::config::{Config, ConfigHandle};

    use super::*;

    async fn serve(router: Router) -> u16 {
        let listener = TcpListener::bind("127.0.0.1:0").await.expect("bind");
        let port = listener.local_addr().expect("address").port();
        tokio::spawn(async move {
            let _ = axum::serve(listener, router).await;
        });
        port
    }

    fn provider(port: u16) -> AttachOnly {
        let mut config = Config::default();
        config.web_ui.port = i64::from(port);
        config.network_security.bind_interface = "127.0.0.1".to_owned();
        let env: EnvLookup = Arc::new(|_| None);
        AttachOnly::new(
            Arc::new(ConfigHandle::new(config)),
            env,
            WebClient::new().expect("client"),
        )
        .expect("provider")
    }

    fn free_port() -> u16 {
        let listener = std::net::TcpListener::bind("127.0.0.1:0").expect("bind");
        listener.local_addr().expect("address").port()
    }

    #[tokio::test]
    async fn a_web_ui_that_answers_ok_is_used_and_leased() {
        let leases = Arc::new(Mutex::new(Vec::<String>::new()));
        let seen = Arc::clone(&leases);
        let released = Arc::clone(&leases);
        let router = Router::new()
            .route(
                "/api/health",
                get(|| async { axum::Json(serde_json::json!({"status": "ok"})) }),
            )
            .route(
                "/api/lease",
                post(move |body: String| async move {
                    seen.lock().expect("lock").push(format!("renew {body}"));
                    axum::Json(serde_json::json!({"status": "ok", "leases": 1}))
                }),
            )
            .route(
                "/api/lease/release",
                post(move |body: String| async move {
                    released
                        .lock()
                        .expect("lock")
                        .push(format!("release {body}"));
                    axum::Json(serde_json::json!({"status": "ok", "leases": 0, "exiting": true}))
                }),
            );
        let port = serve(router).await;
        let provider = provider(port);
        let target = provider.ensure_running().await.expect("running");
        assert_eq!(target.base_url, format!("http://127.0.0.1:{port}"));
        assert_eq!(target.token, None);
        for _ in 0..50 {
            if !leases.lock().expect("lock").is_empty() {
                break;
            }
            tokio::time::sleep(Duration::from_millis(20)).await;
        }
        let answer = provider.release_lease().await.expect("answer");
        assert_eq!(answer["exiting"], true);
        let log = leases.lock().expect("lock").clone();
        assert_eq!(log.len(), 2, "{log:?}");
        assert!(log[0].starts_with("renew {\"holder\":\""), "{log:?}");
        assert!(log[1].starts_with("release {\"holder\":\""), "{log:?}");
        assert!(provider.release_lease().await.is_none());
    }

    #[tokio::test]
    async fn another_program_on_the_port_is_not_the_web_ui() {
        let router = Router::new().route("/api/health", get(|| async { "<html>200</html>" }));
        let port = serve(router).await;
        let error = provider(port).ensure_running().await.expect_err("foreign");
        assert!(error.class.is_none());
        assert!(
            error
                .message
                .starts_with(&format!("端口 127.0.0.1:{port} 已被占用")),
            "{}",
            error.message
        );
        assert!(error.message.contains("lsof -nP -iTCP:"));
    }

    #[tokio::test]
    async fn only_a_status_of_ok_makes_a_web_ui() {
        for body in [
            serde_json::json!({"status": "starting"}),
            serde_json::json!({"ok": true}),
            serde_json::json!(["status", "ok"]),
        ] {
            let router = Router::new().route(
                "/api/health",
                get(move || {
                    let body = body.clone();
                    async move { axum::Json(body) }
                }),
            );
            let port = serve(router).await;
            let error = provider(port).ensure_running().await.expect_err("foreign");
            assert!(error.message.contains("已被占用"), "{}", error.message);
        }
        let router = Router::new().route(
            "/api/health",
            get(|| async {
                (
                    axum::http::StatusCode::SERVICE_UNAVAILABLE,
                    axum::Json(serde_json::json!({"status": "ok"})),
                )
            }),
        );
        let port = serve(router).await;
        assert!(provider(port).ensure_running().await.is_err());
    }

    #[tokio::test]
    async fn nothing_on_the_port_is_reported_not_started() {
        let port = free_port();
        let error = provider(port).ensure_running().await.expect_err("nothing");
        assert!(
            error
                .message
                .contains(&format!("127.0.0.1:{port} 上没有程序在监听")),
            "{}",
            error.message
        );
    }

    #[tokio::test]
    async fn a_port_out_of_range_is_a_value_error() {
        let mut config = Config::default();
        config.web_ui.port = 70000;
        let env: EnvLookup = Arc::new(|_| None);
        let provider = AttachOnly::new(
            Arc::new(ConfigHandle::new(config)),
            env,
            WebClient::new().expect("client"),
        )
        .expect("provider");
        let error = provider.target().expect_err("range");
        assert_eq!(error.class, Some("ValueError"));
        assert!(
            error
                .message
                .starts_with("Web UI 配置错误: 1 validation error")
        );
    }

    fn keeper_for(port: u16, every: Duration) -> LeaseKeeper {
        let mut config = Config::default();
        config.web_ui.port = i64::from(port);
        config.network_security.bind_interface = "127.0.0.1".to_owned();
        let config = Arc::new(ConfigHandle::new(config));
        let env: EnvLookup = Arc::new(|_| None);
        LeaseKeeper::with_interval(
            Arc::new(move || target_from(config.as_ref(), env.as_ref())),
            every,
        )
        .expect("keeper")
    }

    fn counting_router(
        renew_status: axum::http::StatusCode,
        release_status: axum::http::StatusCode,
    ) -> (Router, Arc<std::sync::atomic::AtomicUsize>) {
        let renewals = Arc::new(std::sync::atomic::AtomicUsize::new(0));
        let counter = Arc::clone(&renewals);
        let router = Router::new()
            .route(
                "/api/lease",
                post(move || async move {
                    counter.fetch_add(1, std::sync::atomic::Ordering::SeqCst);
                    (
                        renew_status,
                        axum::Json(serde_json::json!({"status": "ok"})),
                    )
                }),
            )
            .route(
                "/api/lease/release",
                post(move || async move {
                    (
                        release_status,
                        axum::Json(serde_json::json!({"status": "ok", "leases": 2})),
                    )
                }),
            );
        (router, renewals)
    }

    #[tokio::test]
    async fn the_lease_is_renewed_on_a_timer() {
        let (router, renewals) =
            counting_router(axum::http::StatusCode::OK, axum::http::StatusCode::OK);
        let port = serve(router).await;
        let keeper = keeper_for(port, Duration::from_millis(40));
        keeper.keep();
        tokio::time::sleep(Duration::from_millis(400)).await;
        let count = renewals.load(std::sync::atomic::Ordering::SeqCst);
        assert!((4..=14).contains(&count), "{count}");
        let answer = keeper.release().await.expect("answer");
        assert_eq!(answer["leases"], 2);
        let after = renewals.load(std::sync::atomic::Ordering::SeqCst);
        tokio::time::sleep(Duration::from_millis(200)).await;
        assert_eq!(renewals.load(std::sync::atomic::Ordering::SeqCst), after);
    }

    #[tokio::test]
    async fn a_web_ui_without_lease_routes_is_left_alone_until_the_next_keep() {
        let (router, renewals) = counting_router(
            axum::http::StatusCode::NOT_FOUND,
            axum::http::StatusCode::OK,
        );
        let port = serve(router).await;
        let keeper = keeper_for(port, Duration::from_millis(40));
        keeper.keep();
        tokio::time::sleep(Duration::from_millis(300)).await;
        assert_eq!(renewals.load(std::sync::atomic::Ordering::SeqCst), 1);
        keeper.keep();
        tokio::time::sleep(Duration::from_millis(300)).await;
        assert_eq!(renewals.load(std::sync::atomic::Ordering::SeqCst), 2);
        assert!(keeper.release().await.is_none());
    }

    #[tokio::test]
    async fn a_refused_release_gives_no_answer() {
        let (router, _) = counting_router(
            axum::http::StatusCode::OK,
            axum::http::StatusCode::INTERNAL_SERVER_ERROR,
        );
        let port = serve(router).await;
        let keeper = keeper_for(port, Duration::from_millis(40));
        keeper.keep();
        tokio::time::sleep(Duration::from_millis(150)).await;
        assert!(keeper.release().await.is_none());
    }

    #[tokio::test]
    async fn an_abandoned_lease_is_not_given_back() {
        let (router, renewals) =
            counting_router(axum::http::StatusCode::OK, axum::http::StatusCode::OK);
        let port = serve(router).await;
        let keeper = keeper_for(port, Duration::from_millis(40));
        keeper.keep();
        tokio::time::sleep(Duration::from_millis(150)).await;
        keeper.abandon();
        let after = renewals.load(std::sync::atomic::Ordering::SeqCst);
        tokio::time::sleep(Duration::from_millis(200)).await;
        assert!(renewals.load(std::sync::atomic::Ordering::SeqCst) <= after + 1);
        assert!(keeper.release().await.is_none());
    }

    #[test]
    fn the_token_goes_with_a_remote_address_only() {
        let mut config = Config::default();
        config.network_security.api_token = "secret-token-value".to_owned();
        config.network_security.bind_interface = "192.168.1.9".to_owned();
        let none: EnvLookup = Arc::new(|_| None);
        let remote =
            target_from(&ConfigHandle::new(config.clone()), none.as_ref()).expect("remote");
        assert_eq!(remote.token.as_deref(), Some("secret-token-value"));
        assert_eq!(remote.base_url, "http://192.168.1.9:8080");

        config.network_security.bind_interface = "0.0.0.0".to_owned();
        let wildcard = target_from(&ConfigHandle::new(config), none.as_ref()).expect("wildcard");
        assert_eq!(wildcard.token, None);
        assert_eq!(wildcard.target_host, "localhost");
    }
}

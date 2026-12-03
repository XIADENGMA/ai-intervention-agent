//! The lease keeper: the MCP process side of the leases on the Web UI.
//!
//! [`LeaseKeeper::keep`] starts a task that renews the lease of this process on the Web UI every
//! few seconds. [`LeaseKeeper::release`] stops the task and gives the lease back. The Web UI
//! answers a release with the number of leases that are still alive, and the caller uses it to
//! decide whether to stop a Web UI that it started.
//!
//! A Web UI of an older release has no lease routes and answers `404`. The keeper then does
//! nothing for that Web UI until the next `keep` call.

use std::sync::{Arc, Mutex, PoisonError};
use std::time::Duration;

use futures_util::FutureExt;
use serde_json::Value;
use tokio::sync::{Notify, watch};
use tokio::task::JoinHandle;

use crate::constants::WEB_UI_LEASE_RENEW_SECONDS;
use crate::mcp::taskid::uuid4;
use crate::mcp::web_client::{Target, WebClient, token_for_host};

use super::KEEPER_LOGGER;

/// How long a request that carries a lease may wait to connect. A lease call must not wait for a
/// Web UI that does not answer.
const LEASE_CONNECT_TIMEOUT: Duration = Duration::from_millis(500);

/// How long `release` waits for the renewal task to end (`_JOIN_SECONDS`).
const RELEASE_JOIN_TIMEOUT: Duration = Duration::from_secs(1);

/// The API token of now. It is read for each request, so a token that was rotated reaches the
/// next request without a new client.
pub type TokenSource = Arc<dyn Fn() -> String + Send + Sync>;

/// Holds one lease for this process on a Web UI and renews it from a background task.
pub struct LeaseKeeper {
    holder: String,
    client: WebClient,
    token: TokenSource,
    renew_every: Duration,
    inner: Arc<Shared>,
}

#[derive(Default)]
struct Shared {
    state: Mutex<State>,
    wake: Notify,
}

#[derive(Default)]
struct State {
    /// The Web UI that the task renews the lease on (`_url`).
    renewing: Option<Target>,
    /// The Web UI that accepted the last renewal. `release` goes there (`_leased_url`).
    leased: Option<Target>,
    /// The URL of a Web UI that answered 404: it is of a release without leases
    /// (`_without_leases`).
    without_leases: Option<String>,
    worker: Option<Worker>,
}

struct Worker {
    stop: watch::Sender<bool>,
    handle: JoinHandle<()>,
}

impl LeaseKeeper {
    /// A keeper that renews every [`WEB_UI_LEASE_RENEW_SECONDS`] under a name of its own.
    pub fn new(token: TokenSource) -> Result<Self, reqwest::Error> {
        Self::with_options(
            token,
            Duration::from_secs_f64(WEB_UI_LEASE_RENEW_SECONDS),
            None,
        )
    }

    /// A keeper with the time between renewals and the name that it holds the lease under.
    pub fn with_options(
        token: TokenSource,
        renew_every: Duration,
        holder: Option<String>,
    ) -> Result<Self, reqwest::Error> {
        Ok(Self {
            // `holder or uuid.uuid4().hex`: an empty name is no name.
            holder: holder
                .filter(|name| !name.is_empty())
                .unwrap_or_else(|| uuid4().replace('-', "")),
            client: WebClient::with_connect_timeout(LEASE_CONNECT_TIMEOUT)?,
            token,
            renew_every,
            inner: Arc::new(Shared::default()),
        })
    }

    /// The name this process holds its lease under.
    pub fn holder(&self) -> &str {
        &self.holder
    }

    /// Keep a lease on the Web UI at `target`. Returns at once.
    ///
    /// Call it each time the Web UI is known to be up. The first renewal runs at once, so a Web
    /// UI that was just started or restarted gets its lease without delay. The address is the
    /// one of this call, and the task keeps it until the next call, whatever the configuration
    /// says in the meantime.
    pub fn keep(&self, target: &Target) {
        let mut state = self
            .inner
            .state
            .lock()
            .unwrap_or_else(PoisonError::into_inner);
        state.renewing = Some(target.clone());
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
            Arc::clone(&self.token),
            self.renew_every,
            Arc::clone(&self.inner),
            stopped,
        ));
        state.worker = Some(Worker { stop, handle });
    }

    /// Stop renewing and give the lease back.
    ///
    /// Returns what the Web UI answered, `{"status": "ok", "leases": n, "exiting": bool}`.
    /// Returns `None` when this process holds no lease, or the Web UI did not answer. The call
    /// does nothing the second time.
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
        let target = request_target(&leased?, &self.token);
        let reply = match self.client.lease(&target, true, &self.holder).await {
            Ok(reply) => reply,
            Err(error) => {
                tracing::debug!(
                    target: KEEPER_LOGGER,
                    "释放租约失败（Web UI 可能已经退出）: {}",
                    error.message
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

impl Drop for LeaseKeeper {
    /// A keeper that goes away must not leave a task that renews for it. The Python thread is a
    /// daemon and dies with the process.
    fn drop(&mut self) {
        self.abandon();
    }
}

/// The target of one request: the token of now for the host of the address, and no retries. A
/// lease call must not wait for a Web UI that is gone.
fn request_target(target: &Target, token: &TokenSource) -> Target {
    Target {
        token: token_for_host(&target.target_host, &token()),
        max_retries: 0,
        ..target.clone()
    }
}

async fn run_renewals(
    holder: String,
    client: WebClient,
    token: TokenSource,
    renew_every: Duration,
    shared: Arc<Shared>,
    mut stopped: watch::Receiver<bool>,
) {
    while !*stopped.borrow() {
        // Clear before the renewal: a `keep` call that arrives during it ends the next wait at
        // once, and one that came before it is already served by this renewal.
        let _ = shared.wake.notified().now_or_never();
        renew(&holder, &client, &token, &shared, &stopped).await;
        tokio::select! {
            () = shared.wake.notified() => {}
            () = tokio::time::sleep(renew_every) => {}
            changed = stopped.changed() => {
                // A sender that is gone means that nobody wants the lease any more.
                if changed.is_err() {
                    break;
                }
            }
        }
    }
}

async fn renew(
    holder: &str,
    client: &WebClient,
    token: &TokenSource,
    shared: &Shared,
    stopped: &watch::Receiver<bool>,
) {
    let target = {
        let state = shared.state.lock().unwrap_or_else(PoisonError::into_inner);
        match &state.renewing {
            None => return,
            Some(target) if state.without_leases.as_deref() == Some(target.base_url.as_str()) => {
                return;
            }
            Some(target) => target.clone(),
        }
    };
    let request = request_target(&target, token);
    let reply = match client.lease(&request, false, holder).await {
        Ok(reply) => reply,
        Err(error) => {
            tracing::debug!(
                target: KEEPER_LOGGER,
                "续租失败（Web UI 可能没在运行）: {}",
                error.message
            );
            return;
        }
    };
    if reply.status == 404 {
        shared
            .state
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .without_leases = Some(target.base_url.clone());
        tracing::info!(
            target: KEEPER_LOGGER,
            "Web UI 没有租约接口（版本较旧），它不会自己退出: {}",
            target.base_url
        );
        return;
    }
    if reply.status != 200 {
        tracing::debug!(target: KEEPER_LOGGER, "续租被拒绝: HTTP {}", reply.status);
        return;
    }
    let first = {
        let mut state = shared.state.lock().unwrap_or_else(PoisonError::into_inner);
        if *stopped.borrow() {
            return;
        }
        let first = state
            .leased
            .as_ref()
            .is_none_or(|leased| leased.base_url != target.base_url);
        state.leased = Some(target.clone());
        first
    };
    if first {
        tracing::info!(target: KEEPER_LOGGER, "已向 Web UI 登记租约: {}", target.base_url);
    }
}

#[cfg(test)]
mod tests {
    use std::sync::atomic::{AtomicUsize, Ordering};

    use axum::Router;
    use axum::http::{HeaderMap, StatusCode};
    use axum::routing::post;
    use serde_json::json;
    use tokio::net::TcpListener;

    use super::*;
    use crate::mcp::web_client::TOKEN_HEADER;

    async fn serve(router: Router) -> u16 {
        let listener = TcpListener::bind("127.0.0.1:0").await.expect("bind");
        let port = listener.local_addr().expect("address").port();
        tokio::spawn(async move {
            let _ = axum::serve(listener, router).await;
        });
        port
    }

    fn target(host: &str, port: u16) -> Target {
        Target {
            host: host.to_owned(),
            target_host: host.to_owned(),
            port: i64::from(port),
            base_url: format!("http://{host}:{port}"),
            token: None,
            timeout: Duration::from_secs(30),
            max_retries: 3,
        }
    }

    fn no_token() -> TokenSource {
        Arc::new(String::new)
    }

    fn keeper(every: Duration) -> LeaseKeeper {
        LeaseKeeper::with_options(no_token(), every, None).expect("keeper")
    }

    /// A Web UI that counts the renewals and the releases and answers with the given statuses.
    fn counting_router(
        renew_status: StatusCode,
        release_status: StatusCode,
    ) -> (Router, Arc<AtomicUsize>, Arc<AtomicUsize>) {
        let renewals = Arc::new(AtomicUsize::new(0));
        let releases = Arc::new(AtomicUsize::new(0));
        let renewed = Arc::clone(&renewals);
        let released = Arc::clone(&releases);
        let router = Router::new()
            .route(
                "/api/lease",
                post(move || async move {
                    renewed.fetch_add(1, Ordering::SeqCst);
                    (renew_status, axum::Json(json!({"status": "ok"})))
                }),
            )
            .route(
                "/api/lease/release",
                post(move || async move {
                    released.fetch_add(1, Ordering::SeqCst);
                    (
                        release_status,
                        axum::Json(json!({"status": "ok", "leases": 2})),
                    )
                }),
            );
        (router, renewals, releases)
    }

    #[test]
    fn the_holder_is_a_uuid_without_hyphens() {
        let first = keeper(Duration::from_secs(1));
        let second = keeper(Duration::from_secs(1));
        assert_eq!(first.holder().len(), 32);
        assert!(first.holder().chars().all(|c| c.is_ascii_hexdigit()));
        assert_ne!(first.holder(), second.holder());
        let named =
            LeaseKeeper::with_options(no_token(), Duration::from_secs(1), Some("mine".to_owned()))
                .expect("keeper");
        assert_eq!(named.holder(), "mine");
    }

    #[tokio::test]
    async fn the_lease_is_renewed_on_a_timer_and_given_back() {
        let (router, renewals, releases) = counting_router(StatusCode::OK, StatusCode::OK);
        let port = serve(router).await;
        let keeper = keeper(Duration::from_millis(40));
        keeper.keep(&target("127.0.0.1", port));
        tokio::time::sleep(Duration::from_millis(400)).await;
        let count = renewals.load(Ordering::SeqCst);
        assert!((4..=14).contains(&count), "{count}");
        let answer = keeper.release().await.expect("answer");
        assert_eq!(answer["leases"], 2);
        assert_eq!(releases.load(Ordering::SeqCst), 1);
        let after = renewals.load(Ordering::SeqCst);
        tokio::time::sleep(Duration::from_millis(200)).await;
        assert_eq!(renewals.load(Ordering::SeqCst), after);
        assert!(
            keeper.release().await.is_none(),
            "the second call does nothing"
        );
        assert_eq!(releases.load(Ordering::SeqCst), 1);
    }

    #[tokio::test]
    async fn the_body_names_the_holder() {
        let bodies = Arc::new(Mutex::new(Vec::<String>::new()));
        let seen = Arc::clone(&bodies);
        let router = Router::new().route(
            "/api/lease",
            post(move |body: String| async move {
                seen.lock().expect("lock").push(body);
                axum::Json(json!({"status": "ok"}))
            }),
        );
        let port = serve(router).await;
        let keeper = LeaseKeeper::with_options(
            no_token(),
            Duration::from_secs(60),
            Some("holder-1".to_owned()),
        )
        .expect("keeper");
        keeper.keep(&target("127.0.0.1", port));
        for _ in 0..100 {
            if !bodies.lock().expect("lock").is_empty() {
                break;
            }
            tokio::time::sleep(Duration::from_millis(20)).await;
        }
        assert_eq!(*bodies.lock().expect("lock"), [r#"{"holder":"holder-1"}"#]);
    }

    #[tokio::test]
    async fn a_second_keep_renews_at_once() {
        let (router, renewals, _) = counting_router(StatusCode::OK, StatusCode::OK);
        let port = serve(router).await;
        let keeper = keeper(Duration::from_secs(60));
        let web_ui = target("127.0.0.1", port);
        keeper.keep(&web_ui);
        for _ in 0..100 {
            if renewals.load(Ordering::SeqCst) == 1 {
                break;
            }
            tokio::time::sleep(Duration::from_millis(20)).await;
        }
        assert_eq!(renewals.load(Ordering::SeqCst), 1);
        keeper.keep(&web_ui);
        for _ in 0..100 {
            if renewals.load(Ordering::SeqCst) == 2 {
                break;
            }
            tokio::time::sleep(Duration::from_millis(20)).await;
        }
        assert_eq!(renewals.load(Ordering::SeqCst), 2, "no wait for the timer");
    }

    #[tokio::test]
    async fn a_web_ui_without_lease_routes_is_left_alone_until_the_next_keep() {
        let (router, renewals, _) = counting_router(StatusCode::NOT_FOUND, StatusCode::OK);
        let port = serve(router).await;
        let keeper = keeper(Duration::from_millis(40));
        let web_ui = target("127.0.0.1", port);
        keeper.keep(&web_ui);
        tokio::time::sleep(Duration::from_millis(300)).await;
        assert_eq!(renewals.load(Ordering::SeqCst), 1);
        keeper.keep(&web_ui);
        tokio::time::sleep(Duration::from_millis(300)).await;
        assert_eq!(renewals.load(Ordering::SeqCst), 2);
        assert!(keeper.release().await.is_none(), "it holds no lease");
    }

    #[tokio::test]
    async fn a_refused_renewal_leaves_no_lease_to_give_back() {
        let (router, renewals, releases) =
            counting_router(StatusCode::TOO_MANY_REQUESTS, StatusCode::OK);
        let port = serve(router).await;
        let keeper = keeper(Duration::from_millis(40));
        keeper.keep(&target("127.0.0.1", port));
        tokio::time::sleep(Duration::from_millis(200)).await;
        assert!(renewals.load(Ordering::SeqCst) >= 2, "it keeps trying");
        assert!(keeper.release().await.is_none());
        assert_eq!(releases.load(Ordering::SeqCst), 0);
    }

    #[tokio::test]
    async fn a_refused_release_gives_no_answer() {
        let (router, _, releases) =
            counting_router(StatusCode::OK, StatusCode::INTERNAL_SERVER_ERROR);
        let port = serve(router).await;
        let keeper = keeper(Duration::from_millis(40));
        keeper.keep(&target("127.0.0.1", port));
        tokio::time::sleep(Duration::from_millis(150)).await;
        assert!(keeper.release().await.is_none());
        assert_eq!(releases.load(Ordering::SeqCst), 1);
    }

    #[tokio::test]
    async fn an_answer_that_is_not_an_object_is_no_answer() {
        let router = Router::new()
            .route(
                "/api/lease",
                post(|| async { axum::Json(json!({"status": "ok"})) }),
            )
            .route(
                "/api/lease/release",
                post(|| async { axum::Json(json!([1, 2])) }),
            );
        let port = serve(router).await;
        let keeper = keeper(Duration::from_millis(40));
        keeper.keep(&target("127.0.0.1", port));
        tokio::time::sleep(Duration::from_millis(150)).await;
        assert!(keeper.release().await.is_none());
    }

    #[tokio::test]
    async fn an_abandoned_lease_is_not_given_back() {
        let (router, renewals, releases) = counting_router(StatusCode::OK, StatusCode::OK);
        let port = serve(router).await;
        let keeper = keeper(Duration::from_millis(40));
        keeper.keep(&target("127.0.0.1", port));
        tokio::time::sleep(Duration::from_millis(150)).await;
        keeper.abandon();
        let after = renewals.load(Ordering::SeqCst);
        tokio::time::sleep(Duration::from_millis(200)).await;
        assert!(renewals.load(Ordering::SeqCst) <= after + 1);
        assert!(keeper.release().await.is_none());
        assert_eq!(releases.load(Ordering::SeqCst), 0);
    }

    #[tokio::test]
    async fn a_dropped_keeper_stops_renewing() {
        let (router, renewals, _) = counting_router(StatusCode::OK, StatusCode::OK);
        let port = serve(router).await;
        let dropped = keeper(Duration::from_millis(40));
        dropped.keep(&target("127.0.0.1", port));
        tokio::time::sleep(Duration::from_millis(150)).await;
        drop(dropped);
        tokio::time::sleep(Duration::from_millis(100)).await;
        let after = renewals.load(Ordering::SeqCst);
        tokio::time::sleep(Duration::from_millis(250)).await;
        assert_eq!(renewals.load(Ordering::SeqCst), after);
    }

    #[tokio::test]
    async fn a_web_ui_that_is_not_there_is_tried_again() {
        let free = {
            let listener = std::net::TcpListener::bind("127.0.0.1:0").expect("bind");
            listener.local_addr().expect("address").port()
        };
        let keeper = keeper(Duration::from_millis(30));
        keeper.keep(&target("127.0.0.1", free));
        tokio::time::sleep(Duration::from_millis(150)).await;
        assert!(keeper.release().await.is_none(), "no lease was ever given");
    }

    #[tokio::test]
    async fn the_address_of_keep_stays_until_the_next_keep() {
        let (first_router, first_count, _) = counting_router(StatusCode::OK, StatusCode::OK);
        let (second_router, second_count, _) = counting_router(StatusCode::OK, StatusCode::OK);
        let first = serve(first_router).await;
        let second = serve(second_router).await;
        let keeper = keeper(Duration::from_millis(40));
        keeper.keep(&target("127.0.0.1", first));
        tokio::time::sleep(Duration::from_millis(150)).await;
        assert_eq!(second_count.load(Ordering::SeqCst), 0);
        keeper.keep(&target("127.0.0.1", second));
        tokio::time::sleep(Duration::from_millis(150)).await;
        let stopped_at = first_count.load(Ordering::SeqCst);
        assert!(second_count.load(Ordering::SeqCst) >= 1);
        tokio::time::sleep(Duration::from_millis(150)).await;
        assert!(
            first_count.load(Ordering::SeqCst) <= stopped_at + 1,
            "the first Web UI is not renewed any more"
        );
    }

    #[tokio::test]
    async fn the_token_is_read_for_each_request_and_goes_to_a_remote_host_only() {
        let seen = Arc::new(Mutex::new(Vec::<String>::new()));
        let log = Arc::clone(&seen);
        let router = Router::new().route(
            "/api/lease",
            post(move |headers: HeaderMap| async move {
                let token = headers
                    .get(TOKEN_HEADER)
                    .and_then(|value| value.to_str().ok())
                    .unwrap_or("none")
                    .to_owned();
                log.lock().expect("lock").push(token);
                axum::Json(json!({"status": "ok"}))
            }),
        );
        let port = serve(router).await;
        let current = Arc::new(Mutex::new("first-token-0123456789abcdef".to_owned()));
        let source = Arc::clone(&current);
        let keeper = LeaseKeeper::with_options(
            Arc::new(move || source.lock().expect("lock").clone()),
            Duration::from_millis(40),
            None,
        )
        .expect("keeper");
        // The address is the loopback one, so no token goes with it.
        keeper.keep(&target("127.0.0.1", port));
        tokio::time::sleep(Duration::from_millis(150)).await;
        keeper.abandon();
        assert!(
            seen.lock()
                .expect("lock")
                .iter()
                .all(|token| token == "none"),
            "{seen:?}"
        );
        // The same Web UI under a name that is not loopback gets the token of now.
        let mut remote = target("127.0.0.1", port);
        remote.target_host = "192.0.2.1".to_owned();
        let request = request_target(&remote, &keeper_token(&current));
        assert_eq!(
            request.token.as_deref(),
            Some("first-token-0123456789abcdef")
        );
        *current.lock().expect("lock") = "second-token-0123456789abcdef".to_owned();
        let request = request_target(&remote, &keeper_token(&current));
        assert_eq!(
            request.token.as_deref(),
            Some("second-token-0123456789abcdef")
        );
        assert_eq!(request.max_retries, 0);
    }

    fn keeper_token(current: &Arc<Mutex<String>>) -> TokenSource {
        let source = Arc::clone(current);
        Arc::new(move || source.lock().expect("lock").clone())
    }
}

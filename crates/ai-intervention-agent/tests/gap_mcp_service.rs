//! Mirrors of the cases of `tests/test_server_functions.py` that the service manager answers and
//! that `service_manager.rs`, `service_client.rs` and the vectors `service_client` and
//! `service_spawn` do not show.
//!
//! The Python tests patch the clock, the sockets and the process objects. Here a port is a real
//! port, and a process is a stand-in that the test can make slow to let go of its port, unable
//! to be signalled or deaf to the signals. The stand-ins wrap the fake spawner of
//! `service_support`, so the Web UI behind them is real and the manager sees a process whose
//! state the test decides.
//!
//! Every test captures the lines of the manager from its first line, also when it does not read
//! them. `tracing` decides once whether a call site is on, by the subscriber of the thread that
//! reaches the site first. A test thread without a subscriber would switch a site off for the
//! tests that read its lines.
//!
//! `api/gap-mcp.md` lists where the other cases of the file are locked.

mod gap_mcp_support;
mod service_support;

use std::ffi::OsString;
use std::io;
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
use std::time::{Duration, Instant};

use ai_intervention_agent::clock::SystemClock;
use ai_intervention_agent::config::{Config, ConfigHandle};
use ai_intervention_agent::mcp::channels::RegistersChannels;
use ai_intervention_agent::mcp::notifier::ManagerNotifier;
use ai_intervention_agent::mcp::settings::WebUiSettings;
use ai_intervention_agent::mcp::web_client::WebClient;
use ai_intervention_agent::mcp::webui::{EnvLookup, WebUiProvider};
use ai_intervention_agent::service::client::{Checks, is_web_service_running};
use ai_intervention_agent::service::keeper::{LeaseKeeper, TokenSource};
use ai_intervention_agent::service::manager::{ManagedWebUi, Parts, Timing};
use ai_intervention_agent::service::spawn::{
    ChildProcess, Launch, Spawner, WebUiCommand, is_port_available,
};
use ai_intervention_agent::service::version::{HealthNotes, own_version};
use gap_mcp_support::{FakeUi, Reply};
use serde_json::{Value, json};
use service_support::world::{FakeSpawner, Script, Web, free_port};
use service_support::{MANAGER, capture_lines, taken, target_at};

/// The time that one connection attempt may take. A refused connection ends at once, so a long
/// time costs nothing. A short one failed on a machine that was busy with other builds.
const PATIENT: Duration = Duration::from_secs(5);

// ---------------------------------------------------------------------------------------------
// The stand-ins and a manager that uses them
// ---------------------------------------------------------------------------------------------

/// What a stand-in does with a signal.
#[derive(Clone, Copy)]
enum Signal {
    /// The process gets it.
    Delivered,
    /// The system refuses it, as it does for the process of another user.
    Refused,
    /// The call works and nothing happens, as for a process that does not react.
    Ignored,
}

/// What the test sets and reads on a stand-in after the manager took it.
#[derive(Default)]
struct Switches {
    terminated: AtomicUsize,
    killed: AtomicUsize,
    poll_fails: AtomicBool,
}

impl Switches {
    /// The requests to end and the kills that the process got.
    fn signals(&self) -> (usize, usize) {
        (
            self.terminated.load(Ordering::SeqCst),
            self.killed.load(Ordering::SeqCst),
        )
    }
}

/// A process that counts the signals it is sent and answers them as the test says.
struct Probe {
    inner: Box<dyn ChildProcess>,
    switches: Arc<Switches>,
    on_terminate: Signal,
    on_kill: Signal,
}

impl Probe {
    fn answer(signal: Signal, deliver: impl FnOnce() -> io::Result<()>) -> io::Result<()> {
        match signal {
            Signal::Delivered => deliver(),
            Signal::Refused => Err(io::Error::from(io::ErrorKind::PermissionDenied)),
            Signal::Ignored => Ok(()),
        }
    }
}

impl ChildProcess for Probe {
    fn id(&self) -> u32 {
        self.inner.id()
    }

    fn poll(&mut self) -> io::Result<Option<i32>> {
        if self.switches.poll_fails.load(Ordering::SeqCst) {
            return Err(io::Error::other("gone"));
        }
        self.inner.poll()
    }

    fn terminate(&mut self) -> io::Result<()> {
        self.switches.terminated.fetch_add(1, Ordering::SeqCst);
        Self::answer(self.on_terminate, || self.inner.terminate())
    }

    fn kill(&mut self) -> io::Result<()> {
        self.switches.killed.fetch_add(1, Ordering::SeqCst);
        Self::answer(self.on_kill, || self.inner.kill())
    }
}

/// A process that holds its port for a while after it was asked to end, as a Web UI that closes
/// slowly does.
struct Lingering {
    inner: Box<dyn ChildProcess>,
    port: u16,
    hold: Duration,
}

impl ChildProcess for Lingering {
    fn id(&self) -> u32 {
        self.inner.id()
    }

    fn poll(&mut self) -> io::Result<Option<i32>> {
        self.inner.poll()
    }

    fn terminate(&mut self) -> io::Result<()> {
        self.inner.terminate()?;
        let listener = std::net::TcpListener::bind(("127.0.0.1", self.port))?;
        let hold = self.hold;
        std::thread::spawn(move || {
            std::thread::sleep(hold);
            drop(listener);
        });
        Ok(())
    }

    fn kill(&mut self) -> io::Result<()> {
        self.inner.kill()
    }
}

/// The fake spawner, with every process that it starts put into a stand-in.
struct Wrapping<F> {
    inner: Arc<FakeSpawner>,
    wrap: F,
}

impl<F> Spawner for Wrapping<F>
where
    F: Fn(Box<dyn ChildProcess>) -> Box<dyn ChildProcess> + Send + Sync,
{
    fn spawn(&self, launch: Launch) -> io::Result<Box<dyn ChildProcess>> {
        Ok((self.wrap)(self.inner.spawn(launch)?))
    }
}

fn timing() -> Timing {
    Timing::default().divided_by(10)
}

fn manager_with(
    dir: &Path,
    port: u16,
    spawner: Arc<dyn Spawner>,
) -> (ManagedWebUi, Arc<ConfigHandle>) {
    let mut config = Config::default();
    config.web_ui.port = i64::from(port);
    config.network_security.bind_interface = "127.0.0.1".to_owned();
    let handle = Arc::new(ConfigHandle::new(config));
    let env: EnvLookup = Arc::new(|_| None);
    let token: TokenSource = Arc::new(String::new);
    let manager = ManagedWebUi::new(Parts {
        config: Arc::clone(&handle),
        env,
        http: WebClient::new().expect("client"),
        lease: LeaseKeeper::with_options(token, Duration::from_millis(50), None).expect("keeper"),
        command: WebUiCommand {
            program: PathBuf::from("/fake/ai-intervention-agent"),
            leading: vec![OsString::from("web")],
        },
        spawner,
        clock: Arc::new(SystemClock::new()),
        timing: timing(),
        data_dir: dir.to_path_buf(),
        config_file: Some(dir.join("config.toml")),
    });
    (manager, handle)
}

fn manager_in(dir: &Path, port: u16, spawner: Arc<dyn Spawner>) -> ManagedWebUi {
    manager_with(dir, port, spawner).0
}

fn name_of(port: u16) -> String {
    ManagedWebUi::service_name("127.0.0.1", i64::from(port))
}

fn can_bind(port: u16) -> bool {
    std::net::TcpListener::bind(("127.0.0.1", port)).is_ok()
}

async fn wait_until(mut done: impl FnMut() -> bool) {
    for _ in 0..300 {
        if done() {
            return;
        }
        tokio::time::sleep(Duration::from_millis(10)).await;
    }
    panic!("the condition did not come true in three seconds");
}

/// The lines of one level, from the capture of `taken`.
fn texts(lines: &Value, level: &str) -> Vec<String> {
    lines
        .as_array()
        .expect("lines")
        .iter()
        .filter(|line| line[0] == level)
        .map(|line| line[1].as_str().expect("text").to_owned())
        .collect()
}

fn said(lines: &Value, level: &str, text: &str) -> bool {
    texts(lines, level).iter().any(|line| line == text)
}

/// A manager that started a Web UI, and the stand-in that its process is.
struct Started {
    _dir: tempfile::TempDir,
    manager: ManagedWebUi,
    web: Arc<Web>,
    switches: Arc<Switches>,
    name: String,
}

/// Start a Web UI through a manager whose process answers the two signals as given. The Web UI
/// does not end by itself when its last lease goes, so only a signal or the test ends it.
async fn started(on_terminate: Signal, on_kill: Signal) -> Started {
    let port = free_port();
    let switches = Arc::new(Switches::default());
    let fake = FakeSpawner::new(Script::Serve {
        version: Some(own_version().to_owned()),
        exit_when_unused: false,
    });
    let spawner = Arc::new(Wrapping {
        inner: Arc::clone(&fake),
        wrap: {
            let switches = Arc::clone(&switches);
            move |child| {
                Box::new(Probe {
                    inner: child,
                    switches: Arc::clone(&switches),
                    on_terminate,
                    on_kill,
                }) as Box<dyn ChildProcess>
            }
        },
    });
    let dir = tempfile::tempdir().expect("temp dir");
    let manager = manager_in(dir.path(), port, spawner);
    manager.ensure_running().await.expect("a web ui");
    let web = Arc::clone(&fake.webs()[0]);
    Started {
        _dir: dir,
        manager,
        web,
        switches,
        name: name_of(port),
    }
}

// ---------------------------------------------------------------------------------------------
// The port checks
// ---------------------------------------------------------------------------------------------

/// Root may bind any port. Windows has no such user, and a user binds port 80 there, so the case
/// returns early on it anyway.
fn is_root() -> bool {
    #[cfg(unix)]
    {
        rustix::process::geteuid().is_root()
    }
    #[cfg(not(unix))]
    {
        false
    }
}

#[tokio::test]
async fn a_privileged_port_is_not_available_to_a_user() {
    // TestIsPortAvailable::test_returns_false_for_privileged_port_when_unprivileged. Python skips
    // the case for root, and so does this. The vector `service_spawn` holds the other three
    // cases of the class: a free port, a held one and an address that is not on this computer.
    let (_lines, _guard) = capture_lines(&[MANAGER]);
    // Root may bind the port. So may any user on a system that lowers `ip_unprivileged_port_start`,
    // which a container does by default. The case is about a refusal, so it needs one.
    if is_root() || std::net::TcpListener::bind(("127.0.0.1", 80)).is_ok() {
        return;
    }
    assert!(!is_port_available("127.0.0.1", 80).await);
}

#[tokio::test]
async fn a_name_that_does_not_resolve_is_not_running() {
    // TestIsWebServiceRunning::test_dns_failure and TestIsWebServiceRunningDeep::
    // test_unexpected_exception_returns_false. A name of more than 253 characters is refused by
    // every resolver before it asks a server. A name such as `x.invalid` would not do: a proxy
    // that makes up an address for each name, as the fake-IP mode of some tools does, answers
    // for it and accepts the connection.
    let (_lines, _guard) = capture_lines(&[MANAGER]);
    let label = "a".repeat(60);
    let name = [label.as_str(); 5].join(".");
    assert!(name.len() > 253);
    assert!(!is_web_service_running(&name, 8080, PATIENT).await);
}

#[tokio::test]
async fn an_address_that_refuses_is_followed_by_the_next_one() {
    // TestIsWebServiceRunning::test_socket_oserror_fallback. Python makes the first address of
    // `localhost` fail and the second answer. Here a listener sits on the last address that the
    // name gives, so every address before it refuses. A computer whose `localhost` is one
    // address cannot show the case.
    let (_lines, _guard) = capture_lines(&[MANAGER]);
    let probe = std::net::TcpListener::bind("127.0.0.1:0").expect("bind");
    let port = probe.local_addr().expect("address").port();
    drop(probe);
    let addresses: Vec<_> = tokio::net::lookup_host(("localhost", port))
        .await
        .expect("localhost resolves")
        .collect();
    if addresses.len() < 2 {
        return;
    }
    let Ok(listener) = std::net::TcpListener::bind(addresses[addresses.len() - 1]) else {
        return;
    };
    assert!(is_web_service_running("localhost", i64::from(port), PATIENT).await);
    drop(listener);
}

#[tokio::test]
async fn a_health_request_that_breaks_is_not_healthy() {
    // TestHealthCheckService::test_request_exception and TestHealthCheckServiceDeep::
    // test_unexpected_exception. The port listens, and the answer to the health request breaks
    // off in its body.
    let (_lines, _guard) = capture_lines(&[MANAGER]);
    let ui = FakeUi::start().await;
    ui.answer("GET", "/api/health", Reply::Broken);
    let http = WebClient::new().expect("client");
    let notes = HealthNotes::new();
    let checks = Checks {
        http: &http,
        notes: &notes,
        own_version: "1.9.2",
    };
    assert!(!checks.health_check_service(&target_at(ui.port)).await);
    assert_eq!(ui.hits("GET", "/api/health"), 1);
}

// ---------------------------------------------------------------------------------------------
// The processes that the manager keeps
// ---------------------------------------------------------------------------------------------

#[tokio::test]
async fn a_started_process_is_listed_until_it_ends() {
    // TestServiceManager: test_register_and_get_process, test_get_status,
    // test_is_process_running_true, test_is_process_running_false_exited,
    // test_is_process_running_not_registered and test_terminate_already_exited. Python also
    // reads the registry by `get_process`, which Rust keeps private.
    let (_lines, _guard) = capture_lines(&[MANAGER]);
    let one = started(Signal::Delivered, Signal::Delivered).await;
    let listed = one.manager.status().await;
    assert_eq!(listed.len(), 1);
    assert_eq!(listed[0].name, one.name);
    assert_eq!(listed[0].pid, 40_000);
    assert!(listed[0].running);
    assert_eq!(listed[0].host, "127.0.0.1");
    assert_eq!(listed[0].port, i64::from(one.web.port));
    assert!(one.manager.is_process_running(&one.name).await);
    assert!(!one.manager.is_process_running("ghost").await);

    one.web.stop(0);
    wait_until(|| one.web.exited().is_some()).await;
    assert!(!one.manager.is_process_running(&one.name).await);
    assert!(!one.manager.status().await[0].running);

    // A process that ended is dropped from the registry without a signal.
    assert!(one.manager.terminate_process(&one.name).await);
    assert_eq!(one.switches.signals(), (0, 0));
    assert!(one.manager.status().await.is_empty());
}

#[tokio::test]
async fn a_process_that_cannot_be_polled_is_not_running_and_is_not_signalled() {
    // TestServiceManager::test_is_process_running_poll_exception and TestServiceManagerDeep::
    // test_terminate_process_outer_exception.
    let (_lines, _guard) = capture_lines(&[MANAGER]);
    let one = started(Signal::Delivered, Signal::Delivered).await;
    one.switches.poll_fails.store(true, Ordering::SeqCst);

    assert!(!one.manager.is_process_running(&one.name).await);
    assert!(!one.manager.terminate_process(&one.name).await);

    assert_eq!(one.switches.signals(), (0, 0));
    assert!(one.manager.status().await.is_empty());
    one.web.stop(0);
}

#[tokio::test]
async fn a_running_process_is_asked_once_to_end_and_is_not_killed() {
    // TestServiceManager::test_terminate_graceful.
    let (_lines, _guard) = capture_lines(&[MANAGER]);
    let one = started(Signal::Delivered, Signal::Delivered).await;

    assert!(one.manager.terminate_process(&one.name).await);

    assert_eq!(one.switches.signals(), (1, 0));
    assert_eq!(one.web.exited(), Some(-15));
    assert!(one.manager.status().await.is_empty());
}

#[tokio::test]
async fn a_refused_request_to_end_is_followed_by_a_kill() {
    // TestServiceManager::test_graceful_shutdown_exception. Python makes `terminate` raise, the
    // stop goes on to `kill`, and the process is gone.
    let (_lines, _guard) = capture_lines(&[MANAGER]);
    let one = started(Signal::Refused, Signal::Delivered).await;

    assert!(one.manager.terminate_process(&one.name).await);

    assert_eq!(one.switches.signals(), (1, 1));
    assert_eq!(one.web.exited(), Some(-9));
}

#[tokio::test]
async fn a_process_that_cannot_be_signalled_fails_the_stop_and_is_forgotten() {
    // TestServiceManager::test_force_shutdown_exception. Neither signal can be sent. The
    // registry does not keep the process for another try.
    let (_lines, _guard) = capture_lines(&[MANAGER]);
    let one = started(Signal::Refused, Signal::Refused).await;

    assert!(!one.manager.terminate_process(&one.name).await);

    assert_eq!(one.switches.signals(), (1, 1));
    assert!(one.manager.status().await.is_empty());
    one.web.stop(0);
}

#[tokio::test]
async fn a_process_that_ignores_both_signals_fails_the_stop_when_the_waits_are_over() {
    // TestServiceManager::test_graceful_shutdown_timeout and test_force_shutdown_timeout. The
    // process gets the request and the kill and is still there after each wait.
    let (lines, _guard) = capture_lines(&[MANAGER]);
    let one = started(Signal::Ignored, Signal::Ignored).await;
    taken(&lines);

    let begun = Instant::now();
    assert!(!one.manager.terminate_process(&one.name).await);

    assert!(begun.elapsed() >= timing().exit_grace + timing().kill_grace);
    assert_eq!(one.switches.signals(), (1, 1));
    let seen = taken(&lines);
    assert!(
        said(&seen, "warning", &format!("服务进程 {} 关闭超时", one.name)),
        "{seen}"
    );
    assert!(
        said(
            &seen,
            "error",
            &format!("强制终止进程 {} 仍然超时", one.name)
        ),
        "{seen}"
    );
    one.web.stop(0);
}

#[tokio::test]
async fn cleanup_stops_every_process_and_names_the_one_it_could_not_stop() {
    // TestServiceManager::test_cleanup_all_with_processes and TestServiceManagerDeep::
    // test_cleanup_all_with_errors_and_remaining and test_cleanup_all_terminate_exception. Two
    // processes are registered. The first can be stopped and the second cannot. The cleanup
    // goes on after the failure, reports it, and leaves nothing in the registry. Python's
    // "remaining" block cannot be reached from outside in either language, because
    // `terminate_process` always unregisters the process.
    let (lines, _guard) = capture_lines(&[MANAGER]);
    let (first_port, second_port) = (free_port(), free_port());
    let fake = FakeSpawner::new(Script::Serve {
        version: Some(own_version().to_owned()),
        exit_when_unused: false,
    });
    let starts = Arc::new(AtomicUsize::new(0));
    let spawner = Arc::new(Wrapping {
        inner: Arc::clone(&fake),
        wrap: move |child| {
            let second = starts.fetch_add(1, Ordering::SeqCst) == 1;
            let signal = if second {
                Signal::Refused
            } else {
                Signal::Delivered
            };
            Box::new(Probe {
                inner: child,
                switches: Arc::default(),
                on_terminate: signal,
                on_kill: signal,
            }) as Box<dyn ChildProcess>
        },
    });
    let dir = tempfile::tempdir().expect("temp dir");
    let (manager, handle) = manager_with(dir.path(), first_port, spawner);
    manager.ensure_running().await.expect("the first web ui");
    let mut moved = (*handle.snapshot()).clone();
    moved.web_ui.port = i64::from(second_port);
    handle.replace(moved);
    manager.ensure_running().await.expect("the second web ui");
    assert_eq!(manager.status().await.len(), 2);
    taken(&lines);

    manager.cleanup_all(None).await;

    assert!(manager.status().await.is_empty());
    let webs = fake.webs();
    assert_eq!(webs[0].exited(), Some(-15));
    assert!(webs[1].exited().is_none());
    let seen = taken(&lines);
    assert!(said(&seen, "info", "开始清理所有服务进程..."), "{seen}");
    assert!(
        said(
            &seen,
            "warning",
            &format!("  - 进程 {} 清理失败", name_of(second_port))
        ),
        "{seen}"
    );
    assert!(
        said(&seen, "warning", "服务进程清理完成，但有 1 个错误:"),
        "{seen}"
    );
    webs[1].stop(0);
}

#[tokio::test]
async fn a_registered_process_that_runs_is_used_when_no_web_ui_answers() {
    // TestStartWebService::test_already_running_via_process_manager. The process of this
    // manager never listens. A Web UI of another MCP process comes up while it waits, so the
    // start succeeds and the process stays registered and alive. When that Web UI is gone, the
    // next call finds no answer and does not start a second process, because the first still
    // runs.
    let (lines, _guard) = capture_lines(&[MANAGER]);
    let port = free_port();
    let fake = FakeSpawner::new(Script::Hang { term_ends_it: true });
    let dir = tempfile::tempdir().expect("temp dir");
    let manager = manager_in(dir.path(), port, Arc::clone(&fake) as Arc<dyn Spawner>);

    let (first, other) = tokio::join!(manager.ensure_running(), async {
        wait_until(|| !fake.launched().is_empty()).await;
        Web::start(port, Some(own_version()), false).expect("a web ui of another process")
    });
    first.expect("the web ui of the other process is used");
    assert!(manager.is_process_running(&name_of(port)).await);
    other.stop(0);
    wait_until(|| other.exited().is_some()).await;
    taken(&lines);

    manager
        .ensure_running()
        .await
        .expect("the process that runs counts as the web ui");

    assert_eq!(fake.launched().len(), 1);
    let seen = taken(&lines);
    assert!(
        said(
            &seen,
            "info",
            &format!("Web 服务已在运行: http://127.0.0.1:{port}")
        ),
        "{seen}"
    );
    assert!(manager.terminate_process(&name_of(port)).await);
}

// ---------------------------------------------------------------------------------------------
// A start that fails
// ---------------------------------------------------------------------------------------------

#[tokio::test]
async fn a_start_that_timed_out_waits_for_the_port_to_be_let_go() {
    // TestServiceManagerDeep::test_wait_for_port_release_eventually, and
    // TestStartWebService::test_health_check_timeout_raises, which waits for the release once.
    // The process holds its port for 400 ms after it was asked to end. The call returns after
    // that, and the port is free when it does.
    let (_lines, _guard) = capture_lines(&[MANAGER]);
    let port = free_port();
    let spawner = Arc::new(Wrapping {
        inner: FakeSpawner::new(Script::Hang { term_ends_it: true }),
        wrap: move |child| {
            Box::new(Lingering {
                inner: child,
                port,
                hold: Duration::from_millis(400),
            }) as Box<dyn ChildProcess>
        },
    });
    let dir = tempfile::tempdir().expect("temp dir");
    let manager = manager_in(dir.path(), port, spawner);

    let begun = Instant::now();
    let error = manager.ensure_running().await.expect_err("a timeout");

    assert!(
        error.message.starts_with("Web 服务启动超时"),
        "{}",
        error.message
    );
    assert!(begun.elapsed() >= timing().start_wait + Duration::from_millis(300));
    assert!(can_bind(port), "the call returned while the port was held");
}

#[tokio::test]
async fn a_port_that_is_never_let_go_is_waited_for_only_so_long() {
    // TestServiceManagerDeep::test_wait_for_port_release_timeout. The process holds its port for
    // much longer than the manager waits. The manager gives up and the call returns while the
    // port is still held.
    let (_lines, _guard) = capture_lines(&[MANAGER]);
    let port = free_port();
    let spawner = Arc::new(Wrapping {
        inner: FakeSpawner::new(Script::Hang { term_ends_it: true }),
        wrap: move |child| {
            Box::new(Lingering {
                inner: child,
                port,
                hold: Duration::from_secs(30),
            }) as Box<dyn ChildProcess>
        },
    });
    let dir = tempfile::tempdir().expect("temp dir");
    let manager = manager_in(dir.path(), port, spawner);
    let limit = timing().port_release_wait;

    let begun = Instant::now();
    let error = manager.ensure_running().await.expect_err("a timeout");

    assert!(
        error.message.starts_with("Web 服务启动超时"),
        "{}",
        error.message
    );
    let took = begun.elapsed();
    assert!(took >= timing().start_wait + limit.mul_f64(0.8), "{took:?}");
    assert!(
        took < timing().start_wait + limit + Duration::from_secs(3),
        "{took:?}"
    );
    assert!(!can_bind(port), "the port was let go after all");
}

#[tokio::test]
async fn a_process_that_cannot_be_stopped_does_not_change_the_timeout() {
    // TestStartWebService::test_health_check_timeout_cleanup_failure. Python makes
    // `terminate_process` raise. The error that goes up is still the timeout, and the failure of
    // the cleanup is only logged. Here the system refuses both signals.
    let (_lines, _guard) = capture_lines(&[MANAGER]);
    let port = free_port();
    let spawner = Arc::new(Wrapping {
        inner: FakeSpawner::new(Script::Hang { term_ends_it: true }),
        wrap: |child| {
            Box::new(Probe {
                inner: child,
                switches: Arc::default(),
                on_terminate: Signal::Refused,
                on_kill: Signal::Refused,
            }) as Box<dyn ChildProcess>
        },
    });
    let dir = tempfile::tempdir().expect("temp dir");
    let manager = manager_in(dir.path(), port, spawner);

    let error = manager.ensure_running().await.expect_err("a timeout");

    assert_eq!(
        error.message,
        format!("Web 服务启动超时 (1.5秒)，请检查端口 {port} 是否被占用")
    );
}

#[tokio::test]
async fn a_health_check_that_breaks_leads_to_a_start() {
    // TestEnsureWebUIRunningExtended::test_health_fail_starts_service. Python makes the health
    // request of `ensure_web_ui_running` fail and checks that `start_web_service` is called.
    // Here the port listens and breaks off the health answer, so nothing counts as a Web UI.
    // The start runs, finds the port taken by a program that is not this service, and says so.
    let (lines, _guard) = capture_lines(&[MANAGER]);
    let ui = FakeUi::start().await;
    ui.answer("GET", "/api/health", Reply::Broken);
    let spawner = FakeSpawner::new(Script::Exit(1));
    let dir = tempfile::tempdir().expect("temp dir");
    let manager = manager_in(
        dir.path(),
        ui.port,
        Arc::clone(&spawner) as Arc<dyn Spawner>,
    );

    let error = manager.ensure_running().await.expect_err("port in use");

    assert!(
        error.message.starts_with(&format!(
            "端口 127.0.0.1:{} 已被占用（health-check 未识别为本服务）。",
            ui.port
        )),
        "{}",
        error.message
    );
    assert!(spawner.launched().is_empty());
    let seen = taken(&lines);
    assert!(
        texts(&seen, "debug")
            .iter()
            .any(|line| line.starts_with("Web UI 健康检查失败，将尝试启动: ")),
        "{seen}"
    );
    assert!(said(&seen, "info", "Web UI 未运行，正在启动..."), "{seen}");
}

/// The names of the channels that a notifier holds.
fn providers(notifier: &ManagerNotifier) -> Vec<String> {
    notifier.manager().get_status()["providers"]
        .as_array()
        .map(|list| {
            list.iter()
                .filter_map(|name| name.as_str().map(str::to_owned))
                .collect()
        })
        .unwrap_or_default()
}

fn notifier_of(handle: &Arc<ConfigHandle>) -> Arc<ManagerNotifier> {
    Arc::new(ManagerNotifier::for_process(
        handle,
        Arc::new(SystemClock::new()),
        tokio::runtime::Handle::current(),
    ))
}

#[tokio::test]
async fn a_process_that_started_a_web_ui_has_the_channels_and_one_that_attached_has_none() {
    // TestStartWebService::test_notification_init_success. Python registers the channels in
    // `_start_web_service_locked`, so a process that only found a Web UI of another process
    // keeps the Bark channel and nothing else. Rust registers them in `RegistersChannels`,
    // which reads the processes that the manager keeps. `channels.rs` has the same cases with a
    // scripted provider. This one runs them through the manager.
    let (_lines, _guard) = capture_lines(&[MANAGER]);
    let port = free_port();
    let fake = FakeSpawner::new(Script::Serve {
        version: Some(own_version().to_owned()),
        exit_when_unused: false,
    });
    let dir = tempfile::tempdir().expect("temp dir");
    let (manager, handle) = manager_with(dir.path(), port, Arc::clone(&fake) as Arc<dyn Spawner>);
    let notifier = notifier_of(&handle);
    let starter = RegistersChannels::new(manager, Arc::clone(&notifier));
    assert!(providers(&notifier).is_empty());

    starter.ensure_running().await.expect("a web ui");

    let names = providers(&notifier);
    assert!(names.contains(&"web".to_owned()), "{names:?}");
    assert!(names.contains(&"sound".to_owned()), "{names:?}");

    let other_dir = tempfile::tempdir().expect("temp dir");
    let (second, second_handle) = manager_with(
        other_dir.path(),
        port,
        FakeSpawner::new(Script::Exit(1)) as Arc<dyn Spawner>,
    );
    let second_notifier = notifier_of(&second_handle);
    let attacher = RegistersChannels::new(second, Arc::clone(&second_notifier));

    attacher.ensure_running().await.expect("the web ui is used");

    assert_eq!(fake.launched().len(), 1);
    assert!(providers(&second_notifier).is_empty());
    fake.webs()[0].stop(0);
}

#[tokio::test]
async fn the_end_of_a_run_closes_the_channels_and_a_second_end_does_nothing() {
    // TestServiceManagerDeep::test_cleanup_all_shutdown_notification_manager and
    // test_cleanup_all_shutdown_notification_manager_failure. Python's `cleanup_all` shuts the
    // notification manager down, and a `shutdown` that raises does not stop the cleanup. Rust
    // does it once at the end of the server, in `mcp/server.rs`, with `ManagerNotifier::shutdown`
    // (`api/mcp-notifier.md`). That call returns nothing, so it cannot raise. The nearest case
    // is a second end, which must leave the closed manager alone.
    let (_lines, _guard) = capture_lines(&[MANAGER]);
    let handle = Arc::new(ConfigHandle::new(Config::default()));
    let notifier = notifier_of(&handle);
    notifier.register_channels();
    assert!(!providers(&notifier).is_empty());

    notifier.shutdown().await;
    assert!(providers(&notifier).is_empty());

    notifier.shutdown().await;
    assert!(providers(&notifier).is_empty());
}

// ---------------------------------------------------------------------------------------------
// The settings that the manager reads at each call
// ---------------------------------------------------------------------------------------------

#[tokio::test]
async fn a_change_of_the_configuration_is_seen_by_the_next_call() {
    // TestInvalidateRuntimeCaches::test_clears_config_cache, and the part of
    // TestGetWebUIConfig::test_cache_hit that matters. Python kept the settings for ten seconds
    // and cleared them when the file changed. Rust reads the snapshot at each call, so the next
    // call has the new port and there is nothing to clear.
    let (_lines, _guard) = capture_lines(&[MANAGER]);
    let (first, second) = (free_port(), free_port());
    let dir = tempfile::tempdir().expect("temp dir");
    let (manager, handle) = manager_with(dir.path(), first, FakeSpawner::new(Script::Exit(1)));
    assert_eq!(manager.target().expect("a target").port, i64::from(first));

    let mut changed = (*handle.snapshot()).clone();
    changed.web_ui.port = i64::from(second);
    handle.replace(changed);

    assert_eq!(manager.target().expect("a target").port, i64::from(second));
}

#[test]
fn trusted_hosts_that_are_not_a_list_are_empty() {
    // TestGetWebUIConfig::test_trusted_hosts_non_list_falls_back_to_empty. Python reads the raw
    // section and takes a string for no list. The typed configuration of Rust cannot hold a
    // string there: the rule of `trusted_hosts` in `config/sections.rs` gives a value that is
    // not a list the default, which is the empty list. The handle applies that rule to an update.
    let (_lines, _guard) = capture_lines(&[MANAGER]);
    let handle = ConfigHandle::new(Config::default());
    let keep = json!({"trusted_hosts": ["ai.local"]});
    handle
        .update("network_security", keep.as_object().expect("an object"))
        .expect("a list is taken");
    let (settings, _) = WebUiSettings::from_config(&handle.snapshot(), &|_| None).expect("ok");
    assert_eq!(settings.trusted_hosts, ["ai.local"]);

    let wrong = json!({"trusted_hosts": "not-a-list"});
    handle
        .update("network_security", wrong.as_object().expect("an object"))
        .expect("a string is read as the default");
    let (settings, _) = WebUiSettings::from_config(&handle.snapshot(), &|_| None).expect("ok");
    assert!(settings.trusted_hosts.is_empty());
}

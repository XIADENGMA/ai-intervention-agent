//! Mirrors of the cases of `tests/test_server_functions.py` that the service manager answers and
//! that `service_manager.rs` and `service_client.rs` do not show.
//!
//! The Python tests patch the clock, the sockets and the process objects. Here a port is a real
//! port, and a process is a stand-in that the test can make slow to let go of its port or unable
//! to end. The stand-ins wrap the fake spawner of `service_support`.
//!
//! The rest of the service manager cases of that file are locked elsewhere. `api/gap-mcp.md` lists
//! where.

mod gap_mcp_support;
mod service_support;

use std::ffi::OsString;
use std::io;
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::time::{Duration, Instant};

use ai_intervention_agent::clock::SystemClock;
use ai_intervention_agent::config::{Config, ConfigHandle};
use ai_intervention_agent::mcp::web_client::WebClient;
use ai_intervention_agent::mcp::webui::{EnvLookup, WebUiProvider};
use ai_intervention_agent::service::client::{Checks, is_web_service_running};
use ai_intervention_agent::service::keeper::{LeaseKeeper, TokenSource};
use ai_intervention_agent::service::manager::{ManagedWebUi, Parts, Timing};
use ai_intervention_agent::service::spawn::{
    ChildProcess, Launch, Spawner, WebUiCommand, is_port_available,
};
use ai_intervention_agent::service::version::HealthNotes;
use gap_mcp_support::{FakeUi, Reply};
use service_support::target_at;
use service_support::world::{FakeSpawner, Script, free_port};

// ---------------------------------------------------------------------------------------------
// The port checks
// ---------------------------------------------------------------------------------------------

const SHORT: Duration = Duration::from_millis(500);

#[tokio::test]
async fn a_privileged_port_is_not_available_to_a_user() {
    // TestIsPortAvailable::test_returns_false_for_privileged_port_when_unprivileged. Python
    // skips the case for root, and so does this.
    if unsafe { libc::geteuid() } == 0 {
        return;
    }
    assert!(!is_port_available("127.0.0.1", 80).await);
}

#[tokio::test]
async fn an_address_that_is_not_on_this_computer_is_not_available() {
    // TestIsPortAvailable::test_returns_false_for_invalid_host. 192.0.2.0/24 is documentation
    // space, so no interface has the address and the bind fails.
    assert!(!is_port_available("192.0.2.1", 12345).await);
}

#[tokio::test]
async fn a_name_that_does_not_resolve_is_not_running() {
    // TestIsWebServiceRunning::test_dns_failure. `.invalid` is reserved to never resolve. A
    // resolver that answers anyway gives an address that nobody listens on.
    assert!(!is_web_service_running("bad.host.invalid", 8080, SHORT).await);
}

#[tokio::test]
async fn a_health_request_that_breaks_is_not_healthy() {
    // TestHealthCheckService::test_request_exception. The port listens, and the answer to the
    // health request breaks off in its body.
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
// A start that fails, and a process that does not end as it should
// ---------------------------------------------------------------------------------------------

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

/// A process that the system does not let the manager signal.
struct Unstoppable(Box<dyn ChildProcess>);

impl ChildProcess for Unstoppable {
    fn id(&self) -> u32 {
        self.0.id()
    }

    fn poll(&mut self) -> io::Result<Option<i32>> {
        self.0.poll()
    }

    fn terminate(&mut self) -> io::Result<()> {
        Err(io::Error::from(io::ErrorKind::PermissionDenied))
    }

    fn kill(&mut self) -> io::Result<()> {
        Err(io::Error::from(io::ErrorKind::PermissionDenied))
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

fn manager_in(dir: &Path, port: u16, spawner: Arc<dyn Spawner>) -> ManagedWebUi {
    let mut config = Config::default();
    config.web_ui.port = i64::from(port);
    config.network_security.bind_interface = "127.0.0.1".to_owned();
    let env: EnvLookup = Arc::new(|_| None);
    let token: TokenSource = Arc::new(String::new);
    ManagedWebUi::new(Parts {
        config: Arc::new(ConfigHandle::new(config)),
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
    })
}

/// How long a Web UI that never answers is given before the start is given up.
fn start_wait() -> Duration {
    timing().start_wait
}

fn can_bind(port: u16) -> bool {
    std::net::TcpListener::bind(("127.0.0.1", port)).is_ok()
}

#[tokio::test]
async fn a_start_that_timed_out_waits_for_the_port_to_be_let_go() {
    // TestServiceManagerDeep::test_wait_for_port_release_eventually, and
    // TestStartWebService::test_health_check_timeout_raises, which waits for the release once.
    // The process holds its port for 400 ms after it was asked to end. The call returns after
    // that, and the port is free when it does.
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

    let started = Instant::now();
    let error = manager.ensure_running().await.expect_err("a timeout");

    assert!(error.message.starts_with("Web 服务启动超时"), "{}", error.message);
    assert!(started.elapsed() >= start_wait() + Duration::from_millis(300));
    assert!(can_bind(port), "the call returned while the port was held");
}

#[tokio::test]
async fn a_port_that_is_never_let_go_is_waited_for_only_so_long() {
    // TestServiceManagerDeep::test_wait_for_port_release_timeout. The process holds its port for
    // much longer than the manager waits. The manager gives up and the call returns while the
    // port is still held.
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

    let started = Instant::now();
    let error = manager.ensure_running().await.expect_err("a timeout");

    assert!(error.message.starts_with("Web 服务启动超时"), "{}", error.message);
    let took = started.elapsed();
    assert!(took >= start_wait() + limit.mul_f64(0.8), "{took:?}");
    assert!(took < start_wait() + limit + Duration::from_secs(3), "{took:?}");
    assert!(!can_bind(port), "the port was let go after all");
}

#[tokio::test]
async fn a_process_that_cannot_be_stopped_does_not_change_the_timeout() {
    // TestStartWebService::test_health_check_timeout_cleanup_failure. Python makes
    // `terminate_process` raise. The error that goes up is still the timeout, and the failure of
    // the cleanup is only logged. Here the system refuses both signals.
    let port = free_port();
    let spawner = Arc::new(Wrapping {
        inner: FakeSpawner::new(Script::Hang { term_ends_it: true }),
        wrap: |child| Box::new(Unstoppable(child)) as Box<dyn ChildProcess>,
    });
    let dir = tempfile::tempdir().expect("temp dir");
    let manager = manager_in(dir.path(), port, spawner);

    let error = manager.ensure_running().await.expect_err("a timeout");

    assert_eq!(
        error.message,
        format!("Web 服务启动超时 (1.5秒)，请检查端口 {port} 是否被占用")
    );
}

//! Calls that come at the same time start one Web UI, and a failed start lets the next one in. The
//! Python tests are `tests/test_web_ui_cold_start_race_r774.py` (6 cases).
//!
//! Python plays a computer with threads: a start takes 0.15 s, the Web UI listens 0.2 s after it,
//! and two port probes at once collide. [`Machine`] is that computer without the probe collision,
//! which has no twin: the probe here is a plain `bind`, and two binds of one port at once do not
//! fail each other. The calls run as tasks of a runtime with several threads, so that they
//! overlap while a start blocks.
//!
//! Each case runs twice. Without a configuration file there is no start lock beside it, so the
//! lock of the process alone has to hold the calls back. With one, the lock file holds them too.
//!
//! Where each case is locked:
//!
//! - `test_three_simultaneous_calls_spawn_one_web_ui_and_none_fails`:
//!   `three_simultaneous_calls_spawn_one_web_ui_and_none_fails`.
//! - `test_the_one_process_is_the_one_the_service_manager_tracks`:
//!   `the_one_process_is_the_one_the_manager_tracks`.
//! - `test_a_late_call_after_the_start_returns_without_spawning`:
//!   `a_late_call_after_the_start_returns_without_spawning`.
//! - `test_a_failed_spawn_does_not_block_the_next_call`:
//!   `a_failed_spawn_does_not_block_the_next_call`.
//! - `TestEntryPointsAreUnchanged` has no twin. The first case reads the name and the parameters
//!   of a Python function, and the second reads the source of `ensure_web_ui_running`. That
//!   `ensure_running` starts through `start_web_service` is shown by
//!   `starts_a_web_ui_when_none_runs` in `service_manager.rs`, which counts the launched
//!   process and its flags.

mod service_gap_support;
mod service_support;

use std::ffi::OsString;
use std::path::PathBuf;
use std::sync::Arc;
use std::time::Duration;

use ai_intervention_agent::clock::SystemClock;
use ai_intervention_agent::config::{Config, ConfigHandle};
use ai_intervention_agent::mcp::settings::WebUiSettings;
use ai_intervention_agent::mcp::web_client::{Target, WebClient};
use ai_intervention_agent::mcp::webui::{EnvLookup, target_for};
use ai_intervention_agent::service::error::{ErrorKind, ServiceError};
use ai_intervention_agent::service::keeper::{LeaseKeeper, TokenSource};
use ai_intervention_agent::service::manager::{ManagedWebUi, Parts, Timing};
use ai_intervention_agent::service::spawn::WebUiCommand;
use service_gap_support::machine::Machine;
use service_support::world::free_port;
use tempfile::TempDir;
use tokio::sync::Barrier;

/// How long a start takes, and how long after it the Web UI listens (`popen_delay` and
/// `bind_delay`).
const SPAWN: Duration = Duration::from_millis(150);
const BIND: Duration = Duration::from_millis(200);

/// One provider on the machine, and what a call needs.
struct Setup {
    _dir: TempDir,
    manager: Arc<ManagedWebUi>,
    machine: Arc<Machine>,
    settings: WebUiSettings,
    target: Target,
    port: u16,
}

fn setup(with_config_file: bool) -> Setup {
    let port = free_port();
    let machine = Machine::new(SPAWN, BIND);
    let dir = tempfile::tempdir().expect("temp dir");
    let mut config = Config::default();
    config.web_ui.port = i64::from(port);
    config.network_security.bind_interface = "127.0.0.1".to_owned();
    let (settings, _) = WebUiSettings::from_config(&config, &|_| None).expect("settings");
    let target = target_for(settings.clone(), "");
    let env: EnvLookup = Arc::new(|_| None);
    let token: TokenSource = Arc::new(String::new);
    let manager = Arc::new(ManagedWebUi::new(Parts {
        config: Arc::new(ConfigHandle::new(config)),
        env,
        http: WebClient::new().expect("client"),
        lease: LeaseKeeper::with_options(token, Duration::from_secs(3600), None).expect("keeper"),
        command: WebUiCommand {
            program: PathBuf::from("/fake/ai-intervention-agent"),
            leading: vec![OsString::from("web")],
        },
        spawner: Arc::clone(&machine) as Arc<_>,
        clock: Arc::new(SystemClock::new()),
        timing: Timing::default().divided_by(10),
        data_dir: dir.path().to_path_buf(),
        config_file: with_config_file.then(|| dir.path().join("config.toml")),
    }));
    Setup {
        _dir: dir,
        manager,
        machine,
        settings,
        target,
        port,
    }
}

impl Setup {
    /// A call of `start_web_service`.
    async fn call(&self) -> Result<(), ServiceError> {
        self.manager
            .start_web_service(&self.settings, &self.target)
            .await
    }

    /// `count` calls that begin together (`_run_together`).
    async fn together(&self, count: usize) -> Vec<Result<(), ServiceError>> {
        let barrier = Arc::new(Barrier::new(count));
        let calls: Vec<_> = (0..count)
            .map(|_| {
                let (manager, barrier) = (Arc::clone(&self.manager), Arc::clone(&barrier));
                let (settings, target) = (self.settings.clone(), self.target.clone());
                tokio::spawn(async move {
                    barrier.wait().await;
                    manager.start_web_service(&settings, &target).await
                })
            })
            .collect();
        // Python joins each thread for 30 s and then fails with "a
        // start_web_service call hung". Without a bound a deadlock would
        // stop the whole test run instead of failing this test.
        let mut results = Vec::new();
        for call in calls {
            let finished = tokio::time::timeout(Duration::from_secs(30), call)
                .await
                .expect("a start_web_service call hung");
            results.push(finished.expect("the call did not panic"));
        }
        results
    }
}

/// Run `case` without and with a configuration file.
async fn each_way<F, Fut>(case: F)
where
    F: Fn(Setup) -> Fut,
    Fut: std::future::Future<Output = ()>,
{
    for with_config_file in [false, true] {
        case(setup(with_config_file)).await;
    }
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn three_simultaneous_calls_spawn_one_web_ui_and_none_fails() {
    each_way(|world| async move {
        let results = world.together(3).await;

        let errors: Vec<_> = results
            .iter()
            .filter_map(|result| result.as_ref().err())
            .collect();
        assert!(
            errors.is_empty(),
            "concurrent cold start raised: {errors:?}"
        );
        assert_eq!(
            world.machine.spawns().len(),
            1,
            "expected one Web UI process"
        );
        world.machine.end_the_web_uis();
    })
    .await;
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn the_one_process_is_the_one_the_manager_tracks() {
    each_way(|world| async move {
        world.together(3).await;

        let status = world.manager.status().await;
        assert_eq!(status.len(), 1);
        assert_eq!(
            status[0].name,
            format!("web_ui_127.0.0.1_{}", world.port),
            "the name of the service"
        );
        // The first process that the machine made.
        assert_eq!(status[0].pid, 4242 + 1);
        world.machine.end_the_web_uis();
    })
    .await;
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn a_late_call_after_the_start_returns_without_spawning() {
    each_way(|world| async move {
        world.call().await.expect("the first start");
        assert_eq!(world.machine.spawns().len(), 1);

        world.call().await.expect("the late call");

        assert_eq!(world.machine.spawns().len(), 1);
        world.machine.end_the_web_uis();
    })
    .await;
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn a_failed_spawn_does_not_block_the_next_call() {
    each_way(|world| async move {
        // EACCES: `PermissionError("denied")` of the Python test.
        world.machine.fail_with(Some(13));
        let error = world.call().await.expect_err("the start was refused");
        assert_eq!(error.kind, ErrorKind::Unavailable);
        assert_eq!(error.code, "permission_denied");

        world.machine.fail_with(None);
        let retry = tokio::time::timeout(Duration::from_secs(10), world.call()).await;

        let outcome = retry.expect("the lock was still held after a failed start");
        assert!(outcome.is_ok(), "{outcome:?}");
        assert_eq!(world.machine.spawns().len(), 1);
        world.machine.end_the_web_uis();
    })
    .await;
}

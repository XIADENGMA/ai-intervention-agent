//! What the `service_gap_*` tests share: a stand-in for an older Web UI, and a provider that runs
//! against it with a fake spawner.
//!
//! Each test names the Python tests that it mirrors. A test makes the same assertion as its Python
//! twin, so the expected values are the ones that the Python test writes by hand.

// Every test crate compiles this file on its own and uses a part of it.
#![allow(dead_code)]

pub mod http;
pub mod hub;
pub mod machine;
pub mod old_web_ui;
pub mod program;
pub mod real_server;
pub mod real_web_ui;
pub mod sleepers;
pub mod stepped;
pub mod watched;

use std::ffi::OsString;
use std::path::PathBuf;
use std::sync::Arc;
use std::time::Duration;

use ai_intervention_agent::clock::SystemClock;
use ai_intervention_agent::config::{Config, ConfigHandle};
use ai_intervention_agent::mcp::settings::WebUiSettings;
use ai_intervention_agent::mcp::web_client::{Target, WebClient};
use ai_intervention_agent::mcp::webui::{EnvLookup, WebUiProvider, target_for};
use ai_intervention_agent::service::error::ServiceError;
use ai_intervention_agent::service::keeper::{LeaseKeeper, TokenSource};
use ai_intervention_agent::service::manager::{ManagedWebUi, Parts, Timing};
use ai_intervention_agent::service::spawn::{Spawner, WebUiCommand};
use serde_json::Value;
use tempfile::TempDir;
use tracing::subscriber::DefaultGuard;

use crate::service_support::world::{FakeSpawner, Script};
use crate::service_support::{Lines, MANAGER, capture_lines, locked, taken};

/// The line that `ensure_web_ui_running` writes just before it calls `start_web_service`. The
/// Python tests stub the start and count its calls. A line of the log is the same moment here.
pub const STARTING: &str = "Web UI 未运行，正在启动...";

/// How long a test waits for something that happens on a thread of its own.
const PATIENCE: Duration = Duration::from_secs(5);

/// A configuration of the Python file: a host and a port, and nothing else changed
/// (`config_for` and `switched`).
pub fn config_for(port: u16, host: &str, replace_older_web_ui: bool) -> Config {
    let mut config = Config::default();
    config.web_ui.port = i64::from(port);
    config.network_security.bind_interface = host.to_owned();
    config.web_ui.replace_older_web_ui = replace_older_web_ui;
    config
}

/// A target on this computer at `port`, as the provider builds it for the host `host`.
pub fn target_on(host: &str, port: u16) -> Target {
    Target {
        host: host.to_owned(),
        target_host: host.to_owned(),
        port: i64::from(port),
        base_url: format!("http://{host}:{port}"),
        token: None,
        timeout: Duration::from_secs(30),
        max_retries: 0,
    }
}

/// A keeper that renews only when `keep` asks. The calls that reach the Web UI are then the
/// calls of `keep_web_ui_lease`, which the Python file stubs and counts.
pub fn quiet_keeper() -> LeaseKeeper {
    let token: TokenSource = Arc::new(String::new);
    LeaseKeeper::with_options(token, Duration::from_secs(3600), None).expect("keeper")
}

/// A keeper that renews every 50 ms. Once `keep` was called, a Web UI that comes up on the address
/// gets a lease within a moment, so a test can tell "never kept" from "kept, and nobody answered
/// yet".
pub fn eager_keeper() -> LeaseKeeper {
    let token: TokenSource = Arc::new(String::new);
    LeaseKeeper::with_options(token, Duration::from_millis(50), None).expect("keeper")
}

/// The command that the fake spawner is given. Nothing runs it.
fn fake_command() -> WebUiCommand {
    WebUiCommand {
        program: PathBuf::from("/fake/ai-intervention-agent"),
        leading: vec![OsString::from("web")],
    }
}

/// What a constructor of the rig sets besides the configuration and the spawner.
struct Setup {
    keeper: LeaseKeeper,
    /// Does the configuration have a file name, so that a start lock can sit beside it?
    named_config_file: bool,
    command: WebUiCommand,
}

impl Setup {
    fn standard() -> Self {
        Self {
            keeper: quiet_keeper(),
            named_config_file: true,
            command: fake_command(),
        }
    }
}

/// One provider, the lines that it logs, and the processes that it starts.
pub struct Rig {
    pub dir: TempDir,
    pub spawner: Arc<FakeSpawner>,
    pub manager: ManagedWebUi,
    pub config: Arc<ConfigHandle>,
    lines: Lines,
    _capture: DefaultGuard,
}

impl Rig {
    /// A provider on `config` that thinks it runs release `own`. Every wait is a tenth of the
    /// Python one, except the two that the old Web UI is given to end. It ends 150 ms after it
    /// answers, and a shorter probe or wait would read that as "still there" on a busy machine.
    /// `tweak` may change any of them.
    pub fn new(
        config: Config,
        own: &str,
        spawner: &Arc<FakeSpawner>,
        tweak: impl FnOnce(&mut Timing),
    ) -> Self {
        Self::assemble(
            config,
            own,
            spawner,
            Arc::clone(spawner) as Arc<_>,
            Setup::standard(),
            tweak,
        )
    }

    /// [`Rig::new`] for a provider whose configuration has no file name, so that no start lock
    /// can sit beside it (`SimpleNamespace(config_file=None)` in the Python file).
    pub fn without_a_config_file(
        config: Config,
        own: &str,
        spawner: &Arc<FakeSpawner>,
        tweak: impl FnOnce(&mut Timing),
    ) -> Self {
        Self::assemble(
            config,
            own,
            spawner,
            Arc::clone(spawner) as Arc<_>,
            Setup {
                named_config_file: false,
                ..Setup::standard()
            },
            tweak,
        )
    }

    /// [`Rig::new`] with a spawner that wraps `fake`. The provider starts its processes with
    /// `spawner`, and the test still asks `fake` what was launched.
    pub fn with_spawner(
        config: Config,
        own: &str,
        fake: &Arc<FakeSpawner>,
        spawner: Arc<dyn Spawner>,
        tweak: impl FnOnce(&mut Timing),
    ) -> Self {
        Self::assemble(config, own, fake, spawner, Setup::standard(), tweak)
    }

    /// [`Rig::new`] for a real program: `spawner` runs `command`. The fake spawner of the rig
    /// launches nothing, and its list of launches stays empty.
    pub fn with_command(
        config: Config,
        own: &str,
        command: WebUiCommand,
        spawner: Arc<dyn Spawner>,
        tweak: impl FnOnce(&mut Timing),
    ) -> Self {
        let unused = FakeSpawner::new(Script::Exit(0));
        Self::assemble(
            config,
            own,
            &unused,
            spawner,
            Setup {
                command,
                ..Setup::standard()
            },
            tweak,
        )
    }

    /// [`Rig::new`] with a keeper of the test, such as one that renews every few milliseconds.
    pub fn with_keeper(
        config: Config,
        own: &str,
        spawner: &Arc<FakeSpawner>,
        keeper: LeaseKeeper,
        tweak: impl FnOnce(&mut Timing),
    ) -> Self {
        Self::assemble(
            config,
            own,
            spawner,
            Arc::clone(spawner) as Arc<_>,
            Setup {
                keeper,
                ..Setup::standard()
            },
            tweak,
        )
    }

    fn assemble(
        config: Config,
        own: &str,
        fake: &Arc<FakeSpawner>,
        spawner: Arc<dyn Spawner>,
        setup: Setup,
        tweak: impl FnOnce(&mut Timing),
    ) -> Self {
        let Setup {
            keeper,
            named_config_file,
            command,
        } = setup;
        let dir = tempfile::tempdir().expect("temp dir");
        let config = Arc::new(ConfigHandle::new(config));
        let env: EnvLookup = Arc::new(|_| None);
        let mut timing = Timing::default().divided_by(10);
        timing.replace_exit_wait = Timing::default().replace_exit_wait;
        timing.replace_probe = Timing::default().replace_probe;
        tweak(&mut timing);
        let manager = ManagedWebUi::with_version(
            Parts {
                config: Arc::clone(&config),
                env,
                http: WebClient::new().expect("client"),
                lease: keeper,
                command,
                spawner,
                clock: Arc::new(SystemClock::new()),
                timing,
                data_dir: dir.path().to_path_buf(),
                config_file: named_config_file.then(|| dir.path().join("config.toml")),
            },
            own,
        );
        let (lines, capture) = capture_lines(&[MANAGER]);
        Self {
            dir,
            spawner: Arc::clone(fake),
            manager,
            config,
            lines,
            _capture: capture,
        }
    }

    /// One `ensure_web_ui_running` call, as a tool call of an MCP process makes it.
    pub async fn ensure(&self) -> Target {
        self.manager
            .ensure_running()
            .await
            .expect("ensure_web_ui_running does not fail")
    }

    /// Use `config` from the next call on.
    pub fn use_config(&self, config: Config) {
        self.config.replace(config);
    }

    /// The settings and the address that the provider reads from its configuration, as the Python
    /// tests build a `WebUIConfig` by hand.
    pub fn settings_and_target(&self) -> (WebUiSettings, Target) {
        let snapshot = self.config.snapshot();
        let (settings, _) =
            WebUiSettings::from_config(&snapshot, &|_| None).expect("a valid configuration");
        let target = target_for(settings.clone(), &snapshot.network_security.api_token);
        (settings, target)
    }

    /// One `start_web_service` call of Python, with its error as it is.
    pub async fn start(&self) -> Result<(), ServiceError> {
        let (settings, target) = self.settings_and_target();
        self.manager.start_web_service(&settings, &target).await
    }

    /// End the Web UIs that the spawner started, and wait until `port` is free and their
    /// processes are over, so that the next `ensure` has to start one.
    pub async fn end_the_web_ui(&self, port: u16) {
        for web in self.spawner.webs() {
            web.stop(0);
        }
        wait_until("the Web UI is over", || {
            !listens(port) && self.spawner.webs().iter().all(|web| web.exited().is_some())
        })
        .await;
    }

    /// Everything that the provider logged since the last call, as `[level, text]` pairs.
    pub fn take_lines(&self) -> Vec<(String, String)> {
        taken(&self.lines)
            .as_array()
            .expect("lines")
            .iter()
            .map(|line| {
                (
                    line[0].as_str().expect("level").to_owned(),
                    line[1].as_str().expect("text").to_owned(),
                )
            })
            .collect()
    }

    /// The lines that the provider logged so far, without taking them (`said` of the Python file).
    pub fn said(&self) -> Said {
        Said(
            locked(&self.lines)
                .iter()
                .map(|line| {
                    (
                        line[0].as_str().expect("level").to_owned(),
                        line[1].as_str().expect("text").to_owned(),
                    )
                })
                .collect(),
        )
    }
}

/// The lines that `service_manager` logged (`Said`).
pub struct Said(Vec<(String, String)>);

impl Said {
    pub fn warnings(&self) -> Vec<String> {
        self.of("warning")
    }

    pub fn infos(&self) -> Vec<String> {
        self.of("info")
    }

    /// How many times the start was called (`calls.start.call_count`).
    pub fn starts(&self) -> usize {
        self.infos().iter().filter(|line| *line == STARTING).count()
    }

    /// The warnings that came before the call of the start. The Python tests stub the start, and
    /// the stub logs nothing. The real start looks at the Web UI on the port once more, and that
    /// look may warn about its release. A test that wants "no warning" compares these lines.
    pub fn warnings_before_start(&self) -> Vec<String> {
        self.0
            .iter()
            .take_while(|(_, text)| text != STARTING)
            .filter(|(level, _)| level == "warning")
            .map(|(_, text)| text.clone())
            .collect()
    }

    fn of(&self, level: &str) -> Vec<String> {
        self.0
            .iter()
            .filter(|(seen, _)| seen == level)
            .map(|(_, text)| text.clone())
            .collect()
    }
}

/// Wait until `done` is true, for up to five seconds. The lease calls and the end of a process
/// come from threads of their own.
pub async fn wait_until(what: &str, mut done: impl FnMut() -> bool) {
    let deadline = std::time::Instant::now() + PATIENCE;
    while std::time::Instant::now() < deadline {
        if done() {
            return;
        }
        tokio::time::sleep(Duration::from_millis(5)).await;
    }
    panic!("{what}: not true after {PATIENCE:?}");
}

/// Is `done` true within five seconds? The answer does not stop the test, so that a loop over
/// the cases of a Python parameter list can report every case that fails.
pub async fn eventually(mut done: impl FnMut() -> bool) -> bool {
    let deadline = std::time::Instant::now() + PATIENCE;
    while std::time::Instant::now() < deadline {
        if done() {
            return true;
        }
        tokio::time::sleep(Duration::from_millis(5)).await;
    }
    false
}

/// How many calls `count` reports once it reached `at_least` and had a moment to go further. A
/// lease call of the keeper comes from a task, so the count is read late.
pub async fn settled(at_least: usize, count: impl Fn() -> usize) -> usize {
    eventually(|| count() >= at_least).await;
    tokio::time::sleep(Duration::from_millis(100)).await;
    count()
}

/// Is anything listening at `port` of the loopback?
pub fn listens(port: u16) -> bool {
    std::net::TcpStream::connect(("127.0.0.1", port)).is_ok()
}

/// What a loop over the cases of a parameter list found wrong, so that one run names every
/// case that fails and not only the first.
#[derive(Default)]
pub struct Problems(Vec<String>);

impl Problems {
    pub fn expect(&mut self, ok: bool, case: &str, what: &str) {
        if !ok {
            self.0.push(format!("{case}: {what}"));
        }
    }

    pub fn same<T: PartialEq + std::fmt::Debug>(
        &mut self,
        case: &str,
        what: &str,
        got: &T,
        want: &T,
    ) {
        if got != want {
            self.0
                .push(format!("{case}: {what}: got {got:?}, want {want:?}"));
        }
    }

    pub fn done(self, test: &str) {
        assert!(self.0.is_empty(), "{test}:\n{}", self.0.join("\n"));
    }
}

/// A JSON text as a value, for the bodies of the Python tests.
pub fn parse(text: &str) -> Value {
    serde_json::from_str(text).expect("JSON")
}

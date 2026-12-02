//! The configuration of the MCP process: opened as Python opens it, watched while the server
//! runs, and shut down when the wrapper is dropped.
//!
//! Python has no object for this. `config_manager` opens the file when it is imported, the first
//! `get_config()` starts the watcher and `atexit` calls `shutdown()`. The rules of the file are
//! proved by the vectors of the config slice. These tests state what the wrapper adds.
//!
//! The watcher waits through a gate that the test opens, and the test learns that a look has
//! ended from a counter that it awaits. Nothing here sleeps.

use std::fs;
use std::future::Future;
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};
use std::time::{Duration, UNIX_EPOCH};

use ai_intervention_agent::clock::ManualClock;
use ai_intervention_agent::config::ConfigManager;
use ai_intervention_agent::config::env::MapEnv;
use ai_intervention_agent::config::paths::{PathContext, Platform};
use ai_intervention_agent::config::timers::ManualTimers;
use ai_intervention_agent::config::watcher::{DEFAULT_INTERVAL, Pace};
use ai_intervention_agent::mcp::live_config::LiveConfig;
use serde_json::json;
use tokio::sync::mpsc::{UnboundedReceiver, UnboundedSender, unbounded_channel};
use tokio::sync::watch;

const BASE_SECONDS: u64 = 1_700_000_000;

/// Write a config file with this port and give it a modification time by hand: ten seconds after
/// the base for each step, so that no test depends on the speed of the file system.
fn write_at(path: &Path, port: u16, step: u64) {
    fs::write(path, format!("[web_ui]\nport = {port}\n")).expect("write the config");
    let file = fs::OpenOptions::new()
        .write(true)
        .open(path)
        .expect("open the config");
    file.set_modified(UNIX_EPOCH + Duration::from_secs(BASE_SECONDS + step * 10))
        .expect("set the modification time");
}

/// The wait of the watcher, which the test lets pass one tick at a time.
struct GatedPace {
    ticks: UnboundedReceiver<()>,
    looks: watch::Sender<usize>,
    asked: Arc<Mutex<Vec<Duration>>>,
}

impl Pace for GatedPace {
    fn wait(&mut self, interval: Duration) -> impl Future<Output = ()> + Send {
        self.asked.lock().expect("lock").push(interval);
        // The watcher waits after each look, so the count is the number of looks that ended.
        self.looks.send_modify(|count| *count += 1);
        async move {
            if self.ticks.recv().await.is_none() {
                std::future::pending::<()>().await;
            }
        }
    }
}

/// The test side of a `GatedPace`.
struct Gate {
    tick: UnboundedSender<()>,
    looks: watch::Receiver<usize>,
    asked: Arc<Mutex<Vec<Duration>>>,
}

impl Gate {
    /// An interval has passed.
    fn tick(&self) {
        let _ = self.tick.send(());
    }

    /// Wait until the watcher has ended this many looks.
    async fn looks(&mut self, count: usize) {
        self.looks
            .wait_for(|ended| *ended >= count)
            .await
            .expect("the watcher is alive");
    }

    fn asked(&self) -> Vec<Duration> {
        self.asked.lock().expect("lock").clone()
    }
}

fn gate() -> (GatedPace, Gate) {
    let (tick, ticks) = unbounded_channel();
    let (looks_sent, looks) = watch::channel(0);
    let asked = Arc::new(Mutex::new(Vec::new()));
    (
        GatedPace {
            ticks,
            looks: looks_sent,
            asked: Arc::clone(&asked),
        },
        Gate { tick, looks, asked },
    )
}

/// A wait that never ends: the watcher runs and never looks twice.
struct Idle;

impl Pace for Idle {
    fn wait(&mut self, _interval: Duration) -> impl Future<Output = ()> + Send {
        std::future::pending()
    }
}

/// A config file in a temp dir, a manager on it with timers that wait for the test, and the
/// wrapper around the manager.
struct Rig {
    _dir: tempfile::TempDir,
    path: PathBuf,
    timers: Arc<ManualTimers>,
    live: LiveConfig,
}

impl Rig {
    fn open(port: u16) -> Self {
        let dir = tempfile::Builder::new()
            .prefix("aiia-live-")
            .tempdir()
            .expect("temp dir");
        let path = dir.path().join("config.toml");
        write_at(&path, port, 0);
        let env = MapEnv::default();
        let ctx = PathContext {
            platform: Platform::current(),
            env: &env,
            cwd: std::env::current_dir().ok(),
            exe: std::env::current_exe().ok(),
        };
        let timers = Arc::new(ManualTimers::new());
        let manager = ConfigManager::open_in(
            &path.to_string_lossy(),
            &ctx,
            Arc::new(ManualClock::new(1_800_000_000.0)),
            timers.clone(),
        );
        Self {
            _dir: dir,
            path,
            timers,
            live: LiveConfig::with_manager(manager),
        }
    }

    fn port(&self) -> i64 {
        self.live.handle().snapshot().web_ui.port
    }

    fn text(&self) -> String {
        fs::read_to_string(&self.path).expect("read the config")
    }
}

#[tokio::test]
async fn an_edit_of_the_file_shows_through_the_handle_at_the_next_look() {
    let rig = Rig::open(8765);
    let (pace, mut gate) = gate();
    rig.live.watch_with(DEFAULT_INTERVAL, pace);
    gate.looks(1).await;
    assert_eq!(rig.port(), 8765);

    write_at(&rig.path, 9191, 1);
    assert_eq!(rig.port(), 8765, "nothing reads before a look");
    gate.tick();
    gate.looks(2).await;
    assert_eq!(rig.port(), 9191);
    assert_eq!(gate.asked(), [DEFAULT_INTERVAL; 2]);
}

#[tokio::test]
async fn dropping_the_wrapper_writes_what_waits_and_stops_the_watcher() {
    let rig = Rig::open(8765);
    let manager = rig.live.manager().clone();
    rig.live.watch_with(DEFAULT_INTERVAL, Idle);
    assert!(manager.is_file_watcher_running());

    manager
        .set("web_ui.port", json!(9100), true)
        .expect("set the port");
    assert_eq!(rig.timers.pending_delays().len(), 1, "the save waits");
    assert!(rig.text().contains("port = 8765"), "nothing is written yet");

    let Rig {
        live, path, timers, ..
    } = rig;
    drop(live);
    assert!(!manager.is_file_watcher_running());
    assert!(
        fs::read_to_string(path)
            .expect("read the config")
            .contains("port = 9100")
    );
    assert!(
        timers.pending_delays().is_empty(),
        "the timer is called off"
    );
}

#[test]
fn a_watcher_that_cannot_start_leaves_the_configuration_readable() {
    let rig = Rig::open(8765);
    // A plain test has no runtime, and the watcher needs one.
    rig.live.watch();
    assert!(!rig.live.manager().is_file_watcher_running());
    assert_eq!(rig.port(), 8765);
}

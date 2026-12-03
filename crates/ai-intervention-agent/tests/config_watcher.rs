//! The file watcher of the config manager, driven on a fake clock.
//!
//! The Python watcher is a thread that sleeps two seconds between two looks. Here the wait goes
//! through `Pace`. Most tests use a gate: the watcher asks for its wait, and the test lets it
//! pass, so that every look happens when the test says. One test runs the real pace on the
//! paused clock of tokio, to check that the program waits the whole interval and not less.
//!
//! The modification time of the file is set by hand, so no test depends on the speed of the
//! file system.

use std::fs;
use std::future::Future;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::{Arc, Mutex};
use std::time::{Duration, UNIX_EPOCH};

use ai_intervention_agent::clock::ManualClock;
use ai_intervention_agent::config::env::MapEnv;
use ai_intervention_agent::config::paths::{PathContext, Platform};
use ai_intervention_agent::config::timers::ManualTimers;
use ai_intervention_agent::config::watcher::{DEFAULT_INTERVAL, Pace};
use ai_intervention_agent::config::{ConfigCallback, ConfigManager};
use serde_json::json;
use tokio::sync::mpsc::{UnboundedReceiver, UnboundedSender, unbounded_channel};

const BASE_SECONDS: u64 = 1_700_000_000;

/// Write a config file with this port and give it a modification time by hand. Each edit gets a
/// time ten seconds after the one before.
fn write_at(path: &Path, port: u16, step: u64) {
    fs::write(path, format!("[web_ui]\nport = {port}\n")).expect("write the config");
    let file = fs::OpenOptions::new()
        .write(true)
        .open(path)
        .expect("open the config");
    file.set_modified(UNIX_EPOCH + Duration::from_secs(BASE_SECONDS + step * 10))
        .expect("set the modification time");
}

/// Wait on the real clock until `ready` holds. The runtime gets a turn between two checks, so
/// that the task of the watcher can finish its look.
async fn wait_for(what: &str, mut ready: impl FnMut() -> bool) {
    for _ in 0..2500 {
        if ready() {
            return;
        }
        tokio::task::yield_now().await;
        std::thread::sleep(Duration::from_millis(2));
    }
    panic!("gave up waiting for {what}");
}

/// Give the runtime time to do something that must not happen. A look takes microseconds, so
/// a tenth of a second shows it.
async fn quiet() {
    for _ in 0..50 {
        tokio::task::yield_now().await;
        std::thread::sleep(Duration::from_millis(2));
    }
}

/// The wait of the watcher, which a test lets pass one tick at a time.
struct GatedPace {
    ticks: UnboundedReceiver<()>,
    waits: Arc<AtomicUsize>,
    asked: Arc<Mutex<Vec<Duration>>>,
}

impl Pace for GatedPace {
    fn wait(&mut self, interval: Duration) -> impl Future<Output = ()> + Send {
        self.asked.lock().expect("lock").push(interval);
        self.waits.fetch_add(1, Ordering::SeqCst);
        async move {
            // A closed gate never lets the watcher through. The task is stopped by then.
            if self.ticks.recv().await.is_none() {
                std::future::pending::<()>().await;
            }
        }
    }
}

/// The test side of a `GatedPace`.
struct Gate {
    tick: UnboundedSender<()>,
    waits: Arc<AtomicUsize>,
    asked: Arc<Mutex<Vec<Duration>>>,
}

impl Gate {
    /// The watcher has looked this many times and is waiting for the next tick.
    fn waits(&self) -> usize {
        self.waits.load(Ordering::SeqCst)
    }

    fn asked(&self) -> Vec<Duration> {
        self.asked.lock().expect("lock").clone()
    }

    /// An interval has passed. Nobody hears it when the watcher is stopped.
    fn tick(&self) {
        let _ = self.tick.send(());
    }
}

fn gate() -> (GatedPace, Gate) {
    let (tick, ticks) = unbounded_channel();
    let waits = Arc::new(AtomicUsize::new(0));
    let asked = Arc::new(Mutex::new(Vec::new()));
    (
        GatedPace {
            ticks,
            waits: waits.clone(),
            asked: asked.clone(),
        },
        Gate { tick, waits, asked },
    )
}

/// A manager on a temp file, with one callback that counts.
struct Rig {
    _dir: tempfile::TempDir,
    path: PathBuf,
    manager: ConfigManager,
    timers: Arc<ManualTimers>,
    calls: Arc<AtomicUsize>,
    edits: u64,
}

impl Rig {
    fn new() -> Self {
        let dir = tempfile::Builder::new()
            .prefix("aiia-watcher-")
            .tempdir()
            .expect("temp dir");
        let path = dir.path().join("config.toml");
        write_at(&path, 8080, 0);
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
        let calls = Arc::new(AtomicUsize::new(0));
        let counter = calls.clone();
        let callback: ConfigCallback = Arc::new(move || {
            counter.fetch_add(1, Ordering::SeqCst);
        });
        manager.register_config_change_callback(callback);
        Self {
            _dir: dir,
            path,
            manager,
            timers,
            calls,
            edits: 0,
        }
    }

    /// Someone else edits the file: a new port and a newer modification time.
    fn edit(&mut self, port: u16) {
        self.edits += 1;
        write_at(&self.path, port, self.edits);
    }

    fn calls(&self) -> usize {
        self.calls.load(Ordering::SeqCst)
    }

    fn port(&self) -> Option<serde_json::Value> {
        self.manager.get("web_ui.port")
    }

    /// Start the watcher with a gate and wait for its first look to end.
    async fn start_gated(&self) -> Gate {
        let (pace, gate) = gate();
        self.manager
            .start_file_watcher_with(DEFAULT_INTERVAL, pace)
            .expect("start the watcher");
        wait_for("the first look", || gate.waits() == 1).await;
        gate
    }
}

#[test]
fn the_interval_of_the_program_is_two_seconds() {
    assert_eq!(DEFAULT_INTERVAL, Duration::from_secs(2));
}

#[tokio::test]
async fn an_edit_is_noticed_at_the_next_look_and_the_callbacks_run_once() {
    let mut rig = Rig::new();
    let gate = rig.start_gated().await;
    assert_eq!(gate.asked(), [Duration::from_secs(2)]);
    assert_eq!(rig.calls(), 0);

    rig.edit(8081);
    assert_eq!(rig.port(), Some(json!(8080)), "nothing reads before a look");
    gate.tick();
    wait_for("the second look", || gate.waits() == 2).await;
    assert_eq!(rig.port(), Some(json!(8081)));
    assert_eq!(rig.calls(), 1);

    gate.tick();
    wait_for("the third look", || gate.waits() == 3).await;
    assert_eq!(rig.calls(), 1, "the same edit is not seen twice");
    assert_eq!(gate.asked(), [Duration::from_secs(2); 3]);
}

#[tokio::test]
async fn every_new_edit_is_seen_once() {
    let mut rig = Rig::new();
    let gate = rig.start_gated().await;
    for (round, port) in [8081_u16, 8082, 8083].into_iter().enumerate() {
        rig.edit(port);
        gate.tick();
        wait_for("the look", || gate.waits() == round + 2).await;
        assert_eq!(rig.port(), Some(json!(port)));
        assert_eq!(rig.calls(), round + 1);
    }
}

#[tokio::test]
async fn two_edits_inside_one_interval_are_one_change() {
    let mut rig = Rig::new();
    let gate = rig.start_gated().await;
    rig.edit(8081);
    rig.edit(8082);
    gate.tick();
    wait_for("the second look", || gate.waits() == 2).await;
    assert_eq!(rig.port(), Some(json!(8082)));
    assert_eq!(rig.calls(), 1);
}

#[tokio::test]
async fn what_the_manager_wrote_itself_is_not_read_again() {
    let rig = Rig::new();
    let gate = rig.start_gated().await;
    rig.manager
        .set("web_ui.port", json!(9100), true)
        .expect("set");
    assert!(rig.timers.fire_next(), "the save is waiting for its pause");
    let before = rig.calls();
    gate.tick();
    wait_for("the second look", || gate.waits() == 2).await;
    assert_eq!(rig.calls(), before);
    assert_eq!(rig.port(), Some(json!(9100)));
}

#[tokio::test]
async fn a_file_that_is_gone_is_no_change() {
    let rig = Rig::new();
    let gate = rig.start_gated().await;
    fs::remove_file(&rig.path).expect("remove the config");
    gate.tick();
    wait_for("the second look", || gate.waits() == 2).await;
    assert_eq!(rig.calls(), 0);
    assert!(rig.manager.is_file_watcher_running());
}

#[tokio::test]
async fn stop_is_final() {
    let mut rig = Rig::new();
    let gate = rig.start_gated().await;
    rig.manager.stop_file_watcher();
    assert!(!rig.manager.is_file_watcher_running());
    // A second stop does nothing.
    rig.manager.stop_file_watcher();

    rig.edit(8081);
    gate.tick();
    gate.tick();
    quiet().await;
    assert_eq!(gate.waits(), 1, "the task looked no more");
    assert_eq!(rig.calls(), 0);
    assert_eq!(rig.port(), Some(json!(8080)));
}

#[tokio::test]
async fn a_new_start_reads_what_changed_while_the_watcher_was_off() {
    let mut rig = Rig::new();
    let gate = rig.start_gated().await;
    rig.manager.stop_file_watcher();
    rig.edit(8081);
    quiet().await;
    assert_eq!(rig.calls(), 0);

    let (pace, second) = self::gate();
    rig.manager
        .start_file_watcher_with(DEFAULT_INTERVAL, pace)
        .expect("start again");
    // The test has not awaited since the start, and the runtime runs one task at a time. So the
    // task has not looked yet, and only the start itself can have read the file.
    assert_eq!(
        rig.calls(),
        1,
        "the start reads the file before the task runs"
    );
    assert_eq!(rig.port(), Some(json!(8081)));
    wait_for("the first look", || second.waits() == 1).await;
    assert_eq!(rig.calls(), 1, "the first look finds nothing new");
    second.tick();
    wait_for("the next look", || second.waits() == 2).await;
    assert_eq!(rig.calls(), 1);

    // The flag says running again. The task that was stopped must stay stopped all the same.
    gate.tick();
    quiet().await;
    assert_eq!(gate.waits(), 1, "the first task stays stopped");
}

#[tokio::test]
async fn starting_twice_keeps_one_task() {
    let mut rig = Rig::new();
    let gate = rig.start_gated().await;
    let (pace, other) = self::gate();
    rig.manager
        .start_file_watcher_with(DEFAULT_INTERVAL, pace)
        .expect("start again");
    quiet().await;
    assert_eq!(other.waits(), 0, "the second start made no task");

    rig.edit(8081);
    gate.tick();
    wait_for("the second look", || gate.waits() == 2).await;
    assert_eq!(rig.calls(), 1);
}

#[tokio::test]
async fn a_callback_that_panics_does_not_stop_the_watcher() {
    let mut rig = Rig::new();
    let bad: ConfigCallback = Arc::new(|| {
        // Unwinding without the panic hook keeps the test output free of a message that is
        // expected here.
        std::panic::resume_unwind(Box::new("a callback that fails"));
    });
    rig.manager.register_config_change_callback(bad);
    let gate = rig.start_gated().await;
    for (round, port) in [8081_u16, 8082].into_iter().enumerate() {
        rig.edit(port);
        gate.tick();
        wait_for("the look", || gate.waits() == round + 2).await;
        assert_eq!(rig.calls(), round + 1, "the callback after the bad one ran");
    }
    assert!(rig.manager.is_file_watcher_running());
}

#[tokio::test(start_paused = true)]
async fn the_pace_of_the_program_waits_the_whole_interval() {
    let mut rig = Rig::new();
    rig.manager
        .start_file_watcher(DEFAULT_INTERVAL)
        .expect("start the watcher");
    quiet().await;
    rig.edit(8081);

    tokio::time::advance(Duration::from_millis(1900)).await;
    quiet().await;
    assert_eq!(rig.calls(), 0, "no look before the interval is over");

    tokio::time::advance(Duration::from_millis(100)).await;
    wait_for("the look after two seconds", || rig.calls() == 1).await;
    assert_eq!(rig.port(), Some(json!(8081)));

    tokio::time::advance(Duration::from_secs(60)).await;
    quiet().await;
    assert_eq!(rig.calls(), 1);
}

// ---------------------------------------------------------------------------------------------
// `tests/test_file_watcher.py`: the cases that the tests above do not make
// ---------------------------------------------------------------------------------------------

/// `test_stop_when_not_running`: a stop without a start does nothing and the flag stays down.
#[test]
fn stop_without_a_start_does_nothing() {
    let rig = Rig::new();

    rig.manager.stop_file_watcher();

    assert!(!rig.manager.is_file_watcher_running());
}

/// A directory that nobody may search. Every look at a file in it fails with "Permission
/// denied". The mode comes back when the guard drops, so the temp directory can be removed.
#[cfg(unix)]
struct NoSearch(PathBuf);

#[cfg(unix)]
impl NoSearch {
    fn new(directory: &Path) -> Self {
        use std::os::unix::fs::PermissionsExt;
        fs::set_permissions(directory, fs::Permissions::from_mode(0o000)).expect("chmod 0");
        Self(directory.to_path_buf())
    }
}

#[cfg(unix)]
impl Drop for NoSearch {
    fn drop(&mut self) {
        use std::os::unix::fs::PermissionsExt;
        let _ = fs::set_permissions(&self.0, fs::Permissions::from_mode(0o755));
    }
}

/// `test_loop_handles_exception`: Python makes `exists()` raise `OSError` twice, and the loop
/// goes on. Here the looks fail because the stat of the file is refused, and the first look after
/// the directory is open again sees the edit that was made meanwhile.
#[cfg(unix)]
#[tokio::test]
async fn a_failing_stat_does_not_end_the_watcher() {
    if rustix::process::geteuid().is_root() {
        return; // root searches any directory
    }
    let mut rig = Rig::new();
    let gate = rig.start_gated().await;
    let directory = rig.path.parent().expect("a parent").to_path_buf();

    let locked = NoSearch::new(&directory);
    for look in 2..=3 {
        gate.tick();
        wait_for("a failing look", || gate.waits() == look).await;
    }
    assert_eq!(rig.calls(), 0);
    assert!(
        rig.manager.is_file_watcher_running(),
        "a failing look ended the watcher"
    );
    drop(locked);

    rig.edit(8081);
    gate.tick();
    wait_for("the look after the failures", || gate.waits() == 4).await;
    assert_eq!(rig.calls(), 1);
    assert_eq!(rig.port(), Some(json!(8081)));
}

/// `TestFileWatcherEdgeCases.test_start_watcher_initial_sync_exception`: the stat that notes the
/// time of the file fails when the watcher starts, and the watcher runs all the same.
#[cfg(unix)]
#[tokio::test]
async fn a_watcher_starts_when_the_file_cannot_be_examined() {
    if rustix::process::geteuid().is_root() {
        return; // root searches any directory
    }
    let rig = Rig::new();
    let directory = rig.path.parent().expect("a parent").to_path_buf();
    let _locked = NoSearch::new(&directory);

    let _gate = rig.start_gated().await;

    assert!(rig.manager.is_file_watcher_running());
}

/// `test_exception_handling`: the stat of the file fails while the manager notes its time, and
/// nothing escapes. A manager on a file in a directory that nobody may search opens with the
/// defaults.
#[cfg(unix)]
#[test]
fn a_manager_on_a_directory_nobody_may_search_opens_with_the_defaults() {
    if rustix::process::geteuid().is_root() {
        return;
    }
    let dir = tempfile::Builder::new()
        .prefix("aiia-nosearch-")
        .tempdir()
        .expect("temp dir");
    let path = dir.path().join("config.toml");
    write_at(&path, 9100, 0);
    let _locked = NoSearch::new(dir.path());
    let env = MapEnv::default();
    let ctx = PathContext {
        platform: Platform::current(),
        env: &env,
        cwd: std::env::current_dir().ok(),
        exe: std::env::current_exe().ok(),
    };

    let manager = ConfigManager::open_in(
        &path.to_string_lossy(),
        &ctx,
        Arc::new(ManualClock::new(1_800_000_000.0)),
        Arc::new(ManualTimers::new()),
    );

    assert_eq!(manager.get("web_ui.port"), Some(json!(8080)));
}

// ---------------------------------------------------------------------------------------------
// `tests/test_file_watcher_keeps_one_thread_r1120.py`
// ---------------------------------------------------------------------------------------------

const PATIENCE: Duration = Duration::from_secs(10);

/// A callback that waits to be let go, and then starts the watcher again, as a callback that
/// calls `get_config()` does.
struct RestartingCallback {
    callback: ConfigCallback,
    inside: Arc<std::sync::atomic::AtomicBool>,
    go: Arc<std::sync::atomic::AtomicBool>,
    restarted: Arc<std::sync::atomic::AtomicBool>,
}

fn restarting_callback(manager: &ConfigManager, pace: GatedPace) -> RestartingCallback {
    use std::sync::atomic::AtomicBool;
    let inside = Arc::new(AtomicBool::new(false));
    let go = Arc::new(AtomicBool::new(false));
    let restarted = Arc::new(AtomicBool::new(false));
    let pace = Arc::new(Mutex::new(Some(pace)));
    let callback: ConfigCallback = {
        let (inside, go, restarted) = (inside.clone(), go.clone(), restarted.clone());
        let manager = manager.clone();
        Arc::new(move || {
            inside.store(true, Ordering::SeqCst);
            let started = std::time::Instant::now();
            while !go.load(Ordering::SeqCst) && started.elapsed() < PATIENCE {
                std::thread::sleep(Duration::from_millis(1));
            }
            // Only the first call restarts. A later change finds the pace gone.
            if let Some(pace) = pace.lock().expect("lock").take() {
                manager
                    .start_file_watcher_with(Duration::from_secs(600), pace)
                    .expect("start the watcher again");
            }
            restarted.store(true, Ordering::SeqCst);
        })
    };
    RestartingCallback {
        callback,
        inside,
        go,
        restarted,
    }
}

/// `test_the_old_thread_leaves_and_one_thread_is_left`. The watcher is stopped while a callback
/// of its own look is running, and the callback starts the watcher again. The old task must not
/// come back to life with the flag, or two tasks would look at the file and run the callbacks.
#[tokio::test]
async fn a_restart_inside_a_callback_leaves_one_watcher() {
    let mut rig = Rig::new();
    let (second_pace, second) = gate();
    let held = restarting_callback(&rig.manager, second_pace);
    rig.manager.register_config_change_callback(held.callback);
    let first = rig.start_gated().await;

    rig.edit(8081);
    first.tick();
    wait_for("the callback to run", || held.inside.load(Ordering::SeqCst)).await;

    // Stop while the callback runs, and let the callback go. It starts the watcher again.
    rig.manager.stop_file_watcher();
    held.go.store(true, Ordering::SeqCst);
    wait_for("the restart", || held.restarted.load(Ordering::SeqCst)).await;

    assert!(
        rig.manager.is_file_watcher_running(),
        "the callback starts the watcher again"
    );
    wait_for("the new watcher's first look", || second.waits() == 1).await;
    first.tick();
    first.tick();
    quiet().await;
    assert_eq!(first.waits(), 1, "the old task looked again");

    // One watcher is left: a new edit is seen once, by the new task.
    let before = rig.calls();
    rig.edit(8082);
    second.tick();
    wait_for("the next look of the new watcher", || second.waits() == 2).await;
    assert_eq!(rig.calls(), before + 1);
    assert_eq!(first.waits(), 1);

    rig.manager.stop_file_watcher();
    second.tick();
    quiet().await;
    assert_eq!(second.waits(), 2, "the last task looked after the stop");
}

/// `test_each_start_gives_its_thread_a_stop_signal_of_its_own` and the two cases of
/// `test_it_does_not_look_at_the_file`. A start can make the flag true again before an old task
/// has run once. The old task must never look, whichever way the stop reached it. The test does
/// not await between the calls, and the runtime runs one task at a time, so neither task has run
/// when the second start is made.
#[tokio::test]
async fn a_task_that_was_stopped_before_its_first_look_never_looks() {
    let mut rig = Rig::new();
    let (old_pace, old) = gate();
    rig.manager
        .start_file_watcher_with(DEFAULT_INTERVAL, old_pace)
        .expect("start");
    rig.manager.stop_file_watcher();
    rig.edit(8081);
    let (new_pace, new) = gate();
    rig.manager
        .start_file_watcher_with(DEFAULT_INTERVAL, new_pace)
        .expect("start again");

    wait_for("the new task's first look", || new.waits() == 1).await;
    quiet().await;

    assert_eq!(old.waits(), 0, "the stopped task looked at the file");
    assert_eq!(rig.calls(), 1, "the start read the edit, once");
    // The second start does not bring the first task back.
    old.tick();
    quiet().await;
    assert_eq!(old.waits(), 0);
}

/// `test_it_waits_one_interval_between_two_checks`: the wait that the watcher asks for is the
/// interval that it was started with, once after every look.
#[tokio::test]
async fn the_loop_waits_one_interval_between_two_looks() {
    let rig = Rig::new();
    let (pace, gate) = gate();
    let interval = Duration::from_millis(250);
    rig.manager
        .start_file_watcher_with(interval, pace)
        .expect("start the watcher");

    for look in 1..=3 {
        wait_for("a look", || gate.waits() == look).await;
        gate.tick();
    }
    wait_for("the look after the third wait", || gate.waits() == 4).await;

    assert_eq!(gate.asked(), [interval; 4]);
}

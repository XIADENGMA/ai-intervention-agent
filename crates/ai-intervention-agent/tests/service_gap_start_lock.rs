//! The start lock between MCP processes, against the Python tests of
//! `tests/test_two_mcp_processes_start_the_web_ui_one_by_one.py`.
//!
//! Python locks the 22 cases with a thread that plays the other MCP process and with mocks of the
//! port probe and of `Popen`. Here the provider is the real one. The other process is a thread
//! that holds the real lock file, and the port is taken by a real socket, so that a start without
//! the lock fails as it failed in the field: `port_in_use`.
//!
//! Where each case is locked:
//!
//! - `TestWhereTheLockIs`: the file name and the port are in
//!   `the_start_makes_the_lock_file_beside_the_config_file_and_names_the_port` and
//!   `another_port_is_another_lock`, and the vector `service_gap_start_lock` holds the path for
//!   36 pairs of file and port. A name that cannot be told is
//!   `a_provider_without_a_config_file_starts_without_a_lock`. "A configuration that cannot be
//!   read" has no twin: the file name is taken once, when the provider is made, and it is a value
//!   that can be absent, not a read that can fail.
//! - `TestTheFileLock`: the waits are the unit tests of `start_lock.rs`
//!   (`a_held_lock_is_waited_for_and_then_given_up`, `a_lock_that_is_let_go_goes_to_the_one_that_waits`)
//!   with the numbers of the vector. The private mode and the made directory are in
//!   `a_free_lock_is_taken_and_its_directory_is_made` and in the first test here. The kill is
//!   `service_start_lock.rs::another_process_holds_the_lock_until_it_dies`. The file system that
//!   cannot lock is `a_file_system_that_cannot_lock_is_an_error_and_is_not_waited_for`. The child
//!   that lives on is `a_web_ui_that_lives_on_does_not_keep_the_lock_of_a_process_that_died`.
//! - `TestTheBlockRunsEvenWhenTheLockCannotBeTaken`: the lock is held and let go in
//!   `the_lock_is_held_while_the_start_runs`, `the_lock_is_free_again_after_the_start` and
//!   `the_lock_is_free_again_when_the_start_fails` (Rust has no exception to raise, and an
//!   `Err` is the way a start fails). The cases without a lock are
//!   `a_provider_without_a_config_file_starts_without_a_lock`, the unit test
//!   `a_file_system_without_locks_lets_the_start_go_on_at_once` and the vector (the debug line).
//!   The wait that ends is `a_start_that_does_not_end_is_waited_for_only_so_long`.
//! - `TestTheSecondProcessWaitsForTheFirst`: the three tests whose names start with
//!   `the_second_process`.
//!
//! Python's `popen.call_args.kwargs["close_fds"] is True` has no twin. Rust opens files with
//! close-on-exec, and the test of the Web UI that lives on shows the effect.

mod service_gap_support;
mod service_support;

use std::fs::{self, OpenOptions, TryLockError};
use std::io;
use std::net::TcpListener;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc::{self, Sender};
use std::sync::{Arc, Mutex};
use std::thread::{self, JoinHandle};
use std::time::{Duration, Instant};

use ai_intervention_agent::mcp::webui::WebUiProvider;
use ai_intervention_agent::service::spawn::{ChildProcess, Launch, Spawner};
use ai_intervention_agent::service::start_lock::{LockTiming, lock_path, take, wait_ran_out_text};
use ai_intervention_agent::service::version::own_version;
use service_gap_support::{Rig, config_for};
use service_support::locked;
use service_support::world::{FakeSpawner, Script, Web, free_port};

/// A long wait and a short pause: no test is cut off by the wait, and a free lock is taken fast.
fn patient() -> LockTiming {
    LockTiming {
        wait: Duration::from_secs(10),
        poll: Duration::from_millis(5),
    }
}

fn rig_for(port: u16, spawner: &Arc<FakeSpawner>) -> Rig {
    Rig::new(
        config_for(port, "127.0.0.1", false),
        own_version(),
        spawner,
        |timing| timing.lock = patient(),
    )
}

/// The lock file of the Web UI on `port` for the provider of `rig`.
fn lock_of(rig: &Rig, port: u16) -> PathBuf {
    lock_path(&rig.dir.path().join("config.toml"), i64::from(port))
}

/// Can the lock be taken now? A free lock is taken at the first try.
async fn lock_is_free(path: &Path) -> bool {
    let at_once = LockTiming {
        wait: Duration::ZERO,
        poll: Duration::from_millis(5),
    };
    matches!(take(path, at_once).await, Ok(Some(_)))
}

// ------------------------------------------------------------------ the port that looks taken

/// A socket that listens on `port` and closes every connection at once. The port is taken, and
/// nobody answers the health check: what a Web UI that is still starting looks like.
struct Occupied {
    stop: Arc<AtomicBool>,
    thread: Option<JoinHandle<()>>,
}

impl Occupied {
    fn bind(port: u16) -> Self {
        let listener = TcpListener::bind(("127.0.0.1", port)).expect("the port is free");
        listener.set_nonblocking(true).expect("non-blocking");
        let stop = Arc::new(AtomicBool::new(false));
        let seen = Arc::clone(&stop);
        let thread = thread::spawn(move || {
            while !seen.load(Ordering::SeqCst) {
                // The connection is dropped with the result: closed before anyone is answered.
                let _ = listener.accept();
                thread::sleep(Duration::from_millis(2));
            }
        });
        Self {
            stop,
            thread: Some(thread),
        }
    }

    /// Close the socket, so that the port is free again when this returns.
    fn release(mut self) {
        self.stop.store(true, Ordering::SeqCst);
        if let Some(thread) = self.thread.take() {
            thread.join().expect("the thread of the socket");
        }
    }
}

impl Drop for Occupied {
    fn drop(&mut self) {
        self.stop.store(true, Ordering::SeqCst);
    }
}

// ----------------------------------------------------------------- the other MCP process

/// Another MCP process that is in the middle of starting the Web UI, played by a thread
/// (`_TheOtherProcess`).
///
/// While it holds the lock the port looks taken and the Web UI does not answer yet: exactly what
/// the second process saw when it failed. `finish(true)` ends the start with a Web UI that
/// answers from then on. `finish(false)` gives up and lets the port go.
struct TheOtherProcess {
    finish: Sender<bool>,
    thread: Option<JoinHandle<Option<Arc<Web>>>>,
}

impl TheOtherProcess {
    /// Take the lock and the port. Returns when the other process holds both.
    fn begin(lock: PathBuf, port: u16) -> Self {
        let (finish, ending) = mpsc::channel::<bool>();
        let (holding_tx, holding) = mpsc::channel::<()>();
        let thread = thread::spawn(move || {
            let runtime = tokio::runtime::Builder::new_current_thread()
                .enable_time()
                .build()
                .expect("runtime");
            let lock = runtime
                .block_on(take(&lock, patient()))
                .expect("no error")
                .expect("the lock was free");
            let occupied = Occupied::bind(port);
            holding_tx.send(()).expect("the test waits");
            // A test that fails before it ends the start drops the sender: the start gives up.
            let started = ending.recv().unwrap_or(false);
            occupied.release();
            let web =
                started.then(|| Web::start(port, Some(own_version()), true).expect("the web ui"));
            drop(lock);
            web
        });
        holding
            .recv_timeout(Duration::from_secs(10))
            .expect("the other process holds the lock");
        Self {
            finish,
            thread: Some(thread),
        }
    }

    /// End the start after `delay` (`threading.Timer(delay, other.finish, ...)`).
    fn finish_after(&self, delay: Duration, started: bool) {
        let finish = self.finish.clone();
        thread::spawn(move || {
            thread::sleep(delay);
            let _ = finish.send(started);
        });
    }

    /// Wait for the end of the thread. The Web UI that it started, if it did.
    fn join(mut self) -> Option<Arc<Web>> {
        self.thread
            .take()
            .expect("joined once")
            .join()
            .expect("the thread of the other process")
    }
}

// ------------------------------------------------------------- where the lock is

/// `test_the_file_sits_next_to_the_config_file_and_names_the_port` and
/// `test_the_file_is_private_to_the_user`, through a start of the provider.
#[tokio::test]
async fn the_start_makes_the_lock_file_beside_the_config_file_and_names_the_port() {
    let port = free_port();
    let spawner = FakeSpawner::new(Script::serve(own_version()));
    let rig = rig_for(port, &spawner);

    rig.ensure().await;

    let file = rig.dir.path().join(format!(".web-ui-start-{port}.lock"));
    assert!(file.is_file(), "{} is not there", file.display());
    assert_eq!(file, lock_of(&rig, port));
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        let mode = fs::metadata(&file).expect("metadata").permissions().mode();
        assert_eq!(mode & 0o077, 0, "the lock file is private to the user");
    }
    for web in spawner.webs() {
        web.stop(0);
    }
}

/// `test_another_port_is_another_lock`: a start on a port that another process is not starting on
/// does not wait for it.
#[tokio::test]
async fn another_port_is_another_lock() {
    let port = free_port();
    let other_port = port.wrapping_add(1);
    let spawner = FakeSpawner::new(Script::serve(own_version()));
    let rig = Rig::new(
        config_for(port, "127.0.0.1", false),
        own_version(),
        &spawner,
        |timing| {
            // A shared lock would hold this start for the whole wait.
            timing.lock = LockTiming {
                wait: Duration::from_secs(30),
                poll: Duration::from_millis(5),
            };
        },
    );
    let held = take(&lock_of(&rig, other_port), patient())
        .await
        .expect("no error");
    assert!(held.is_some(), "the lock of the other port was free");
    assert_ne!(lock_of(&rig, port), lock_of(&rig, other_port));

    let began = Instant::now();
    rig.ensure().await;

    assert!(
        began.elapsed() < Duration::from_secs(5),
        "the start waited for the lock of another port"
    );
    assert_eq!(spawner.launched().len(), 1);
    for web in spawner.webs() {
        web.stop(0);
    }
}

/// `test_a_missing_config_file_name_means_no_lock`, `test_no_directory_runs_the_block_at_once` and
/// the case of a configuration that cannot be read: the start has no lock file and goes on at once.
#[tokio::test]
async fn a_provider_without_a_config_file_starts_without_a_lock() {
    let port = free_port();
    let spawner = FakeSpawner::new(Script::serve(own_version()));
    let rig = Rig::without_a_config_file(
        config_for(port, "127.0.0.1", false),
        own_version(),
        &spawner,
        |timing| timing.lock = patient(),
    );

    let began = Instant::now();
    rig.ensure().await;

    assert!(began.elapsed() < Duration::from_secs(5));
    assert_eq!(spawner.launched().len(), 1, "the Web UI was started");
    let locks: Vec<_> = fs::read_dir(rig.dir.path())
        .expect("the directory")
        .map(|entry| entry.expect("an entry").file_name())
        .filter(|name| name.to_string_lossy().starts_with(".web-ui-start"))
        .collect();
    assert!(locks.is_empty(), "a lock file was made: {locks:?}");
    assert_eq!(rig.said().warnings(), Vec::<String>::new());
    for web in spawner.webs() {
        web.stop(0);
    }
}

// ---------------------------------------------------------- the lock during the start

/// A spawner that looks at the lock file at the moment of the start, and then starts the Web UI
/// as `inner` does. A second `open` of the file is a second taker: it cannot lock while the
/// start holds the lock (`during` of `test_the_lock_is_held_while_the_start_runs`).
struct LookingSpawner {
    inner: Arc<FakeSpawner>,
    lock: Arc<Mutex<Option<PathBuf>>>,
    held: Arc<Mutex<Vec<bool>>>,
}

impl Spawner for LookingSpawner {
    fn spawn(&self, launch: Launch) -> io::Result<Box<dyn ChildProcess>> {
        let path = locked(&self.lock).clone().expect("the lock file is known");
        let probe = OpenOptions::new().read(true).write(true).open(path)?;
        let held = matches!(probe.try_lock(), Err(TryLockError::WouldBlock));
        locked(&self.held).push(held);
        self.inner.spawn(launch)
    }
}

/// `test_it_holds_the_lock_while_the_block_runs` and `test_the_lock_is_held_while_the_start_runs`:
/// nobody else can take the lock at the moment that the process is started, and it is free when
/// the start is over.
#[tokio::test]
async fn the_lock_is_held_while_the_start_runs() {
    let port = free_port();
    let fake = FakeSpawner::new(Script::serve(own_version()));
    let slot: Arc<Mutex<Option<PathBuf>>> = Arc::default();
    let held: Arc<Mutex<Vec<bool>>> = Arc::default();
    let spawner = Arc::new(LookingSpawner {
        inner: Arc::clone(&fake),
        lock: Arc::clone(&slot),
        held: Arc::clone(&held),
    });
    let rig = Rig::with_spawner(
        config_for(port, "127.0.0.1", false),
        own_version(),
        &fake,
        spawner,
        |timing| timing.lock = patient(),
    );
    *locked(&slot) = Some(lock_of(&rig, port));

    rig.ensure().await;

    assert_eq!(*locked(&held), vec![true], "the lock was held at the start");
    assert!(lock_is_free(&lock_of(&rig, port)).await);
    for web in fake.webs() {
        web.stop(0);
    }
}

/// `test_the_lock_is_free_again_after_the_start`.
#[tokio::test]
async fn the_lock_is_free_again_after_the_start() {
    let port = free_port();
    let spawner = FakeSpawner::new(Script::serve(own_version()));
    let rig = rig_for(port, &spawner);
    let other = TheOtherProcess::begin(lock_of(&rig, port), port);
    other.finish_after(Duration::from_millis(200), true);

    rig.ensure().await;

    assert!(lock_is_free(&lock_of(&rig, port)).await);
    if let Some(web) = other.join() {
        web.stop(0);
    }
}

/// `test_the_lock_is_free_again_when_the_start_fails` and `test_it_lets_go_when_the_block_raises`:
/// the port is taken and nothing answers, so the start fails with `port_in_use`. The lock is
/// free afterwards.
#[tokio::test]
async fn the_lock_is_free_again_when_the_start_fails() {
    let port = free_port();
    let spawner = FakeSpawner::new(Script::serve(own_version()));
    let rig = rig_for(port, &spawner);
    let occupied = Occupied::bind(port);

    let error = rig
        .manager
        .ensure_running()
        .await
        .expect_err("a port that is taken");

    assert!(
        error
            .message
            .starts_with(&format!("端口 127.0.0.1:{port} 已被占用")),
        "{}",
        error.message
    );
    assert!(spawner.launched().is_empty());
    assert!(lock_is_free(&lock_of(&rig, port)).await);
    occupied.release();
}

/// `test_a_start_that_does_not_end_is_waited_for_only_so_long`: the other start never ends. The
/// process waits for the wait that it has, says so once, and starts the Web UI itself.
#[tokio::test]
async fn a_start_that_does_not_end_is_waited_for_only_so_long() {
    let port = free_port();
    let spawner = FakeSpawner::new(Script::serve(own_version()));
    let wait = Duration::from_secs(1);
    let rig = Rig::new(
        config_for(port, "127.0.0.1", false),
        own_version(),
        &spawner,
        |timing| {
            timing.lock = LockTiming {
                wait,
                poll: Duration::from_millis(10),
            };
        },
    );
    let holder = take(&lock_of(&rig, port), patient())
        .await
        .expect("no error")
        .expect("the lock was free");

    let began = Instant::now();
    rig.ensure().await;
    let waited = began.elapsed();

    assert!(
        waited >= Duration::from_millis(900),
        "the process did not wait for the lock: {waited:?}"
    );
    assert_eq!(rig.said().warnings(), vec![wait_ran_out_text(wait)]);
    assert_eq!(spawner.launched().len(), 1, "it started the Web UI itself");
    drop(holder);
    for web in spawner.webs() {
        web.stop(0);
    }
}

// ------------------------------------------------------ the second process waits

/// `test_it_uses_the_web_ui_that_the_other_process_started`: before the lock, the port looked
/// taken and the Web UI silent, and the start failed with `port_in_use`.
#[tokio::test]
async fn the_second_process_uses_the_web_ui_that_the_other_process_started() {
    let port = free_port();
    let spawner = FakeSpawner::new(Script::serve(own_version()));
    let rig = rig_for(port, &spawner);
    let other = TheOtherProcess::begin(lock_of(&rig, port), port);
    other.finish_after(Duration::from_millis(400), true);

    let target = rig
        .manager
        .ensure_running()
        .await
        .expect("the Web UI of the other process");

    assert_eq!(target.port, i64::from(port));
    assert!(
        spawner.launched().is_empty(),
        "a second Web UI was started: {:?}",
        spawner.launched()
    );
    let web = other.join().expect("the other process started a Web UI");
    // The process uses the Web UI of the other one, and takes a lease on it.
    service_gap_support::wait_until("the lease reached the Web UI", || web.leases() == 1).await;
    web.stop(0);
}

/// `test_it_waited_for_the_end_of_the_other_start`.
#[tokio::test]
async fn the_second_process_waited_for_the_end_of_the_other_start() {
    let port = free_port();
    let spawner = FakeSpawner::new(Script::serve(own_version()));
    let rig = rig_for(port, &spawner);
    let other = TheOtherProcess::begin(lock_of(&rig, port), port);
    other.finish_after(Duration::from_millis(500), true);

    let began = Instant::now();
    rig.ensure().await;
    let waited = began.elapsed();

    assert!(
        waited >= Duration::from_millis(400),
        "the process did not wait for the other start: {waited:?}"
    );
    if let Some(web) = other.join() {
        web.stop(0);
    }
}

/// `test_it_starts_a_web_ui_itself_when_the_other_start_failed`: the other process gave up and
/// let go of the port, so this one has its turn.
#[tokio::test]
async fn the_second_process_starts_a_web_ui_itself_when_the_other_start_failed() {
    let port = free_port();
    let spawner = FakeSpawner::new(Script::serve(own_version()));
    let rig = rig_for(port, &spawner);
    let other = TheOtherProcess::begin(lock_of(&rig, port), port);
    other.finish_after(Duration::from_millis(300), false);

    rig.ensure().await;

    assert_eq!(spawner.launched().len(), 1, "one Web UI, started here");
    assert!(other.join().is_none());
    for web in spawner.webs() {
        web.stop(0);
    }
}

// ---------------------------------------------------- a Web UI that lives on

/// The Web UI lives for hours. If it kept the lock, no other start could ever run, and the lock
/// would outlive the process that took it. The two processes below play the MCP process (it takes
/// the lock and starts the "Web UI" with the spawner of the provider) and the Web UI (it only
/// stays). The test kills the first and takes the lock while the second is still alive.
#[cfg(unix)]
mod survivor {
    use super::*;
    use std::ffi::OsString;
    use std::io::{BufRead, BufReader};
    use std::process::{Command, Stdio};

    use ai_intervention_agent::service::spawn::{Detach, OsSpawner};
    use rustix::process::{Pid, Signal, kill_process, test_kill_process};

    const HOLDER: &str = "AIIA_TEST_START_LOCK_SURVIVOR_HOLDER";
    const SLEEPER: &str = "AIIA_TEST_START_LOCK_SURVIVOR_SLEEPER";

    fn quick() -> LockTiming {
        LockTiming {
            wait: Duration::from_millis(200),
            poll: Duration::from_millis(5),
        }
    }

    /// The Web UI that lives on. It does nothing when the test binary runs on its own.
    #[test]
    fn start_lock_survivor_sleeper_process() {
        if std::env::var_os(SLEEPER).is_none() {
            return;
        }
        // The test kills this process. A minute is a limit for the case that the test failed first.
        for _ in 0..60 {
            thread::sleep(Duration::from_secs(1));
        }
    }

    /// The MCP process. It does nothing when the test binary runs on its own.
    #[test]
    fn start_lock_survivor_holder_process() {
        let Ok(path) = std::env::var(HOLDER) else {
            return;
        };
        let runtime = tokio::runtime::Builder::new_current_thread()
            .enable_time()
            .build()
            .expect("runtime");
        let lock = runtime
            .block_on(take(Path::new(&path), LockTiming::default()))
            .expect("no error");
        assert!(lock.is_some(), "the holder could not take the lock");
        // The Web UI is started the way that the provider starts it, while the lock is held.
        let child = OsSpawner
            .spawn(Launch {
                program: std::env::current_exe().expect("this binary"),
                args: [
                    "--exact",
                    "survivor::start_lock_survivor_sleeper_process",
                    "--nocapture",
                    "--test-threads=1",
                ]
                .iter()
                .map(OsString::from)
                .collect(),
                env: vec![(SLEEPER.into(), "1".into())],
                log: None,
                detach: Detach::current(),
            })
            .expect("start the Web UI");
        println!("holder: locked, web ui {}", child.id());
        // The test kills this process. A minute is a limit for the case that the test failed first.
        for _ in 0..60 {
            thread::sleep(Duration::from_secs(1));
        }
    }

    fn alive(pid: u32) -> bool {
        let pid = Pid::from_raw(i32::try_from(pid).expect("a pid")).expect("a pid");
        test_kill_process(pid).is_ok()
    }

    /// `test_a_child_that_lives_on_does_not_keep_the_lock`, in the form that shows a leak: the
    /// process that took the lock dies, and a child that it started is still there. A child that
    /// inherited the file would keep the lock after that death.
    #[tokio::test]
    async fn a_web_ui_that_lives_on_does_not_keep_the_lock_of_a_process_that_died() {
        let dir = tempfile::tempdir().expect("temp dir");
        let path = lock_path(&dir.path().join("config.toml"), 18_083);
        let mut holder = Command::new(std::env::current_exe().expect("this binary"))
            .args([
                "--exact",
                "survivor::start_lock_survivor_holder_process",
                "--nocapture",
                "--test-threads=1",
            ])
            .env(HOLDER, &path)
            .stdout(Stdio::piped())
            .stderr(Stdio::null())
            .spawn()
            .expect("start the holder");
        let reader = BufReader::new(holder.stdout.take().expect("piped"));
        let mut web_ui = None;
        for line in reader.lines() {
            let line = line.expect("a line");
            // The harness writes "test <name> ... " and no line break before the first output.
            if let Some((_, pid)) = line.split_once("holder: locked, web ui ") {
                web_ui = Some(pid.trim().parse::<u32>().expect("a pid"));
                break;
            }
        }
        let web_ui = web_ui.expect("the holder never said that it started the Web UI");
        assert!(alive(web_ui), "the Web UI is running");
        assert!(
            take(&path, quick()).await.expect("no error").is_none(),
            "the holder holds the lock"
        );

        holder.kill().expect("kill the holder");
        holder.wait().expect("reaped");
        let free = take(&path, quick()).await.expect("no error").is_some();
        let still_alive = alive(web_ui);

        kill_process(
            Pid::from_raw(i32::try_from(web_ui).expect("a pid")).expect("a pid"),
            Signal::KILL,
        )
        .expect("kill the Web UI");
        assert!(still_alive, "the Web UI died with the holder");
        assert!(free, "the Web UI that is still running keeps the lock");
    }
}

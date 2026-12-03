//! A read-only install says its two warnings once. The Python tests are
//! `tests/test_read_only_warnings_are_said_once_r1054.py` (15 cases).
//!
//! Python replaces `warning` and `debug` of one logger with mocks and counts the calls. Here the
//! real pipeline runs on a clock that the test moves, with the root level at DEBUG, and the test
//! reads the lines that reach the sink. A line of the sink says more than a mock: the level that
//! it came out with, and whether the five seconds in which a duplicate is dropped let it through.
//! The clock moves six seconds between two calls whose text is the same.
//!
//! Where each case is locked:
//!
//! - `TestWarningOnce`, the first message and the levels: `the_first_message_is_a_warning_and_the_rest_are_debug`,
//!   and the scenarios of the `logging_pipeline` vector (`once` steps) for the logger alone.
//! - Another cause and two loggers: `another_cause_starts_with_a_warning_again` and
//!   `two_loggers_do_not_share_their_causes`.
//! - Several threads: `several_threads_asking_at_once_get_one_warning`. It runs 40 rounds, each with
//!   a cause of its own, because the window of the race is a few instructions wide.
//! - The arguments and the filled text have no twin. Python takes `%s` arguments and `exc_info`
//!   and hands them on to `warning`. The macro takes a format string that is filled in before the
//!   call, and a line has no traceback. The text itself is compared with Python's in
//!   `vectors_service_gap_warnings_once.rs`.
//! - `TestTheConftestForgetsTheCauses` has no twin. The hook of `conftest.py` empties the causes
//!   of the loggers of the process between two tests. The causes here live in a `Logging` that
//!   each test makes for itself, so no test can see the causes of another.
//! - The logs folder: `the_logs_folder_that_cannot_be_made_is_a_warning_once_and_debug_after`,
//!   `another_logs_folder_is_another_cause` and `a_writable_logs_folder_says_nothing`.
//! - The log file: `the_log_file_that_cannot_be_opened_is_a_warning_once_and_debug_after` (three
//!   starts of the provider), `the_web_ui_still_starts_without_a_log_each_time` and
//!   `another_log_file_is_another_cause`.
//! - `TestTheTwoCausesAreToldApart`: `a_folder_that_cannot_be_made_and_a_file_that_cannot_be_opened_are_told_apart`,
//!   and `one_folder_that_fails_in_two_ways_gets_a_warning_for_each`, which is stronger than the
//!   Python case: Python uses two folders, so a cause that named only the folder would pass it.

mod service_gap_support;
mod service_support;

use std::fs;
use std::io::{self, Write};
use std::path::Path;
use std::sync::{Arc, Barrier, Mutex};
use std::thread;

use ai_intervention_agent::clock::ManualClock;
use ai_intervention_agent::logging::{Logging, Zone};
use ai_intervention_agent::service::spawn::{open_log, web_ui_log_path};
use ai_intervention_agent::service::version::own_version;
use ai_intervention_agent::warning_once;
use service_gap_support::{Rig, config_for};
use service_support::locked;
use service_support::world::{FakeSpawner, Script, free_port};
use tracing::dispatcher::{self, Dispatch};
use tracing::subscriber::DefaultGuard;
use tracing_subscriber::layer::SubscriberExt;

/// The loggers of the tests of the logger itself. A target of this crate is an application
/// logger, which is the kind that has the five seconds and the causes.
const FIRST: &str = "ai_intervention_agent::r1054::first";
const CAUSES: &str = "ai_intervention_agent::r1054::causes";
const ONE: &str = "ai_intervention_agent::r1054::one";
const OTHER: &str = "ai_intervention_agent::r1054::other";
const THREADS: &str = "ai_intervention_agent::r1054::threads";

/// The text that the log of Python shows for the logger of the service manager.
const MANAGER_NAME: &str = "ai_intervention_agent.service_manager";

// ------------------------------------------------------------------------------ the probe

/// A sink that keeps what the pipeline writes.
#[derive(Clone, Default)]
struct Sink(Arc<Mutex<Vec<u8>>>);

impl Write for Sink {
    fn write(&mut self, bytes: &[u8]) -> io::Result<usize> {
        locked(&self.0).extend_from_slice(bytes);
        Ok(bytes.len())
    }

    fn flush(&mut self) -> io::Result<()> {
        Ok(())
    }
}

/// One line of the sink: `time - logger - LEVEL - message`.
#[derive(Debug, PartialEq, Eq)]
struct Line {
    logger: String,
    level: String,
    message: String,
}

impl Line {
    fn of(logger: &str, level: &str, message: &str) -> Self {
        Self {
            logger: logger.to_owned(),
            level: level.to_owned(),
            message: message.to_owned(),
        }
    }
}

/// The logging of the process, on a clock that a test moves and at the level DEBUG, so that the
/// lines after the first one show. It is the `tracing` subscriber of the thread that made it. A
/// thread of the test joins it with `dispatch`.
struct Probe {
    clock: Arc<ManualClock>,
    sink: Sink,
    dispatch: Dispatch,
    _default: DefaultGuard,
}

impl Probe {
    fn new() -> Self {
        let clock = Arc::new(ManualClock::new(1_800_000_000.0));
        let sink = Sink::default();
        let logging = Logging::new(clock.clone(), Box::new(sink.clone()), Zone::Fixed(0));
        logging
            .set_runtime_level("DEBUG")
            .expect("DEBUG is a level");
        let dispatch = Dispatch::new(tracing_subscriber::registry().with(logging.layer()));
        let default = dispatcher::set_default(&dispatch);
        let probe = Self {
            clock,
            sink,
            dispatch,
            _default: default,
        };
        // The line that says the level was switched is not what a test is about.
        probe.take_lines();
        probe
    }

    /// Let more than the five seconds in which a line with the same text is dropped go by.
    fn later(&self) {
        self.clock.advance(6.0);
    }

    /// The lines written since the last call.
    fn take_lines(&self) -> Vec<Line> {
        let bytes = std::mem::take(&mut *locked(&self.sink.0));
        String::from_utf8(bytes)
            .expect("the sink got UTF-8")
            .lines()
            .map(|line| {
                let mut parts = line.splitn(4, " - ");
                let _time = parts.next().expect("a time");
                Line {
                    logger: parts.next().expect("a logger").to_owned(),
                    level: parts.next().expect("a level").to_owned(),
                    message: parts.next().expect("a message").to_owned(),
                }
            })
            .collect()
    }

    /// The levels of the lines that hold `needle`, in the order they were written.
    fn levels_of(&self, needle: &str) -> Vec<String> {
        levels_in(&self.take_lines(), needle)
    }
}

/// The levels of the lines that hold `needle`, in the order they were written.
fn levels_in(lines: &[Line], needle: &str) -> Vec<String> {
    lines
        .iter()
        .filter(|line| line.message.contains(needle))
        .map(|line| line.level.clone())
        .collect()
}

// ------------------------------------------------------------------------------ the logger

/// `test_the_first_message_is_a_warning_and_the_rest_are_debug` and
/// `test_the_levels_that_come_out_are_warning_then_debug`.
#[test]
fn the_first_message_is_a_warning_and_the_rest_are_debug() {
    let probe = Probe::new();
    for number in 0..4 {
        warning_once!(target: FIRST, "the-same-cause", "cannot write ({number})");
        probe.later();
    }
    let logger = "ai_intervention_agent.r1054.first";
    assert_eq!(
        probe.take_lines(),
        [
            Line::of(logger, "WARNING", "cannot write (0)"),
            Line::of(logger, "DEBUG", "cannot write (1)"),
            Line::of(logger, "DEBUG", "cannot write (2)"),
            Line::of(logger, "DEBUG", "cannot write (3)"),
        ]
    );
}

/// `test_another_cause_starts_with_a_warning_again`.
#[test]
fn another_cause_starts_with_a_warning_again() {
    let probe = Probe::new();
    warning_once!(target: CAUSES, "a", "first thing");
    warning_once!(target: CAUSES, "b", "second thing");
    warning_once!(target: CAUSES, "a", "first thing again");
    warning_once!(target: CAUSES, "b", "second thing again");
    let levels: Vec<_> = probe
        .take_lines()
        .into_iter()
        .map(|line| line.level)
        .collect();
    assert_eq!(levels, ["WARNING", "WARNING", "DEBUG", "DEBUG"]);
}

/// `test_two_loggers_do_not_share_their_causes`.
#[test]
fn two_loggers_do_not_share_their_causes() {
    let probe = Probe::new();
    warning_once!(target: ONE, "cause", "from one");
    warning_once!(target: OTHER, "cause", "from the other");
    assert_eq!(
        probe.take_lines(),
        [
            Line::of("ai_intervention_agent.r1054.one", "WARNING", "from one"),
            Line::of(
                "ai_intervention_agent.r1054.other",
                "WARNING",
                "from the other"
            ),
        ]
    );
}

/// `test_several_threads_asking_at_once_get_one_warning`. Python makes the set slow to say "not
/// in", so that a check and an add without a lock cannot hide. Here the code cannot be slowed
/// from the outside, so the test asks again and again with a fresh cause: 40 rounds of 16 threads
/// that a barrier lets go together. Every thread has its own text, so the five seconds cannot drop
/// a line that the cause let through.
#[test]
fn several_threads_asking_at_once_get_one_warning() {
    const ASKING: usize = 16;
    const ROUNDS: usize = 40;
    let probe = Probe::new();
    for round in 0..ROUNDS {
        let barrier = Arc::new(Barrier::new(ASKING));
        let cause = format!("everybody-at-once-{round}");
        let threads: Vec<_> = (0..ASKING)
            .map(|number| {
                let dispatch = probe.dispatch.clone();
                let barrier = Arc::clone(&barrier);
                let cause = cause.clone();
                thread::spawn(move || {
                    barrier.wait();
                    dispatcher::with_default(&dispatch, || {
                        warning_once!(target: THREADS, cause, "same trouble {round}-{number}");
                    });
                })
            })
            .collect();
        for thread in threads {
            thread.join().expect("a thread that asks");
        }
        let levels = probe.levels_of("same trouble");
        let warnings = levels.iter().filter(|level| *level == "WARNING").count();
        let debugs = levels.iter().filter(|level| *level == "DEBUG").count();
        assert_eq!(
            (warnings, debugs),
            (1, ASKING - 1),
            "round {round}: {levels:?}"
        );
    }
}

// ------------------------------------------------------------------------------ the log folder

/// A file where the `logs` folder should be: it cannot be made, whoever runs the test.
fn block_logs_folder(package_dir: &Path) {
    fs::write(package_dir.join("logs"), "not a folder").expect("the file that blocks the folder");
}

/// A folder where the log file should be: it cannot be opened for appending, whoever runs the
/// test.
fn block_log_file(package_dir: &Path) {
    fs::create_dir_all(package_dir.join("logs").join("web_ui.log"))
        .expect("the folder that blocks the file");
}

/// `test_it_is_a_warning_once_and_debug_after` of `TestTheLogsFolderThatCannotBeCreated`.
#[test]
fn the_logs_folder_that_cannot_be_made_is_a_warning_once_and_debug_after() {
    let dir = tempfile::tempdir().expect("temp dir");
    block_logs_folder(dir.path());
    let probe = Probe::new();

    let results: Vec<_> = (0..4)
        .map(|_| {
            let path = web_ui_log_path(dir.path());
            probe.later();
            path
        })
        .collect();

    assert_eq!(results.len(), 4);
    assert!(
        results.iter().all(Option::is_none),
        "a log path was given: {results:?}"
    );
    let lines = probe.take_lines();
    let levels: Vec<_> = lines.iter().map(|line| line.level.as_str()).collect();
    assert_eq!(levels, ["WARNING", "DEBUG", "DEBUG", "DEBUG"]);
    assert!(
        lines.iter().all(|line| line.logger == MANAGER_NAME),
        "the lines are the lines of the service manager: {lines:?}"
    );
    assert!(
        lines[0]
            .message
            .contains(&dir.path().join("logs").display().to_string()),
        "the warning names the folder: {}",
        lines[0].message
    );
}

/// `test_another_folder_is_another_cause` of `TestTheLogsFolderThatCannotBeCreated`.
#[test]
fn another_logs_folder_is_another_cause() {
    let root = tempfile::tempdir().expect("temp dir");
    let (first, second) = (root.path().join("one"), root.path().join("two"));
    for package_dir in [&first, &second] {
        fs::create_dir(package_dir).expect("a package folder");
        block_logs_folder(package_dir);
    }
    let probe = Probe::new();

    for package_dir in [&first, &second, &first] {
        web_ui_log_path(package_dir);
        probe.later();
    }

    let levels: Vec<_> = probe
        .take_lines()
        .into_iter()
        .map(|line| line.level)
        .collect();
    assert_eq!(levels, ["WARNING", "WARNING", "DEBUG"]);
}

/// `test_a_writable_folder_says_nothing`.
#[test]
fn a_writable_logs_folder_says_nothing() {
    let dir = tempfile::tempdir().expect("temp dir");
    let probe = Probe::new();

    let path = web_ui_log_path(dir.path());

    assert_eq!(path, Some(dir.path().join("logs").join("web_ui.log")));
    assert_eq!(probe.take_lines(), Vec::<Line>::new());
}

// ------------------------------------------------------------------------------ the log file

fn rig_with_a_log_that_cannot_be_opened() -> (Rig, Arc<FakeSpawner>, u16) {
    let port = free_port();
    let spawner = FakeSpawner::new(Script::serve(own_version()));
    let rig = Rig::new(
        config_for(port, "127.0.0.1", false),
        own_version(),
        &spawner,
        |_timing| {},
    );
    block_log_file(rig.dir.path());
    (rig, spawner, port)
}

/// `test_it_is_a_warning_once_and_debug_after` of `TestTheLogFileThatCannotBeOpened`: three starts
/// of the provider, as the three calls of `start_with_package_dir`.
#[tokio::test]
async fn the_log_file_that_cannot_be_opened_is_a_warning_once_and_debug_after() {
    let (rig, spawner, port) = rig_with_a_log_that_cannot_be_opened();
    // The probe comes after the rig, so that its subscriber is the one that the start reaches.
    let probe = Probe::new();

    for _ in 0..3 {
        rig.ensure().await;
        rig.end_the_web_ui(port).await;
        probe.later();
    }

    assert_eq!(spawner.launched().len(), 3, "three starts");
    assert_eq!(
        probe.levels_of("无法打开日志文件"),
        ["WARNING", "DEBUG", "DEBUG"]
    );
}

/// `test_the_web_ui_still_starts_without_a_log_each_time`: the start goes on with its standard
/// error thrown away (`stderr == DEVNULL`).
#[tokio::test]
async fn the_web_ui_still_starts_without_a_log_each_time() {
    let (rig, spawner, port) = rig_with_a_log_that_cannot_be_opened();

    for start in 1..=2 {
        rig.ensure().await;
        let launched = spawner.launched();
        assert_eq!(launched.len(), start, "the Web UI was started once more");
        assert!(
            !launched[start - 1].has_log,
            "start {start} was given a log"
        );
        rig.end_the_web_ui(port).await;
    }
}

/// `test_another_folder_is_another_cause` of `TestTheLogFileThatCannotBeOpened`.
#[test]
fn another_log_file_is_another_cause() {
    let root = tempfile::tempdir().expect("temp dir");
    let (first, second) = (root.path().join("one"), root.path().join("two"));
    for package_dir in [&first, &second] {
        fs::create_dir(package_dir).expect("a package folder");
        block_log_file(package_dir);
    }
    let probe = Probe::new();

    for package_dir in [&first, &second] {
        let path = web_ui_log_path(package_dir).expect("the logs folder is there");
        assert!(open_log(&path).is_none(), "{} was opened", path.display());
        probe.later();
    }

    assert_eq!(
        probe.levels_of("无法打开日志文件"),
        ["WARNING", "WARNING"],
        "no debug line: the second folder has a cause of its own"
    );
}

// ------------------------------------------------------------------------------ the two causes

/// `TestTheTwoCausesAreToldApart`: what failed counts, not only where. Each kind of failure gets
/// its own first WARNING and no DEBUG.
#[test]
fn a_folder_that_cannot_be_made_and_a_file_that_cannot_be_opened_are_told_apart() {
    let root = tempfile::tempdir().expect("temp dir");
    let (first, second) = (root.path().join("one"), root.path().join("two"));
    for package_dir in [&first, &second] {
        fs::create_dir(package_dir).expect("a package folder");
    }
    block_logs_folder(&first);
    block_log_file(&second);
    let probe = Probe::new();

    assert_eq!(web_ui_log_path(&first), None);
    let path = web_ui_log_path(&second).expect("the logs folder is there");
    assert!(open_log(&path).is_none());

    let lines = probe.take_lines();
    assert_eq!(levels_in(&lines, "无法创建日志目录"), ["WARNING"]);
    assert_eq!(levels_in(&lines, "无法打开日志文件"), ["WARNING"]);
}

/// The Python case puts the two failures in two folders, so a cause that only names the folder
/// would pass it. One folder that fails in the first way and then in the second must warn for
/// each, because the causes tell what failed as well as where.
#[test]
fn one_folder_that_fails_in_two_ways_gets_a_warning_for_each() {
    let dir = tempfile::tempdir().expect("temp dir");
    let probe = Probe::new();

    block_logs_folder(dir.path());
    assert_eq!(web_ui_log_path(dir.path()), None);
    probe.later();
    fs::remove_file(dir.path().join("logs")).expect("the file that blocked the folder");
    block_log_file(dir.path());
    let path = web_ui_log_path(dir.path()).expect("the logs folder is there now");
    assert!(open_log(&path).is_none());

    let lines = probe.take_lines();
    assert_eq!(levels_in(&lines, "无法创建日志目录"), ["WARNING"]);
    assert_eq!(levels_in(&lines, "无法打开日志文件"), ["WARNING"]);
}

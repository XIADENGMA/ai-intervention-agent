//! A Web UI child that exits during the start fails fast, with its exit code and its log path. The
//! Python tests are `tests/test_web_ui_child_exit_fails_fast_r1015.py` (14 cases).
//!
//! Python gives `Popen` a mock whose `poll` answers from a list and gives `health_check_service`
//! a list of its own, and patches `time.sleep` to count the pauses. Here the process answers
//! from the list ([`Stepped`]). A health check is a real request, so a Web UI that answers from
//! some round on is a real server that starts to listen just before the look that the test
//! names. A pause is a gap of the size of the configured wait between two looks.
//!
//! Where the Python health lists went: `health=[False, False, True]` is "the check before the
//! start, the first round, the last check after the wait", and the Web UI that answers on the
//! last check starts to listen at the first look. `health=[False, False, False, True]` with a
//! process that stays alive is a Web UI that listens before the third round, which is the second
//! look.
//!
//! Where each case is locked:
//!
//! - `TestAProcessThatExitsEndsTheWait`: `a_process_that_exits_ends_the_wait_with_its_code`,
//!   `a_process_that_exits_is_not_waited_for_and_leaves_no_port_to_wait_for` (two cases),
//!   `exit_code_zero_is_a_failed_start_too`, `a_death_by_signal_shows_the_negative_code`,
//!   `an_exit_is_noticed_on_the_round_where_it_happens` and
//!   `the_dead_process_is_not_left_registered`.
//! - `TestTheLogFileIsNamedOnlyWhenThereIsOne`:
//!   `the_message_names_the_log_file_the_process_writes_to` and
//!   `the_message_names_no_file_when_the_log_cannot_be_written`.
//! - `TestAnExitDoesNotUndoAWebUiThatAnswers`: `a_web_ui_that_answers_after_the_exit_is_used`
//!   (two cases) and `without_an_answer_the_same_exit_fails`.
//! - `TestALiveProcessIsLeftAlone`: `a_process_that_never_answers_is_still_the_timeout` and
//!   `a_process_that_answers_late_starts_normally`.
//! - `TestARealProcessThatCrashes`: `a_real_process_that_crashes_is_reported_in_seconds`.

mod service_gap_support;
mod service_support;

use std::fs;
use std::sync::Arc;
use std::time::{Duration, Instant};

use ai_intervention_agent::service::error::{ErrorKind, ServiceError};
use ai_intervention_agent::service::spawn::{OsSpawner, WebUiCommand};
use ai_intervention_agent::service::version::own_version;
use service_gap_support::stepped::Stepped;
use service_gap_support::{Rig, config_for};
use service_support::world::{FakeSpawner, Script, free_port};

/// The pause between two rounds of the wait. A start that sleeps shows as a gap of this size
/// between two looks, and one that does not sleep shows none.
const PAUSE: Duration = Duration::from_secs(1);

/// What counts as a pause when the looks are measured. The sleep is at least `PAUSE`.
const SLEPT: Duration = Duration::from_millis(500);

/// What a start of the Python helper `_start` came to.
struct Run {
    rig: Rig,
    stepped: Arc<Stepped>,
    port: u16,
    outcome: Result<(), ServiceError>,
    elapsed: Duration,
    ended: Instant,
}

impl Run {
    fn error(&self) -> &ServiceError {
        self.outcome.as_ref().expect_err("the start failed")
    }

    /// The sleeps of the start, which Python counts on a patched `time.sleep`. A start that
    /// worked ends with the check that follows its last sleep, so the gap to its end counts.
    /// A start that failed leaves the loop at a look, and no sleep follows.
    fn pauses(&self) -> usize {
        let end = self.outcome.is_ok().then_some(self.ended);
        self.stepped.pauses(SLEPT, end)
    }

    /// The text of every line that the start logged at `info`, joined (`logged` of the Python
    /// file, which patches `logger.info`).
    fn logged_infos(&self) -> String {
        self.rig.said().infos().join(" ")
    }

    /// How many times the wait for the port of the ended process was asked for: a line says that
    /// the port is free again.
    fn port_waits(&self) -> usize {
        let freed = format!("端口 127.0.0.1:{} 已释放", self.port);
        self.rig
            .take_lines()
            .iter()
            .filter(|(_, text)| *text == freed)
            .count()
    }
}

/// Where the log of the Web UI goes.
#[derive(Clone, Copy, PartialEq)]
enum Log {
    /// The folder `logs` of the package directory, made on demand.
    Real,
    /// A file where the folder should be, so that no log can be written.
    Blocked,
}

/// `_start`: run `start_web_service` against a process that answers `polls` to the looks, with a
/// Web UI that listens from the look `web_at` on.
async fn start(polls: &[Option<i32>], web_at: Option<usize>, log: Log) -> Run {
    let port = free_port();
    let stepped = Stepped::new(polls, web_at);
    let rig = Rig::with_spawner(
        config_for(port, "127.0.0.1", false),
        own_version(),
        &FakeSpawner::new(Script::Exit(0)),
        stepped.clone(),
        |timing| {
            timing.start_fast = PAUSE;
            timing.start_slow = PAUSE;
            timing.start_wait = Duration::from_millis(1500);
        },
    );
    if log == Log::Blocked {
        fs::write(rig.dir.path().join("logs"), "not a folder").expect("the file that blocks");
    }
    let began = Instant::now();
    let outcome = rig.start().await;
    let ended = Instant::now();
    Run {
        elapsed: ended.duration_since(began),
        ended,
        rig,
        stepped,
        port,
        outcome,
    }
}

impl Drop for Run {
    fn drop(&mut self) {
        self.stepped.end_the_web_uis();
    }
}

fn exits_with(code: i32) -> Vec<Option<i32>> {
    vec![Some(code)]
}

// ------------------------------------------------------------- a process that exits ends the wait

/// `test_it_fails_with_the_exit_code_and_the_port`.
#[tokio::test]
async fn a_process_that_exits_ends_the_wait_with_its_code() {
    let run = start(&exits_with(3), None, Log::Real).await;

    let error = run.error();
    assert_eq!(error.kind, ErrorKind::Unavailable);
    assert_eq!(error.code, "process_exited");
    assert!(error.message.contains('3'), "{}", error.message);
    assert!(
        error.message.contains(&run.port.to_string()),
        "{}",
        error.message
    );
    assert_eq!(
        error.message,
        format!(
            "Web 服务进程启动后退出了（退出码 3），没有开始监听端口 {}。原因写在它的日志里：{}",
            run.port,
            run.rig.dir.path().join("logs").join("web_ui.log").display()
        )
    );
}

/// `test_it_does_not_wait_any_longer`: no pause, and nothing is left to end, so no port to wait
/// for either.
#[tokio::test]
async fn a_process_that_exits_is_not_waited_for_and_leaves_no_port_to_wait_for() {
    let run = start(&exits_with(3), None, Log::Real).await;

    assert_eq!(run.error().kind, ErrorKind::Unavailable);
    assert_eq!(run.pauses(), 0, "the start slept");
    assert!(run.elapsed < PAUSE, "{:?}", run.elapsed);
    assert_eq!(run.port_waits(), 0);
}

/// `test_exit_code_zero_is_a_failed_start_too`.
#[tokio::test]
async fn exit_code_zero_is_a_failed_start_too() {
    let run = start(&exits_with(0), None, Log::Real).await;

    let error = run.error();
    assert_eq!(error.kind, ErrorKind::Unavailable);
    assert_eq!(error.code, "process_exited");
    assert!(error.message.contains("退出码 0"), "{}", error.message);
    assert_eq!(run.pauses(), 0, "the start slept");
}

/// `test_a_death_by_signal_shows_the_negative_code`.
#[tokio::test]
async fn a_death_by_signal_shows_the_negative_code() {
    let run = start(&exits_with(-9), None, Log::Real).await;

    assert_eq!(run.error().kind, ErrorKind::Unavailable);
    assert!(
        run.error().message.contains("-9"),
        "{}",
        run.error().message
    );
}

/// `test_an_exit_is_noticed_on_the_round_where_it_happens`: two rounds find the process alive, so
/// two pauses. The third round finds it ended and does not sleep.
#[tokio::test]
async fn an_exit_is_noticed_on_the_round_where_it_happens() {
    let run = start(&[None, None, Some(1)], None, Log::Real).await;

    assert_eq!(run.error().kind, ErrorKind::Unavailable);
    assert_eq!(run.error().code, "process_exited");
    assert_eq!(run.pauses(), 2);
    // Three rounds, and the look that the clean-up of the failed start makes.
    assert_eq!(run.stepped.looks().len(), 4);
}

/// `test_the_dead_process_is_not_left_registered`.
#[tokio::test]
async fn the_dead_process_is_not_left_registered() {
    let run = start(&exits_with(3), None, Log::Real).await;

    assert!(run.outcome.is_err());
    assert!(run.rig.manager.status().await.is_empty());
}

// --------------------------------------------------- the log file is named only when there is one

/// `test_the_message_names_the_log_file_the_process_writes_to`.
#[tokio::test]
async fn the_message_names_the_log_file_the_process_writes_to() {
    let run = start(&exits_with(3), None, Log::Real).await;

    let named = run.rig.dir.path().join("logs").join("web_ui.log");
    assert!(
        run.error().message.contains(&named.display().to_string()),
        "{}",
        run.error().message
    );
}

/// `test_the_message_names_no_file_when_the_log_cannot_be_written`.
#[tokio::test]
async fn the_message_names_no_file_when_the_log_cannot_be_written() {
    let run = start(&exits_with(3), None, Log::Blocked).await;

    let error = run.error();
    assert_eq!(error.code, "process_exited");
    assert!(!error.message.contains("web_ui.log"), "{}", error.message);
    assert!(!error.message.contains("日志"), "{}", error.message);
    assert!(!run.stepped.launched()[0].has_log);
}

// ------------------------------------------- an exit does not undo a Web UI that answers

/// `test_the_other_mcp_servers_web_ui_is_used` and `test_it_is_logged_as_the_other_ones_and_not_as_a_start`.
#[tokio::test]
async fn a_web_ui_that_answers_after_the_exit_is_used() {
    // The Web UI of another MCP process listens when the first look finds the process ended.
    let run = start(&exits_with(1), Some(0), Log::Real).await;

    assert!(run.outcome.is_ok(), "{:?}", run.outcome);
    assert_eq!(run.stepped.launched().len(), 1, "one start");

    let logged = run.logged_infos();
    assert!(logged.contains("退出码 1"), "{logged}");
    assert!(!logged.contains("启动成功"), "{logged}");
}

/// `test_without_an_answer_the_same_exit_fails`.
#[tokio::test]
async fn without_an_answer_the_same_exit_fails() {
    let run = start(&exits_with(1), None, Log::Real).await;

    assert_eq!(run.error().kind, ErrorKind::Unavailable);
    assert_eq!(run.error().code, "process_exited");
}

// ------------------------------------------------------------------ a live process is left alone

/// `test_one_that_never_answers_is_still_the_timeout`: it is ended, and its port is waited for.
#[tokio::test]
async fn a_process_that_never_answers_is_still_the_timeout() {
    let run = start(&[None], None, Log::Real).await;

    let error = run.error();
    assert_eq!(error.kind, ErrorKind::Timeout);
    assert_eq!(error.code, "start_timeout");
    assert_eq!(run.port_waits(), 1);
    assert!(run.rig.manager.status().await.is_empty());
}

/// `test_one_that_answers_late_starts_normally`: two rounds find nothing, so two pauses, and the
/// third finds the Web UI.
#[tokio::test]
async fn a_process_that_answers_late_starts_normally() {
    let run = start(&[None], Some(1), Log::Real).await;

    assert!(run.outcome.is_ok(), "{:?}", run.outcome);
    assert_eq!(run.pauses(), 2);
}

// ------------------------------------------------------------------ a real process that crashes

/// `test_it_is_reported_in_seconds_and_its_reason_is_in_the_log`: a program that writes to its
/// standard error and ends with 3 stands for the Web UI that cannot start. The real spawner runs
/// it, and the log file is the one that the manager opened for it.
#[tokio::test]
async fn a_real_process_that_crashes_is_reported_in_seconds() {
    let port = free_port();
    let command = WebUiCommand {
        program: "/bin/sh".into(),
        leading: vec![
            "-c".into(),
            "echo 'boom: cannot start' >&2; exit 3".into(),
            "web-ui".into(),
        ],
    };
    let rig = Rig::with_command(
        config_for(port, "127.0.0.1", false),
        own_version(),
        command,
        Arc::new(OsSpawner),
        |_timing| {},
    );
    let log = rig.dir.path().join("logs").join("web_ui.log");

    let began = Instant::now();
    let outcome = rig.start().await;
    let elapsed = began.elapsed();

    let error = outcome.expect_err("the program ended");
    assert_eq!(error.kind, ErrorKind::Unavailable);
    assert_eq!(error.code, "process_exited");
    assert!(error.message.contains('3'), "{}", error.message);
    assert!(
        error.message.contains(&log.display().to_string()),
        "{}",
        error.message
    );
    let text = fs::read_to_string(&log).expect("the log of the process");
    assert!(text.contains("boom: cannot start"), "{text:?}");
    assert!(elapsed < Duration::from_secs(10), "{elapsed:?}");
    assert!(rig.manager.status().await.is_empty());
}

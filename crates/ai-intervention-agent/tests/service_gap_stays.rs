//! The MCP process shares the Web UI with other MCP processes.
//!
//! Locks `tests/test_web_ui_stays_while_in_use.py` (51 cases). One MCP process that exits must not
//! stop a Web UI that another process still uses, and the last one must not leave it behind. The
//! Python file mocks the keeper, the processes and the signal calls. Here the keeper is real and
//! talks to a program on the loopback, a process is the object that a fake spawner gives the
//! provider, and the signal goes to a real server process.
//!
//! The groups of the Python file and where each is locked:
//!
//! - `TestWhatTheAnswerSays` (14): the vector `service_gap_stays`, in `vectors_service_gap_stays.rs`.
//! - `TestTheLeaseCalls` (5), `TestForgettingAProcess` (2), `TestCleanupAllWithTheLease` (10),
//!   `TestWithARealProcess` (2), `TestEnsureWebUiRunningTakesTheLease` (7): the tests below.
//! - `TestStartingTheWebUi` (9): the table of platforms is the vector `service_spawn`
//!   (`vectors_service_spawn.rs`). The rest is below.
//! - `TestTheSigtermExit` (2): the last two tests below.

mod fake_web_ui;
mod service_gap_support;
mod service_support;

#[cfg(unix)]
use std::fs::File;
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use ai_intervention_agent::config::{Config, ConfigHandle};
use ai_intervention_agent::mcp::feedback::{FeedbackParts, FeedbackService, Timings};
use ai_intervention_agent::mcp::local_images::PassThrough;
use ai_intervention_agent::mcp::notifier::NoNotifier;
use ai_intervention_agent::mcp::web_client::{Target, WebClient};
use ai_intervention_agent::mcp::webui::{AttachOnly, EnvLookup, WebUiError, WebUiProvider};
use ai_intervention_agent::service::manager::ManagedWebUi;
use ai_intervention_agent::service::spawn::{Detach, Spawner, detach_for};
#[cfg(unix)]
use ai_intervention_agent::service::spawn::{Launch, OsSpawner};
use ai_intervention_agent::service::version::own_version;
use fake_web_ui::{MockWebUi, Shared};
use futures_util::future::BoxFuture;
use serde_json::{Value, json};
use service_gap_support::program::{Answer, Program};
use service_gap_support::real_server::{Mcp, Room};
use service_gap_support::sleepers::Sleepers;
use service_gap_support::watched::Watched;
use service_gap_support::{Problems, Rig, config_for, eager_keeper, settled, wait_until};
use service_support::locked;
use service_support::world::{FakeSpawner, Launched, Script, Web, free_port};

/// The release that the provider thinks it runs. The Python file never looks at it.
const OWN: &str = "1.8.12";
const LOCAL: &str = "127.0.0.1";
const JSON: Option<&str> = Some("application/json");
const LONG: Duration = Duration::from_secs(60);

/// `_answer(leases, exiting=...)`: what the Web UI says to the release of a lease.
fn answer(leases: i64, exiting: bool) -> Value {
    json!({"status": "ok", "leases": leases, "exiting": exiting})
}

/// A 200 answer with this JSON body, for a lease route.
fn says(body: &Value) -> Answer {
    Answer::new(200, body.to_string(), JSON)
}

/// A Web UI of this release that takes leases. `released` is what it answers to a release.
fn web_ui_with_leases(released: &Value) -> Program {
    Program::web_ui(&json!({"version": OWN})).with_leases(says(&answer(1, false)), says(released))
}

/// A provider on a Web UI that is up already, which the fake spawner never has to start.
fn attached_to(program: &Program) -> (Arc<FakeSpawner>, Rig) {
    let spawner = FakeSpawner::new(Script::Exit(1));
    let rig = Rig::new(config_for(program.port, LOCAL, true), OWN, &spawner, |_| {});
    (spawner, rig)
}

// ------------------------------------------------------------------------- the lease calls

/// `TestTheLeaseCalls::test_the_address_is_the_one_an_mcp_process_reaches_the_web_ui_at`
///
/// A Web UI that listens on `0.0.0.0` is reached at `localhost`. The lease goes there, and the
/// `Host` header of the request shows the address.
#[tokio::test]
async fn the_lease_goes_to_the_address_that_reaches_the_web_ui() {
    let ours = web_ui_with_leases(&answer(0, true));
    let spawner = FakeSpawner::new(Script::Exit(1));
    let rig = Rig::new(
        config_for(ours.port, "0.0.0.0", true),
        OWN,
        &spawner,
        |_| {},
    );

    rig.ensure().await;

    assert_eq!(settled(1, || ours.lease_calls().len()).await, 1);
    assert_eq!(ours.lease_hosts(), [format!("localhost:{}", ours.port)]);
    assert_ne!(ours.lease_hosts(), [format!("0.0.0.0:{}", ours.port)]);
}

/// `TestTheLeaseCalls::test_a_keeper_that_fails_does_not_break_the_caller`
///
/// The Python keeper raises. This keeper cannot raise: a lease that the Web UI refuses is the
/// failure that it has, and the call that asked for the Web UI still gets its address.
#[tokio::test]
async fn a_lease_that_the_web_ui_refuses_does_not_break_the_caller() {
    let ours = Program::web_ui(&json!({"version": OWN})).with_leases(
        Answer::new(500, b"no thread today", None),
        Answer::new(500, b"", None),
    );
    let (spawner, rig) = attached_to(&ours);

    let target = rig
        .manager
        .ensure_running()
        .await
        .expect("the call is not broken");

    assert_eq!(target.port, i64::from(ours.port));
    assert_eq!(settled(1, || ours.lease_calls().len()).await, 1);
    assert!(spawner.launched().is_empty());
}

/// `TestTheLeaseCalls::test_release_returns_what_the_web_ui_answered`
#[tokio::test]
async fn release_returns_what_the_web_ui_answered() {
    let ours = web_ui_with_leases(&answer(2, false));
    let (_spawner, rig) = attached_to(&ours);
    rig.ensure().await;
    settled(1, || ours.lease_calls().len()).await;

    assert_eq!(rig.manager.release_lease().await, Some(answer(2, false)));
    assert_eq!(
        ours.lease_calls(),
        ["POST /api/lease", "POST /api/lease/release"]
    );
}

/// `TestTheLeaseCalls::test_a_release_that_fails_is_no_answer`
///
/// The Python release raises. Here the release fails when the Web UI refuses it, when it says
/// something that is not an object, and when it is gone.
#[tokio::test]
async fn a_release_that_fails_is_no_answer() {
    let mut problems = Problems::default();
    // The refusal says what a release would say, so that only its status marks it as a failure.
    let refusal = answer(5, false).to_string();
    let failing = [
        ("refused", Answer::new(500, refusal, JSON)),
        ("not an object", says(&json!([1, 2]))),
        ("not json", Answer::new(200, b"boom", JSON)),
    ];
    for (case, release) in failing {
        let ours =
            Program::web_ui(&json!({"version": OWN})).with_leases(says(&answer(1, false)), release);
        let (_spawner, rig) = attached_to(&ours);
        rig.ensure().await;
        settled(1, || ours.lease_calls().len()).await;

        problems.same(
            case,
            "the answer",
            &rig.manager.release_lease().await,
            &None,
        );
        problems.same(case, "the release was sent", &ours.lease_calls().len(), &2);
    }

    // The Web UI that took the lease is gone when the release goes out.
    let gone = web_ui_with_leases(&answer(0, true));
    let (_spawner, rig) = attached_to(&gone);
    rig.ensure().await;
    settled(1, || gone.lease_calls().len()).await;
    drop(gone);
    tokio::time::sleep(Duration::from_millis(100)).await;
    problems.same(
        "gone",
        "the answer",
        &rig.manager.release_lease().await,
        &None,
    );
    problems.done("a_release_that_fails_is_no_answer");
}

/// `TestTheLeaseCalls::test_a_process_that_never_kept_a_lease_has_nothing_to_give_back`
///
/// A Web UI that answers 404 has no lease routes, and a provider that never asked for the Web UI
/// has no lease at all. Neither sends a release.
#[tokio::test]
async fn a_process_that_never_kept_a_lease_has_nothing_to_give_back() {
    let spawner = FakeSpawner::new(Script::Exit(1));
    let rig = Rig::new(config_for(free_port(), LOCAL, true), OWN, &spawner, |_| {});
    assert_eq!(rig.manager.release_lease().await, None);

    let old = Program::web_ui(&json!({"version": OWN}));
    let (_spawner, rig) = attached_to(&old);
    rig.ensure().await;
    settled(1, || old.lease_calls().len()).await;
    assert_eq!(rig.manager.release_lease().await, None);
    assert_eq!(
        old.lease_calls(),
        ["POST /api/lease"],
        "no release goes out"
    );
}

// ------------------------------------------------------------------- forgetting a process

/// A provider that started a Web UI process which a fake Web UI plays. The Web UI does not end
/// when its last lease goes, so only the manager can end it.
struct Started {
    rig: Rig,
    web: Arc<Web>,
    watched: Arc<Watched>,
    name: String,
}

async fn started() -> Started {
    let port = free_port();
    let fake = FakeSpawner::new(Script::Serve {
        version: Some(OWN.to_owned()),
        exit_when_unused: false,
    });
    let watched = Watched::around(Arc::clone(&fake) as Arc<dyn Spawner>);
    let rig = Rig::with_spawner(
        config_for(port, LOCAL, true),
        OWN,
        &fake,
        Arc::clone(&watched) as Arc<dyn Spawner>,
        |_| {},
    );
    rig.ensure().await;
    let web = fake.webs().remove(0);
    let name = ManagedWebUi::service_name(LOCAL, i64::from(port));
    assert!(rig.manager.is_process_running(&name).await, "{name}");
    // What the start logged is not what the test asks about.
    rig.take_lines();
    Started {
        rig,
        web,
        watched,
        name,
    }
}

/// `TestForgettingAProcess::test_it_closes_the_pipes_and_sends_no_signal`
///
/// The Web UI of this port has no pipes to close: its input and output are null and its error
/// goes to a file. What is left of "closing the pipes" is the release of the resources, which
/// the manager logs once, and the end of the record of the process.
#[tokio::test]
async fn forgetting_a_process_lets_go_of_it_and_sends_no_signal() {
    let Started {
        rig,
        web,
        watched,
        name,
    } = started().await;

    rig.manager.forget_process(&name);

    let fate = watched.fates().remove(0);
    assert!(fate.is_dropped(), "the process object is let go of");
    assert_eq!(fate.terminations(), 0);
    assert_eq!(fate.kills(), 0);
    assert_eq!(web.exited(), None, "the Web UI runs on");
    assert!(!rig.manager.is_process_running(&name).await);
    assert!(rig.manager.status().await.is_empty());
    assert_eq!(
        rig.take_lines(),
        [
            ("debug".to_owned(), format!("进程 {name} 的资源已清理")),
            ("debug".to_owned(), format!("已注销服务进程: {name}")),
        ]
    );
}

/// `TestForgettingAProcess::test_an_unknown_name_does_nothing`
///
/// A name that was never registered changes nothing, and the process that is registered stays.
#[tokio::test]
async fn forgetting_an_unknown_name_does_nothing() {
    let Started {
        rig, web, watched, ..
    } = started().await;

    rig.manager.forget_process("web_ui_never_started");

    assert_eq!(rig.take_lines(), Vec::<(String, String)>::new());
    assert_eq!(rig.manager.status().await.len(), 1);
    let fate = watched.fates().remove(0);
    assert!(!fate.is_dropped());
    assert_eq!(web.exited(), None);
}

// ------------------------------------------------------------ cleanup_all with the lease

/// One answer to the release of the lease, and what has to happen to the Web UI process.
struct Release {
    case: &'static str,
    answer: Option<Value>,
    /// Is the process left running?
    left_alone: bool,
}

fn release(case: &'static str, answer: Option<Value>, left_alone: bool) -> Release {
    Release {
        case,
        answer,
        left_alone,
    }
}

/// The answers of `test_a_web_ui_that_others_use_is_left_running`, `test_the_last_user_takes_the_
/// web_ui_down`, `test_no_answer_means_the_old_way` and the five of `test_an_answer_that_makes_no_
/// sense_does_not_keep_the_web_ui`.
fn releases() -> Vec<Release> {
    vec![
        release("others use it", Some(answer(2, false)), true),
        release("the last user", Some(answer(0, true)), false),
        release("no answer", None, false),
        release("leases true", Some(json!({"leases": true})), false),
        release("leases \"2\"", Some(json!({"leases": "2"})), false),
        release("leases -1", Some(json!({"leases": -1})), false),
        release("leases null", Some(json!({"leases": null})), false),
        release("leases 2.5", Some(json!({"leases": 2.5})), false),
    ]
}

/// `TestCleanupAllWithTheLease`: a Web UI that others use is left running, and any other is
/// stopped. The Python test mocks `terminate_process` and the pipes. Here the fake process
/// counts the signals, and it really ends when it gets one.
#[tokio::test]
async fn the_answer_to_the_release_decides_what_happens_to_the_web_ui_process() {
    let mut problems = Problems::default();
    for row in releases() {
        let Started {
            rig, web, watched, ..
        } = started().await;

        rig.manager.cleanup_all(row.answer.as_ref()).await;

        let fate = watched.fates().remove(0);
        let case = row.case;
        problems.same(
            case,
            "signals sent",
            &fate.terminations(),
            &usize::from(!row.left_alone),
        );
        problems.same(case, "kills", &fate.kills(), &0);
        problems.same(
            case,
            "left running",
            &web.exited().is_none(),
            &row.left_alone,
        );
        problems.expect(
            rig.manager.status().await.is_empty(),
            case,
            "the record is gone",
        );
        if row.left_alone {
            problems.expect(fate.is_dropped(), case, "the process object is let go of");
        }
    }
    problems.done("the_answer_to_the_release_decides_what_happens_to_the_web_ui_process");
}

/// `TestCleanupAllWithTheLease::test_the_hooks_run_first_then_the_lease_goes_back_then_the_
/// process_is_dealt_with`
///
/// The hooks of Python are the exit path of the server. `mcp_exit_path.rs` locks that the exit
/// path closes the tasks first and gives the lease back last. This test locks the two steps after
/// it: the lease goes back while the Web UI still runs, and then the process is dealt with. A
/// Web UI that is already gone cannot take a release, so a release that the Web UI saw came first.
#[tokio::test]
async fn the_lease_goes_back_before_the_process_is_dealt_with() {
    let Started { rig, web, .. } = started().await;
    // The keeper notes the lease when it has read the answer, a moment after the Web UI took it.
    settled(1, || web.leases()).await;

    rig.manager.cleanup().await;

    assert_eq!(
        web.count("POST /api/lease/release"),
        1,
        "{:?}",
        web.requests()
    );
    assert_eq!(web.leases(), 0);
    assert_eq!(web.exited(), Some(-15), "then the process got its signal");
}

/// `TestCleanupAllWithTheLease::test_a_manager_without_a_process_still_gives_the_lease_back`
///
/// This process used a Web UI that another process started.
#[tokio::test]
async fn a_manager_without_a_process_still_gives_the_lease_back() {
    let ours = web_ui_with_leases(&answer(1, false));
    let (spawner, rig) = attached_to(&ours);
    rig.ensure().await;
    assert_eq!(settled(1, || ours.lease_calls().len()).await, 1);
    assert!(rig.manager.status().await.is_empty());

    rig.manager.cleanup().await;

    assert_eq!(
        ours.lease_calls(),
        ["POST /api/lease", "POST /api/lease/release"]
    );
    assert!(spawner.launched().is_empty());
}

// ---------------------------------------------------------------------- a real process

/// A provider whose Web UI process is a real `sleep`, with a fake Web UI on the port.
async fn started_as_a_real_process() -> (Rig, Arc<Sleepers>) {
    let fake = FakeSpawner::new(Script::Serve {
        version: Some(OWN.to_owned()),
        exit_when_unused: false,
    });
    let sleepers = Sleepers::beside(&fake);
    let rig = Rig::with_spawner(
        config_for(free_port(), LOCAL, true),
        OWN,
        &fake,
        Arc::clone(&sleepers) as Arc<dyn Spawner>,
        |_| {},
    );
    rig.ensure().await;
    assert_eq!(sleepers.started().len(), 1);
    (rig, sleepers)
}

/// `TestWithARealProcess::test_a_web_ui_that_others_use_keeps_running`
#[tokio::test]
async fn a_real_web_ui_process_that_others_use_keeps_running() {
    let (rig, sleepers) = started_as_a_real_process().await;
    let process = sleepers.started().remove(0);

    rig.manager.cleanup_all(Some(&answer(1, false))).await;

    assert_eq!(locked(&process).poll().expect("poll"), None);
    assert!(rig.manager.status().await.is_empty());
}

/// `TestWithARealProcess::test_the_last_user_stops_it`
#[tokio::test]
async fn a_real_web_ui_process_is_stopped_by_the_last_user() {
    let (rig, sleepers) = started_as_a_real_process().await;
    let process = sleepers.started().remove(0);

    rig.manager.cleanup_all(Some(&answer(0, true))).await;

    assert!(locked(&process).poll().expect("poll").is_some());
    assert!(rig.manager.status().await.is_empty());
}

// ------------------------------------------------------------------ starting the Web UI

/// What the provider launched for a Web UI that it had to start.
async fn launched_for(config: Config) -> Launched {
    let spawner = FakeSpawner::new(Script::serve(OWN));
    let rig = Rig::new(config, OWN, &spawner, |_| {});
    rig.ensure().await;
    spawner.launched().remove(0)
}

/// `TestStartingTheWebUi::test_the_web_ui_is_told_to_exit_when_unused`
#[tokio::test]
async fn the_web_ui_is_told_to_exit_when_unused() {
    let launched = launched_for(config_for(free_port(), LOCAL, true)).await;

    assert!(launched.args.iter().any(|arg| arg == "--exit-when-unused"));
}

/// `TestStartingTheWebUi::test_the_flag_is_a_switch_that_takes_no_value`
///
/// The flag is the last argument, so no value follows it, and the flag before it keeps its own
/// value: the trusted hosts joined by commas, and an empty text for none.
#[tokio::test]
async fn the_flag_is_a_switch_that_takes_no_value() {
    let launched = launched_for(config_for(free_port(), LOCAL, true)).await;
    assert_eq!(
        launched.args.last().map(String::as_str),
        Some("--exit-when-unused")
    );
    assert_eq!(launched.flag("--trusted-hosts"), Some(""));

    let mut config = config_for(free_port(), LOCAL, true);
    config.network_security.trusted_hosts = vec!["a.example".to_owned(), "b.example".to_owned()];
    let launched = launched_for(config).await;
    assert_eq!(
        launched.args.last().map(String::as_str),
        Some("--exit-when-unused")
    );
    assert_eq!(
        launched.flag("--trusted-hosts"),
        Some("a.example,b.example")
    );
}

/// `TestStartingTheWebUi::test_the_process_is_started_in_its_own_session`
///
/// The provider asks for a group of its own. The next test shows what the operating system makes
/// of it.
#[cfg(unix)]
#[tokio::test]
async fn the_process_is_started_in_its_own_session() {
    let launched = launched_for(config_for(free_port(), LOCAL, true)).await;

    assert_eq!(launched.detach, Detach::NewSession);
}

/// `TestStartingTheWebUi::test_the_default_is_this_platform`
#[test]
fn the_default_is_this_platform() {
    let platform = if cfg!(windows) {
        "win32"
    } else {
        std::env::consts::OS
    };

    assert_eq!(Detach::current(), detach_for(platform));
}

/// `TestStartingTheWebUi::test_nothing_else_about_the_call_changed`
///
/// The environment of the child carries the encoding setting. The null input, the null output
/// and the group of its own are what the real spawner makes, so a real process looks at them.
/// `close_fds=True` has no twin: the standard library closes what it opened with the close-on-
/// exec flag, which `docs/rust-rewrite/api/system-host.md` lists as a known difference.
#[tokio::test]
async fn nothing_else_about_the_call_changed() {
    let launched = launched_for(config_for(free_port(), LOCAL, true)).await;
    assert!(launched.env.contains(&(
        "PYTHONIOENCODING".to_owned(),
        "utf-8:backslashreplace".to_owned()
    )));
    assert!(launched.has_log, "the error goes to the log of the Web UI");
}

/// `TestStartingTheWebUi::test_the_process_is_started_in_its_own_session` and
/// `test_nothing_else_about_the_call_changed`, as the operating system sees the process: its
/// input and output are the null device, and it leads a process group of its own.
#[cfg(unix)]
#[test]
fn the_spawner_gives_the_process_null_streams_and_a_group_of_its_own() {
    let dir = tempfile::tempdir().expect("temp dir");
    let log = dir.path().join("report.log");
    let script = concat!(
        "[ /dev/fd/0 -ef /dev/null ] && echo stdin-null >&2; ",
        "[ /dev/fd/1 -ef /dev/null ] && echo stdout-null >&2; ",
        "echo \"group $(ps -o pgid= -p $$ | tr -d ' ')\" >&2",
    );
    let mut child = OsSpawner
        .spawn(Launch {
            program: "/bin/sh".into(),
            args: vec!["-c".into(), script.into()],
            env: vec![("PATH".into(), "/usr/bin:/bin".into())],
            log: Some(File::create(&log).expect("report file")),
            detach: Detach::current(),
        })
        .expect("spawn");
    let pid = child.id();
    let deadline = Instant::now() + Duration::from_secs(10);
    while child.poll().expect("poll").is_none() {
        assert!(Instant::now() < deadline, "the process did not end");
        std::thread::sleep(Duration::from_millis(10));
    }

    let report = std::fs::read_to_string(&log).expect("report");
    assert!(report.contains("stdin-null"), "{report}");
    assert!(report.contains("stdout-null"), "{report}");
    assert!(report.contains(&format!("group {pid}")), "{report}");
}

// ----------------------------------------------------- ensure_web_ui_running takes the lease

/// `TestEnsureWebUiRunningTakesTheLease::test_a_web_ui_that_is_up_gets_the_lease_and_is_not_
/// started`
#[tokio::test]
async fn a_web_ui_that_is_up_gets_the_lease_and_is_not_started() {
    let ours =
        Program::web_ui(&json!({})).with_leases(says(&answer(1, false)), says(&answer(0, true)));
    let (spawner, rig) = attached_to(&ours);

    rig.ensure().await;

    assert_eq!(settled(1, || ours.lease_calls().len()).await, 1);
    assert_eq!(ours.lease_calls(), ["POST /api/lease"]);
    assert!(spawner.launched().is_empty());
    assert_eq!(rig.said().starts(), 0);
}

/// `TestEnsureWebUiRunningTakesTheLease::test_a_web_ui_that_was_just_started_gets_it_after_the_
/// start`
///
/// The lease reaches the Web UI that the start made, so the call of the keeper came after it.
#[tokio::test]
async fn a_web_ui_that_was_just_started_gets_the_lease_after_the_start() {
    let spawner = FakeSpawner::new(Script::serve(OWN));
    let rig = Rig::new(config_for(free_port(), LOCAL, true), OWN, &spawner, |_| {});

    rig.ensure().await;

    assert_eq!(spawner.launched().len(), 1);
    let web = spawner.webs().remove(0);
    wait_until("the lease reached the new Web UI", || web.leases() == 1).await;
    assert_eq!(web.count("POST /api/lease"), 1);
    assert_eq!(rig.said().starts(), 1);
}

/// `TestEnsureWebUiRunningTakesTheLease::test_a_web_ui_that_does_not_start_gets_no_lease`
///
/// The keeper renews every 50 ms, so a keeper that was started would reach a Web UI that comes up
/// on the port afterwards. None does.
#[tokio::test]
async fn a_web_ui_that_does_not_start_gets_no_lease() {
    let port = free_port();
    let spawner = FakeSpawner::new(Script::Exit(3));
    let rig = Rig::with_keeper(
        config_for(port, LOCAL, true),
        OWN,
        &spawner,
        eager_keeper(),
        |_| {},
    );

    let result: Result<Target, WebUiError> = rig.manager.ensure_running().await;
    assert!(result.is_err(), "the start fails");

    let late = Program::web_ui_on(port, &json!({"version": OWN}))
        .with_leases(says(&answer(1, false)), says(&answer(0, true)));
    tokio::time::sleep(Duration::from_millis(500)).await;
    assert_eq!(late.lease_calls(), Vec::<String>::new());
}

/// `TestEnsureWebUiRunningTakesTheLease::test_another_program_on_the_port_gets_no_lease`
///
/// The four programs of the Python list: a page, JSON of another shape, no JSON, and an
/// "unavailable" that says `ok`. The keeper renews every 50 ms, so a lease would show.
#[tokio::test]
async fn another_program_on_the_port_gets_no_lease() {
    let programs = [
        ("html", 200, b"<!doctype html>".to_vec(), Some("text/html")),
        ("other-json", 200, br#"{"hello": "world"}"#.to_vec(), JSON),
        ("no-json", 200, b"not json".to_vec(), JSON),
        ("unavailable", 503, br#"{"status": "ok"}"#.to_vec(), JSON),
    ];
    let mut problems = Problems::default();
    for (case, status, body, kind) in programs {
        let other = Program::start(status, body, kind)
            .with_leases(says(&answer(1, false)), says(&answer(0, true)));
        let spawner = FakeSpawner::new(Script::Exit(1));
        let rig = Rig::with_keeper(
            config_for(other.port, LOCAL, true),
            OWN,
            &spawner,
            eager_keeper(),
            |_| {},
        );

        let result = rig.manager.ensure_running().await;

        tokio::time::sleep(Duration::from_millis(300)).await;
        problems.expect(result.is_err(), case, "the call fails");
        problems.same(case, "lease calls", &other.lease_calls(), &Vec::new());
        problems.same(case, "processes started", &spawner.launched().len(), &0);
    }
    problems.done("another_program_on_the_port_gets_no_lease");
}

// ---------------------------------------------------------------------- the SIGTERM exit

/// Poll until `probe` finds something.
fn until<T>(within: Duration, what: &str, mut probe: impl FnMut() -> Option<T>) -> T {
    let deadline = Instant::now() + within;
    loop {
        if let Some(found) = probe() {
            return found;
        }
        assert!(Instant::now() < deadline, "{what}");
        std::thread::sleep(Duration::from_millis(50));
    }
}

/// `TestTheSigtermExit::test_the_lease_goes_back_after_the_tasks_are_closed_and_before_the_exit`
///
/// A real server process attached to a Web UI that takes leases. Python gives the lease back and
/// then kills itself with the signal again, so that its parent sees the death by SIGTERM. This
/// server ends with the status that a shell reports for that death, 128 + 15, and the contract
/// harness counts the two as one outcome. The tasks that wait are closed first: the scenario
/// `mcp_signal_term_open_task` and `mcp_exit_path.rs` lock that.
#[test]
fn a_sigterm_gives_the_lease_back_and_ends_the_server_with_status_143() {
    let room = Room::new(free_port());
    let web = Web::start(room.port, Some(own_version()), true).expect("the Web UI listens");
    let mut mcp = Mcp::start(&room, "stopped", "info");
    mcp.open_and_ask("Stopped by a signal");
    // The fake Web UI takes no task, so the call ends with an error at once.
    mcp.response(2, LONG);
    until(Duration::from_secs(10), "the server took no lease", || {
        (web.leases() == 1).then_some(())
    });
    // The keeper notes the lease when it has read the answer, a moment after the Web UI took it.
    std::thread::sleep(Duration::from_millis(300));
    assert_eq!(web.count("POST /api/lease/release"), 0);

    mcp.signal("TERM");

    let status = mcp.wait(LONG);
    assert_eq!(status.code(), Some(143), "{}", mcp.log_text());
    assert_eq!(
        web.count("POST /api/lease/release"),
        1,
        "{:?}",
        web.requests()
    );
    assert_eq!(web.leases(), 0);
    // It was the last lease, and the fake Web UI was told to end when none is left.
    until(
        Duration::from_secs(10),
        "the Web UI did not end by itself",
        || web.exited(),
    );
}

/// Writes down how many tasks the Web UI had been asked to close when the lease went back.
struct Noting {
    inner: AttachOnly,
    web: Arc<Shared>,
    closes_at_release: Mutex<Vec<usize>>,
}

impl WebUiProvider for Noting {
    fn target(&self) -> Result<Target, WebUiError> {
        self.inner.target()
    }

    fn ensure_running(&self) -> BoxFuture<'_, Result<Target, WebUiError>> {
        self.inner.ensure_running()
    }

    fn release_lease(&self) -> BoxFuture<'_, Option<Value>> {
        locked(&self.closes_at_release).push(locked(&self.web.closed).len());
        self.inner.release_lease()
    }
}

/// `TestTheSigtermExit::test_the_lease_goes_back_even_if_closing_the_tasks_fails`
///
/// The Python close raises. The close of this port fails when the Web UI refuses it, and the exit
/// path goes on to give the lease back after the request was made.
#[tokio::test]
async fn the_lease_goes_back_even_if_closing_the_tasks_fails() {
    let web = MockWebUi::start().await;
    web.answer_close_with(500);
    let mut config = Config::default();
    config.web_ui.port = i64::from(web.port);
    config.web_ui.http_max_retries = 0;
    config.network_security.bind_interface = LOCAL.to_owned();
    let config = Arc::new(ConfigHandle::new(config));
    let env: EnvLookup = Arc::new(|_| None);
    let http = WebClient::new().expect("client");
    let provider = Arc::new(Noting {
        inner: AttachOnly::new(config.clone(), env.clone(), http.clone()).expect("provider"),
        web: Arc::clone(&web.shared),
        closes_at_release: Mutex::new(Vec::new()),
    });
    let target = provider.target().expect("target");
    let service = FeedbackService::new(FeedbackParts {
        provider: provider.clone(),
        http,
        config,
        env,
        notifier: Arc::new(NoNotifier),
        images: Arc::new(PassThrough),
        timings: Timings::default(),
    });
    service.inflight().track("stuck", &target);

    service.shutdown().await;

    assert_eq!(web.closed(), ["stuck"], "the close was tried");
    assert_eq!(service.inflight().len(), 1, "and it failed");
    assert_eq!(
        *locked(&provider.closes_at_release),
        [1],
        "the lease went back after it"
    );
}

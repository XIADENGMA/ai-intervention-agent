//! The replacement of an older Web UI that nobody uses, against the stand-ins of the Python tests.
//!
//! Locks `tests/test_an_older_web_ui_that_nobody_uses_is_replaced.py`. The version rules and the
//! switch value are replayed from the vectors `service_gap_versions` and
//! `service_gap_replace_switch`. This file holds what a vector cannot show: the requests that
//! reach the Web UI, the lines that the provider logs and the processes that it starts.
//!
//! The stand-in is `OldWebUi` of the Python file, on a real port. The provider runs as release
//! `1.10.0` like the Python process (`ManagedWebUi::with_version`), and the Web UIs report the
//! releases that the tests name. Python stubs `start_web_service` and `keep_web_ui_lease`. Here
//! the start runs against a fake spawner, and a call of the keeper is a lease call that reaches
//! the Web UI. A start is the line `Web UI 未运行，正在启动...`, which the provider writes just
//! before it calls the start. The real start looks at the Web UI on the port once more, so a
//! warning of that look is not one of the replacement: tests that want no warning read the lines
//! before the start.

mod service_gap_support;
mod service_support;

use std::sync::Arc;
use std::time::Duration;

use ai_intervention_agent::config::Config;
use ai_intervention_agent::mcp::web_client::Target;
use ai_intervention_agent::service::manager::Replacement;
use ai_intervention_agent::tasks::NewTask;
use ai_intervention_agent::web::{self, AppState};
use serde_json::{Value, json};
use service_gap_support::old_web_ui::{Close, OLD, OWN, OldWebUi, task_list};
use service_gap_support::{Problems, Rig, config_for, eventually, settled, target_on, wait_until};
use service_support::world::{FakeSpawner, Script, free_port};
use tokio::net::TcpListener;

const LOCAL: &str = "127.0.0.1";
const ZEROS: &str = r#"{"total": 0, "pending": 0, "active": 0, "completed": 0}"#;

fn pairs(items: &[(&str, &str)]) -> Vec<(String, String)> {
    items
        .iter()
        .map(|(method, path)| ((*method).to_owned(), (*path).to_owned()))
        .collect()
}

/// A provider of release `1.10.0` on `old`, whose start brings up a Web UI of that release.
fn rig_for(old: &OldWebUi, switch_on: bool) -> Rig {
    let spawner = FakeSpawner::new(Script::serve(OWN));
    Rig::new(
        config_for(old.port, LOCAL, switch_on),
        OWN,
        &spawner,
        |_| {},
    )
}

/// `stays` of the Python file: the Web UI was reused. It was not asked to stop, it still
/// listens, no new one starts, and a lease call reached it.
async fn stays(problems: &mut Problems, case: &str, old: &OldWebUi, rig: &Rig) {
    problems.same(case, "closes asked", &old.closes_asked(), &0);
    problems.expect(old.listening(), case, "it stopped listening");
    problems.same(case, "starts", &rig.said().starts(), &0);
    problems.expect(
        rig.spawner.launched().is_empty(),
        case,
        "a process was started",
    );
    problems.expect(
        eventually(|| old.lease_calls() >= 1).await,
        case,
        "no lease call reached the Web UI",
    );
}

// ------------------------------------------------------------------ an idle older Web UI

/// `TestAnIdleOlderWebUiIsReplaced::test_it_is_asked_to_stop_and_a_web_ui_of_this_release_starts`
#[tokio::test]
async fn an_idle_older_web_ui_is_asked_to_stop_and_one_of_this_release_starts() {
    let old = OldWebUi::start();
    let rig = rig_for(&old, true);

    rig.ensure().await;

    assert_eq!(
        old.requests(),
        pairs(&[
            ("GET", "/api/health"), // the identity check
            ("GET", "/api/health"), // the last look at the release
            ("GET", "/api/tasks"),  // the last look at the tasks
            ("POST", "/api/close"),
        ])
    );
    assert!(!old.listening());
    let said = rig.said();
    assert_eq!(said.starts(), 1);
    let launched = rig.spawner.launched();
    assert_eq!(launched.len(), 1);
    assert_eq!(
        launched[0].flag("--port"),
        Some(old.port.to_string().as_str())
    );
    let new = Arc::clone(&rig.spawner.webs()[0]);
    assert_eq!(
        settled(1, || new.count("POST /api/lease")).await,
        1,
        "keep is called once"
    );
    assert_eq!(said.warnings_before_start(), Vec::<String>::new());
}

/// `TestAnIdleOlderWebUiIsReplaced::test_the_log_says_what_happened_and_why`
#[tokio::test]
async fn the_log_says_what_happened_and_why() {
    let old = OldWebUi::start();
    let rig = rig_for(&old, true);

    rig.ensure().await;

    let infos = rig.said().infos();
    let stopping: Vec<&String> = infos
        .iter()
        .filter(|line| line.contains("停掉它"))
        .collect();
    assert_eq!(stopping.len(), 1);
    assert!(stopping[0].contains(OLD) && stopping[0].contains(OWN));
    assert!(stopping[0].contains(&old.port.to_string()));
    assert!(infos.iter().any(|line| line.contains("已退出")));
}

/// `TestAnIdleOlderWebUiIsReplaced::test_the_new_web_ui_takes_the_port_and_is_not_touched_again`
///
/// Python starts a stand-in on the port, and its requests are one health check. The real start
/// waits for the health of the new Web UI, so more than one health request reaches it. The
/// assertion is the same: nothing but health checks, no question about tasks and no close.
#[tokio::test]
async fn the_new_web_ui_takes_the_port_and_is_not_touched_again() {
    let old = OldWebUi::start();
    let rig = rig_for(&old, true);

    rig.ensure().await;
    rig.ensure().await;

    let webs = rig.spawner.webs();
    assert_eq!(webs.len(), 1);
    let replacement = Arc::clone(&webs[0]);
    assert_eq!(replacement.port, old.port);
    let asked: Vec<String> = replacement
        .requests()
        .into_iter()
        .filter(|request| request != "POST /api/lease")
        .collect();
    assert!(
        !asked.is_empty() && asked.iter().all(|request| request == "GET /api/health"),
        "{asked:?}"
    );
    assert_eq!(replacement.count("POST /api/close"), 0);
    assert_eq!(rig.spawner.launched().len(), 1, "one start in all");
    assert_eq!(
        settled(2, || replacement.count("POST /api/lease")).await,
        2,
        "keep is called twice"
    );
}

/// `TestAnIdleOlderWebUiIsReplaced::test_the_host_names_that_reach_a_web_ui_of_this_computer`
#[tokio::test]
async fn the_host_names_that_reach_a_web_ui_of_this_computer() {
    let mut problems = Problems::default();
    for host in ["127.0.0.1", "localhost", "0.0.0.0"] {
        let old = OldWebUi::start();
        let spawner = FakeSpawner::new(Script::serve(OWN));
        let rig = Rig::new(config_for(old.port, host, true), OWN, &spawner, |_| {});

        rig.ensure().await;

        problems.same(host, "closes asked", &old.closes_asked(), &1);
        problems.same(host, "starts", &rig.said().starts(), &1);
    }
    problems.done("hosts of this computer");
}

/// `TestAnIdleOlderWebUiIsReplaced::test_any_release_older_than_this_process_counts`
#[tokio::test]
async fn any_release_older_than_this_process_counts() {
    let old = OldWebUi::start().with_version(Some(json!("0.9.0")));
    let rig = rig_for(&old, true);

    rig.ensure().await;

    assert_eq!(old.closes_asked(), 1);
}

// --------------------------------------------------------------------- what is left alone

/// The versions of `TestAWebUiThatIsNotOlderIsNotEvenAskedAboutItsTasks`. `None` is a health
/// answer without a `version`.
fn versions_that_are_not_older() -> Vec<(String, Option<Value>)> {
    let named = |text: &str, value: Option<Value>| (text.to_owned(), value);
    vec![
        named("OWN", Some(json!(OWN))),
        named("'1.10'", Some(json!("1.10"))),
        named("'1.10.0rc1'", Some(json!("1.10.0rc1"))),
        named("'1.11.0'", Some(json!("1.11.0"))),
        named("'2.0.0'", Some(json!("2.0.0"))),
        named("None", None),
        named("''", Some(json!(""))),
        named("'unknown'", Some(json!("unknown"))),
        named("'0.0.0+local'", Some(json!("0.0.0+local"))),
        named("'main'", Some(json!("main"))),
        named("12", Some(json!(12))),
        named("['1.9.1']", Some(json!(["1.9.1"]))),
    ]
}

/// `TestAWebUiThatIsNotOlderIsNotEvenAskedAboutItsTasks::test_only_the_identity_check_is_made`
/// (12 versions)
#[tokio::test]
async fn only_the_identity_check_is_made_of_a_web_ui_that_is_not_older() {
    let mut problems = Problems::default();
    for (case, version) in versions_that_are_not_older() {
        let other = OldWebUi::start().with_version(version);
        let rig = rig_for(&other, true);

        rig.ensure().await;

        problems.same(
            &case,
            "requests",
            &other.requests(),
            &pairs(&[("GET", "/api/health")]),
        );
        stays(&mut problems, &case, &other, &rig).await;
    }
    problems.done("a Web UI that is not older");
}

/// `TestAWebUiThatHasATaskIsKeptAndAskedAgainLater::ANSWERS`
fn answers() -> Vec<(&'static str, Vec<u8>)> {
    vec![
        ("one-waiting", task_list(1, &[])),
        (
            "listed-but-counted-as-nothing",
            task_list(1, &[("total", 0), ("pending", 0)]),
        ),
        ("counted-but-not-listed", task_list(0, &[("total", 1)])),
        ("pending", task_list(0, &[("pending", 1)])),
        ("shown", task_list(0, &[("active", 1)])),
        (
            "answered-not-yet-forgotten",
            task_list(0, &[("completed", 1)]),
        ),
        (
            "three-shown",
            task_list(3, &[("pending", 0), ("active", 3)]),
        ),
    ]
}

/// `TestAWebUiThatHasATaskIsKeptAndAskedAgainLater::test_it_is_reused_and_replaced_when_the_tasks_are_gone`
/// (7 answers)
#[tokio::test]
async fn a_web_ui_with_a_task_is_reused_and_replaced_when_the_tasks_are_gone() {
    let mut problems = Problems::default();
    for (case, answer) in answers() {
        let old = OldWebUi::start().with_tasks_answer(200, answer);
        let rig = rig_for(&old, true);

        rig.ensure().await;

        stays(&mut problems, case, &old, &rig).await;
        let warnings = rig.said().warnings();
        problems.same(case, "warnings", &warnings.len(), &1);
        if let Some(line) = warnings.first() {
            problems.expect(line.contains("还有任务没处理完"), case, "does not say busy");
            problems.expect(
                line.contains(OLD) && line.contains(OWN),
                case,
                "names no release",
            );
        }

        old.set_tasks_answer(None);
        rig.ensure().await;

        problems.same(case, "closes asked later", &old.closes_asked(), &1);
        problems.same(case, "starts later", &rig.said().starts(), &1);
        problems.same(case, "warnings later", &rig.said().warnings().len(), &1);
    }
    problems.done("a Web UI that holds a task");
}

/// `TestAWebUiThatHasATaskIsKeptAndAskedAgainLater::test_a_busy_web_ui_is_looked_at_again_with_every_call`
#[tokio::test]
async fn a_busy_web_ui_is_looked_at_again_with_every_call() {
    let old = OldWebUi::start().with_tasks_answer(200, task_list(1, &[]));
    let rig = rig_for(&old, true);

    for _ in 0..3 {
        rig.ensure().await;
    }

    let mut problems = Problems::default();
    problems.same("busy", "task requests", &old.count("GET", "/api/tasks"), &3);
    problems.same("busy", "warnings", &rig.said().warnings().len(), &1);
    stays(&mut problems, "busy", &old, &rig).await;
    problems.done("a busy Web UI");
}

/// `TestAWebUiThatDoesNotAnswerLikeThisWebUiIsKept::UNREADABLE`
fn unreadable() -> Vec<(&'static str, u16, String)> {
    let with = |head: &str, stats: &str| format!("{{{head}\"stats\": {stats}}}");
    let tasks_and = |stats: &str| with(r#""success": true, "tasks": [], "#, stats);
    vec![
        ("no-such-route", 404, String::new()),
        ("server-error", 500, "boom".to_owned()),
        (
            "token-wanted",
            401,
            r#"{"error": "token_required"}"#.to_owned(),
        ),
        ("empty", 200, String::new()),
        ("html", 200, "<html><body>hello</body></html>".to_owned()),
        ("a-list", 200, "[]".to_owned()),
        ("null", 200, "null".to_owned()),
        ("no-success-flag", 200, with(r#""tasks": [], "#, ZEROS)),
        (
            "success-false",
            200,
            with(r#""success": false, "tasks": [], "#, ZEROS),
        ),
        (
            "success-as-text",
            200,
            with(r#""success": "true", "tasks": [], "#, ZEROS),
        ),
        ("no-tasks", 200, with(r#""success": true, "#, ZEROS)),
        (
            "tasks-not-a-list",
            200,
            with(r#""success": true, "tasks": {}, "#, ZEROS),
        ),
        (
            "no-stats",
            200,
            r#"{"success": true, "tasks": []}"#.to_owned(),
        ),
        (
            "stats-not-a-dict",
            200,
            r#"{"success": true, "tasks": [], "stats": []}"#.to_owned(),
        ),
        (
            "a-count-is-missing",
            200,
            tasks_and(r#"{"total": 0, "pending": 0, "active": 0}"#),
        ),
        (
            "a-count-is-text",
            200,
            tasks_and(r#"{"total": "0", "pending": 0, "active": 0, "completed": 0}"#),
        ),
        (
            "a-count-is-null",
            200,
            tasks_and(r#"{"total": null, "pending": 0, "active": 0, "completed": 0}"#),
        ),
        (
            "a-count-is-a-bool",
            200,
            tasks_and(r#"{"total": false, "pending": 0, "active": 0, "completed": 0}"#),
        ),
        (
            "a-count-is-a-float",
            200,
            tasks_and(r#"{"total": 0.0, "pending": 0, "active": 0, "completed": 0}"#),
        ),
    ]
}

/// `TestAWebUiThatDoesNotAnswerLikeThisWebUiIsKept::test_it_is_reused_with_the_usual_warning`
/// (19 answers)
#[tokio::test]
async fn a_web_ui_that_does_not_answer_like_this_web_ui_is_kept() {
    let answers = unreadable();
    assert_eq!(answers.len(), 19);
    let mut problems = Problems::default();
    for (case, status, body) in answers {
        let old = OldWebUi::start().with_tasks_answer(status, body);
        let rig = rig_for(&old, true);

        rig.ensure().await;

        stays(&mut problems, case, &old, &rig).await;
        let warnings = rig.said().warnings();
        problems.same(case, "warnings", &warnings.len(), &1);
        if let Some(line) = warnings.first() {
            problems.expect(!line.contains("还有任务没处理完"), case, "says busy");
            problems.expect(
                line.contains(OLD) && line.contains(OWN) && line.contains("lsof"),
                case,
                "does not name both releases and the way to stop it",
            );
        }
    }
    problems.done("answers of /api/tasks that are not this Web UI");
}

// --------------------------------------------------------------- the last look before the stop

/// `TestTheLastLookBeforeTheStop::test_a_web_ui_that_says_another_release_then_is_not_stopped`
#[tokio::test]
async fn a_web_ui_that_says_another_release_then_is_not_stopped() {
    let old = OldWebUi::start();
    old.set_health_answers(vec![(200, Some(json!(OLD))), (200, Some(json!(OWN)))]);
    let rig = rig_for(&old, true);

    rig.ensure().await;

    assert_eq!(old.count("GET", "/api/tasks"), 0);
    assert_eq!(old.closes_asked(), 0);
    assert!(old.listening());
    // Nothing is left to stop: the caller carries on as with no Web UI.
    assert_eq!(rig.said().starts(), 1);
    assert_eq!(rig.said().warnings_before_start(), Vec::<String>::new());
}

/// `TestTheLastLookBeforeTheStop::test_a_web_ui_that_is_gone_is_not_asked_anything_more`
#[tokio::test]
async fn a_web_ui_that_is_gone_is_not_asked_anything_more() {
    let old = OldWebUi::start();
    old.stop_after_health_requests(1);
    let rig = rig_for(&old, true);

    rig.ensure().await;

    assert_eq!(old.count("GET", "/api/tasks"), 0);
    assert_eq!(old.closes_asked(), 0);
    assert_eq!(rig.said().starts(), 1);
}

/// `TestTheLastLookBeforeTheStop::test_a_web_ui_that_fails_the_second_look_is_kept` (500, 503)
#[tokio::test]
async fn a_web_ui_that_fails_the_second_look_is_kept() {
    let mut problems = Problems::default();
    for status in [500_u16, 503] {
        let case = format!("status {status}");
        let old = OldWebUi::start();
        old.set_health_answers(vec![(200, Some(json!(OLD))), (status, None)]);
        let rig = rig_for(&old, true);

        rig.ensure().await;

        problems.same(&case, "task requests", &old.count("GET", "/api/tasks"), &0);
        stays(&mut problems, &case, &old, &rig).await;
        let warnings = rig.said().warnings();
        problems.same(&case, "warnings", &warnings.len(), &1);
        problems.expect(
            warnings.first().is_some_and(|line| line.contains(OLD)),
            &case,
            "does not name the release",
        );
    }
    problems.done("a second look that fails");
}

// ----------------------------------------------------- refuses, or stays: reused, asked once

/// `TestAWebUiThatRefusesOrStaysIsReusedOnceAndNotAskedAgain::test_a_refused_stop_is_reported_and_not_repeated`
/// (403, 404, 500)
#[tokio::test]
async fn a_refused_stop_is_reported_and_not_repeated() {
    let mut problems = Problems::default();
    for status in [403_u16, 404, 500] {
        let case = format!("status {status}");
        let old = OldWebUi::start().with_close(Close::Answer(status));
        let rig = rig_for(&old, true);

        for _ in 0..3 {
            rig.ensure().await;
        }

        problems.same(&case, "closes asked", &old.closes_asked(), &1);
        problems.expect(old.listening(), &case, "it stopped listening");
        problems.same(&case, "starts", &rig.said().starts(), &0);
        problems.same(&case, "keeps", &settled(3, || old.lease_calls()).await, &3);
        let warnings = rig.said().warnings();
        let refused: Vec<&String> = warnings
            .iter()
            .filter(|line| line.contains("拒绝了停止请求"))
            .collect();
        problems.same(&case, "refusals", &refused.len(), &1);
        problems.expect(
            refused
                .first()
                .is_some_and(|line| line.contains(&format!("HTTP {status}"))),
            &case,
            "does not name the status",
        );
        problems.expect(
            warnings
                .iter()
                .any(|line| line.contains(OLD) && line.contains("lsof")),
            &case,
            "no warning that names the release and the way to stop it",
        );
    }
    problems.done("a refused stop");
}

/// `TestAWebUiThatRefusesOrStaysIsReusedOnceAndNotAskedAgain::test_a_web_ui_that_does_not_go_away_is_reported_and_not_asked_again`
///
/// Python shortens the wait to 0.6 seconds, and so does this test.
#[tokio::test]
async fn a_web_ui_that_does_not_go_away_is_reported_and_not_asked_again() {
    let old = OldWebUi::start().that_stays_on_close();
    let spawner = FakeSpawner::new(Script::serve(OWN));
    let rig = Rig::new(config_for(old.port, LOCAL, true), OWN, &spawner, |timing| {
        timing.replace_exit_wait = Duration::from_millis(600);
    });

    rig.ensure().await;
    rig.ensure().await;

    assert_eq!(old.closes_asked(), 1);
    assert!(old.listening());
    assert_eq!(rig.said().starts(), 0);
    assert_eq!(settled(2, || old.lease_calls()).await, 2);
    let silent = rig
        .said()
        .warnings()
        .iter()
        .filter(|line| line.contains("没有退出"))
        .count();
    assert_eq!(silent, 1);
}

/// `TestAWebUiThatRefusesOrStaysIsReusedOnceAndNotAskedAgain::test_another_port_is_tried_on_its_own`
#[tokio::test]
async fn another_port_is_tried_on_its_own() {
    let refuses = OldWebUi::start().with_close(Close::Answer(403));
    let listens_on = OldWebUi::start();
    let rig = rig_for(&refuses, true);

    rig.ensure().await;
    rig.use_config(config_for(listens_on.port, LOCAL, true));
    rig.ensure().await;

    assert_eq!(refuses.closes_asked(), 1);
    assert_eq!(listens_on.closes_asked(), 1);
    assert!(!listens_on.listening());
}

/// `TestAWebUiThatRefusesOrStaysIsReusedOnceAndNotAskedAgain::test_a_stop_request_that_times_out_keeps_the_web_ui`
///
/// Python gives the manager a client whose `post` raises a timeout. Here the stand-in is too slow
/// to answer the request to close, which the provider gives half a second.
#[tokio::test]
async fn a_stop_request_that_times_out_keeps_the_web_ui() {
    let old = OldWebUi::start()
        .with_close(Close::Slow(Duration::from_secs(3)))
        .that_stays_on_close();
    let rig = rig_for(&old, true);

    let outcome = rig
        .manager
        .replace_older_web_ui(&target_on(LOCAL, old.port), OLD)
        .await;

    assert_eq!(outcome, Replacement::Kept);
    assert!(old.listening());
}

/// `TestAWebUiThatRefusesOrStaysIsReusedOnceAndNotAskedAgain::test_nothing_that_goes_wrong_reaches_the_caller`
///
/// Python makes the creation of the client fail. The provider owns its client, so the failures
/// that remain are a connection that is cut in the middle of the request to close and a version
/// that cannot be read. Both end as "kept", and neither raises.
#[tokio::test]
async fn nothing_that_goes_wrong_reaches_the_caller() {
    let old = OldWebUi::start().with_close(Close::Cut);
    let rig = rig_for(&old, true);

    let cut = rig
        .manager
        .replace_older_web_ui(&target_on(LOCAL, old.port), OLD)
        .await;
    assert_eq!(cut, Replacement::Kept);
    assert_eq!(old.closes_asked(), 1);
    assert!(old.listening());

    let unreadable = rig
        .manager
        .replace_older_web_ui(&target_on(LOCAL, free_port()), &"9".repeat(4301))
        .await;
    assert_eq!(unreadable, Replacement::Kept);
}

// ----------------------------------------------------------- only a Web UI of this computer

/// A target that the provider takes for `host`, whose requests go to `old` on the loopback. The
/// provider decides by the name of the host and sends to the address, so a host that is let
/// through shows itself as requests at the stand-in. Python counts the clients that it makes.
fn target_named(host: &str, old: &OldWebUi) -> Target {
    let mut target = target_on(LOCAL, old.port);
    target.host = host.to_owned();
    target.target_host = host.to_owned();
    target
}

/// `TestOnlyAWebUiOnThisComputerIsStopped::test_another_address_is_not_ours_to_stop` (6 hosts)
#[tokio::test]
async fn another_address_is_not_ours_to_stop() {
    let spawner = FakeSpawner::new(Script::Exit(1));
    let mut problems = Problems::default();
    for host in [
        "192.0.2.7",
        "10.1.2.3",
        "192.168.10.5",
        "example.com",
        "fe80::1",
        "2001:db8::1",
    ] {
        let old = OldWebUi::start();
        let rig = Rig::new(config_for(old.port, LOCAL, true), OWN, &spawner, |_| {});

        let outcome = rig
            .manager
            .replace_older_web_ui(&target_named(host, &old), OLD)
            .await;

        problems.same(host, "outcome", &outcome, &Replacement::Kept);
        problems.same(host, "requests", &old.requests(), &Vec::new());
    }
    problems.done("addresses of other computers");
}

/// `TestOnlyAWebUiOnThisComputerIsStopped::test_these_hosts_are_this_computer` (6 hosts)
///
/// Python reads `asked == [host]`: a client was made, so the guard let the host through. Here a
/// host that the guard rejects is `Kept`, and a host that it lets through is `Replaced`. The
/// provider probes the port by the name of the host before it sends anything. The stand-in
/// listens on `127.0.0.1` only, so `127.0.0.2` and `::1` find nothing there and are `Replaced`
/// at once, without a request. The other four reach the stand-in, which is asked to stop.
#[tokio::test]
async fn these_hosts_are_this_computer() {
    let spawner = FakeSpawner::new(Script::Exit(1));
    let mut problems = Problems::default();
    for (host, reaches_the_stand_in) in [
        ("127.0.0.1", true),
        ("127.0.0.2", false),
        ("localhost", true),
        ("::1", false),
        ("0.0.0.0", true),
        ("::", true),
    ] {
        let old = OldWebUi::start();
        let rig = Rig::new(config_for(old.port, LOCAL, true), OWN, &spawner, |_| {});

        let outcome = rig
            .manager
            .replace_older_web_ui(&target_named(host, &old), OLD)
            .await;

        problems.same(host, "outcome", &outcome, &Replacement::Replaced);
        problems.same(
            host,
            "closes asked",
            &old.closes_asked(),
            &usize::from(reaches_the_stand_in),
        );
    }
    problems.done("addresses of this computer");
}

/// `TestOnlyAWebUiOnThisComputerIsStopped::test_a_release_that_is_not_older_never_reaches_the_network`
#[tokio::test]
async fn a_release_that_is_not_older_never_reaches_the_network() {
    let spawner = FakeSpawner::new(Script::Exit(1));
    let mut problems = Problems::default();
    for theirs in [OWN, "1.11.0", "", "unknown", "main"] {
        let old = OldWebUi::start();
        let rig = Rig::new(config_for(old.port, LOCAL, true), OWN, &spawner, |_| {});

        let outcome = rig
            .manager
            .replace_older_web_ui(&target_on(LOCAL, old.port), theirs)
            .await;

        problems.same(theirs, "outcome", &outcome, &Replacement::Kept);
        problems.same(theirs, "requests", &old.requests(), &Vec::new());
    }
    problems.done("releases that are not older");
}

// ------------------------------------------------------------------ calls that run together

/// `TestCallsThatRunTogether::test_two_calls_at_once_stop_the_web_ui_once`
#[tokio::test]
async fn two_calls_at_once_stop_the_web_ui_once() {
    let old = OldWebUi::start();
    let rig = rig_for(&old, true);
    let target = target_on(LOCAL, old.port);

    let (first, second) = tokio::join!(
        rig.manager.replace_older_web_ui(&target, OLD),
        rig.manager.replace_older_web_ui(&target, OLD),
    );

    assert_eq!(
        (first, second),
        (Replacement::Replaced, Replacement::Replaced)
    );
    assert_eq!(old.closes_asked(), 1);
    assert!(!old.listening());
}

/// `TestCallsThatRunTogether::test_a_call_that_comes_after_the_stop_finds_nothing_left_to_stop`
#[tokio::test]
async fn a_call_that_comes_after_the_stop_finds_nothing_left_to_stop() {
    let old = OldWebUi::start();
    let rig = rig_for(&old, true);
    let target = target_on(LOCAL, old.port);

    let first = rig.manager.replace_older_web_ui(&target, OLD).await;
    let second = rig.manager.replace_older_web_ui(&target, OLD).await;

    assert_eq!(
        (first, second),
        (Replacement::Replaced, Replacement::Replaced)
    );
    assert_eq!(old.closes_asked(), 1);
}

// ------------------------------------------------------------------------------ the switch

/// `TestTheSwitchOff::test_the_old_web_ui_is_reused_and_nothing_is_asked_about_its_tasks`
#[tokio::test]
async fn with_the_switch_off_nothing_is_asked_about_the_tasks() {
    let old = OldWebUi::start();
    let rig = rig_for(&old, false);

    rig.ensure().await;

    let mut problems = Problems::default();
    stays(&mut problems, "off", &old, &rig).await;
    problems.same(
        "off",
        "requests",
        &old.requests(),
        &pairs(&[("GET", "/api/health")]),
    );
    problems.done("the switch off");
}

/// `TestTheSwitchOff::test_the_warning_names_the_key_and_both_releases`
#[tokio::test]
async fn the_warning_names_the_key_and_both_releases() {
    let old = OldWebUi::start();
    let rig = rig_for(&old, false);

    rig.ensure().await;

    let warnings = rig.said().warnings();
    assert_eq!(warnings.len(), 1, "{warnings:?}");
    let line = &warnings[0];
    assert!(line.contains("web_ui.replace_older_web_ui"));
    assert!(line.contains("false") && line.contains("true"));
    assert!(line.contains(OLD) && line.contains(OWN));
}

/// `TestTheSwitchOff::test_the_warning_comes_once_however_often_the_tools_are_called`
#[tokio::test]
async fn the_warning_comes_once_however_often_the_tools_are_called() {
    let old = OldWebUi::start();
    let rig = rig_for(&old, false);

    for _ in 0..4 {
        rig.ensure().await;
    }

    assert_eq!(rig.said().warnings().len(), 1);
    assert_eq!(old.requests(), pairs(&[("GET", "/api/health"); 4]));
    assert_eq!(settled(4, || old.lease_calls()).await, 4);
}

/// `TestTheSwitchOff::test_a_busy_web_ui_is_not_asked_about_its_tasks_either`
#[tokio::test]
async fn a_busy_web_ui_is_not_asked_about_its_tasks_either() {
    let old = OldWebUi::start().with_tasks_answer(200, task_list(2, &[]));
    let rig = rig_for(&old, false);

    rig.ensure().await;

    assert_eq!(old.count("GET", "/api/tasks"), 0);
    let warnings = rig.said().warnings();
    assert_eq!(warnings.len(), 1, "{warnings:?}");
    assert!(warnings[0].contains("web_ui.replace_older_web_ui"));
    assert!(!warnings[0].contains("还有任务没处理完"));
}

/// `TestTheSwitchOff::test_the_try_of_the_port_is_not_used_up`
#[tokio::test]
async fn the_try_of_the_port_is_not_used_up() {
    let old = OldWebUi::start();
    let rig = rig_for(&old, false);

    rig.ensure().await;
    rig.ensure().await;
    assert_eq!(old.closes_asked(), 0);

    rig.use_config(config_for(old.port, LOCAL, true));
    rig.ensure().await;

    assert_eq!(old.closes_asked(), 1);
    assert_eq!(rig.said().starts(), 1);
}

/// `TestTheSwitchOff::test_a_web_ui_that_is_not_older_gets_the_warning_it_always_got` (6 versions)
#[tokio::test]
async fn a_web_ui_that_is_not_older_gets_the_warning_it_always_got() {
    let versions: Vec<(&str, Option<Value>)> = vec![
        ("OWN", Some(json!(OWN))),
        ("'1.11.0'", Some(json!("1.11.0"))),
        ("None", None),
        ("'unknown'", Some(json!("unknown"))),
        ("'main'", Some(json!("main"))),
        ("''", Some(json!(""))),
    ];
    let mut problems = Problems::default();
    for (case, version) in versions {
        let old = OldWebUi::start().with_version(version);
        let rig = rig_for(&old, false);

        rig.ensure().await;

        stays(&mut problems, case, &old, &rig).await;
        problems.same(
            case,
            "requests",
            &old.requests(),
            &pairs(&[("GET", "/api/health")]),
        );
        problems.expect(
            rig.said()
                .warnings()
                .iter()
                .all(|line| !line.contains("replace_older_web_ui")),
            case,
            "a warning names the switch",
        );
    }
    problems.done("a Web UI that is not older, switch off");
}

/// `TestTheSwitchOnIsTheDefault::test_an_idle_older_web_ui_is_replaced_without_any_setting`
///
/// The configuration here is the default one with a host and a port, which is what
/// `WebUIConfig(host=..., port=...)` is in Python.
#[tokio::test]
async fn an_idle_older_web_ui_is_replaced_without_any_setting() {
    assert!(Config::default().web_ui.replace_older_web_ui);
    let old = OldWebUi::start();
    let spawner = FakeSpawner::new(Script::serve(OWN));
    let mut config = Config::default();
    config.web_ui.port = i64::from(old.port);
    config.network_security.bind_interface = LOCAL.to_owned();
    let rig = Rig::new(config, OWN, &spawner, |_| {});

    rig.ensure().await;

    assert_eq!(old.closes_asked(), 1);
    assert_eq!(rig.said().starts(), 1);
}

// ------------------------------------------------------------- the real routes of the Web UI

/// The Web UI of this crate on a real port, with a queue of its own. Python serves the Flask app
/// with `make_server`, and `/api/close` stops that server and not the test process.
struct RealWebUi {
    port: u16,
    state: AppState,
    server: tokio::task::JoinHandle<anyhow::Result<()>>,
}

impl RealWebUi {
    async fn start() -> Self {
        let listener = TcpListener::bind((LOCAL, 0)).await.expect("bind");
        let port = listener.local_addr().expect("address").port();
        let state = AppState::for_tests_on(LOCAL, port, Config::default());
        let server = tokio::spawn(web::serve(state.clone(), listener));
        Self {
            port,
            state,
            server,
        }
    }

    /// Does the server still run? The port says nothing here: the Web UI that replaces this one
    /// takes the same port.
    fn listening(&self) -> bool {
        !self.server.is_finished()
    }

    /// The server needs a moment to end after it answered `/api/close`. Python stops its server
    /// inside the request, so there the end is immediate.
    async fn ended(&self) -> bool {
        eventually(|| self.server.is_finished()).await
    }

    async fn finish(self) {
        self.state.shutdown_server();
        let _ = tokio::time::timeout(Duration::from_secs(10), self.server).await;
    }
}

/// A provider of release `99.0.0` on the real Web UI, which reports the release of this build.
fn rig_for_real(real: &RealWebUi) -> Rig {
    let spawner = FakeSpawner::new(Script::serve("99.0.0"));
    Rig::new(
        config_for(real.port, LOCAL, true),
        "99.0.0",
        &spawner,
        |_| {},
    )
}

/// `TestTheRealWebUiAnswersInTheShapeThatIsRelied::test_an_idle_real_web_ui_of_an_older_release_is_replaced`
#[tokio::test]
async fn an_idle_real_web_ui_of_an_older_release_is_replaced() {
    let real = RealWebUi::start().await;
    let rig = rig_for_real(&real);

    rig.ensure().await;

    assert!(real.ended().await, "the real Web UI still runs");
    assert_eq!(rig.said().starts(), 1);
    assert_eq!(rig.said().warnings_before_start(), Vec::<String>::new());
    real.finish().await;
}

/// `TestTheRealWebUiAnswersInTheShapeThatIsRelied::test_a_real_web_ui_with_a_waiting_task_is_kept`
#[tokio::test]
async fn a_real_web_ui_with_a_waiting_task_is_kept() {
    let real = RealWebUi::start().await;
    real.state
        .tasks
        .add_task(NewTask::new("waiting", "a question"))
        .expect("the task fits");
    let rig = rig_for_real(&real);

    rig.ensure().await;

    assert!(real.listening());
    assert_eq!(rig.said().starts(), 0);
    let warnings = rig.said().warnings();
    assert_eq!(warnings.len(), 1, "{warnings:?}");
    assert!(warnings[0].contains("还有任务没处理完"));
    real.finish().await;
}

/// `TestTheRealWebUiAnswersInTheShapeThatIsRelied::test_a_real_web_ui_that_was_just_answered_is_kept_until_it_forgets`
#[tokio::test]
async fn a_real_web_ui_that_was_just_answered_is_kept_until_it_forgets() {
    let real = RealWebUi::start().await;
    real.state
        .tasks
        .add_task(NewTask::new("answered", "a question"))
        .expect("the task fits");
    let answer = json!({"user_input": "yes"})
        .as_object()
        .expect("an object")
        .clone();
    real.state
        .tasks
        .complete_task("answered", answer)
        .expect("the task takes the answer");
    let rig = rig_for_real(&real);

    rig.ensure().await;

    assert!(real.listening());
    assert_eq!(rig.said().starts(), 0);
    real.finish().await;
}

/// `TestTheRealWebUiAnswersInTheShapeThatIsRelied::test_a_real_web_ui_of_this_release_is_left_alone`
///
/// The provider here runs as the release of this build, which is the release that the real Web UI
/// reports.
#[tokio::test]
async fn a_real_web_ui_of_this_release_is_left_alone() {
    let real = RealWebUi::start().await;
    let spawner = FakeSpawner::new(Script::Exit(1));
    let rig = Rig::new(
        config_for(real.port, LOCAL, true),
        ai_intervention_agent::service::version::own_version(),
        &spawner,
        |_| {},
    );

    rig.ensure().await;

    assert!(real.listening());
    assert_eq!(rig.said().starts(), 0);
    assert_eq!(rig.said().warnings(), Vec::<String>::new());
    wait_until("the lease call", || real.state.leases.live_count() == 1).await;
    real.finish().await;
}

// ------------------------------------------------------------ the guides and the template

fn repo_file(path: &str) -> String {
    let root = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../..");
    std::fs::read_to_string(root.join(path)).unwrap_or_else(|error| panic!("{path}: {error}"))
}

/// The guides wrap their lines in the middle of a sentence, so the text is compared without any
/// white space.
fn without_white_space(text: &str) -> String {
    text.split_whitespace().collect()
}

/// `TestTheGuidesSayWhatTheCodeDoes::test_the_guide_names_the_rule` (2 guides)
#[test]
fn the_guides_name_the_rule() {
    let guides: [(&str, [&str; 5]); 2] = [
        (
            "docs/troubleshooting.md",
            [
                "the MCP server stops it and starts one of its own release",
                "holds no task",
                "A Web UI that you started by hand counts too",
                "Each MCP process does this at most once per port",
                "Set `web_ui.replace_older_web_ui = false` to turn this off",
            ],
        ),
        (
            "docs/troubleshooting.zh-CN.md",
            [
                "MCP 服务会停掉它，再起一个自己这个版本的",
                "没有任何任务",
                "你手动启动的 Web UI 也算",
                "每个 MCP 进程对同一个端口最多这样换一次",
                "要关掉这个行为，设置 `web_ui.replace_older_web_ui = false`",
            ],
        ),
    ];
    let mut problems = Problems::default();
    for (path, sentences) in guides {
        let text = without_white_space(&repo_file(path));
        for sentence in sentences {
            problems.expect(
                text.contains(&without_white_space(sentence)),
                path,
                &format!("does not say: {sentence}"),
            );
        }
    }
    problems.done("the troubleshooting guides");
}

/// `TestTheGuidesSayWhatTheCodeDoes::test_the_configuration_guide_lists_the_key_twice` (2 guides)
///
/// Once for when an edit takes effect, once in the table of the `web_ui` keys.
#[test]
fn the_configuration_guide_lists_the_key_twice() {
    let mut problems = Problems::default();
    for path in ["docs/configuration.md", "docs/configuration.zh-CN.md"] {
        let times = repo_file(path).matches("replace_older_web_ui").count();
        problems.same(path, "mentions of the key", &times, &2);
    }
    problems.done("the configuration guides");
}

/// `TestTheSwitchComesFromTheFile::test_the_template_names_the_key_with_the_default_of_the_code`
#[test]
fn the_template_names_the_key_with_the_default_of_the_code() {
    assert!(repo_file("config.toml.default").contains("\nreplace_older_web_ui = true\n"));
    assert!(Config::default().web_ui.replace_older_web_ui);
}

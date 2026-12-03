//! What counts as this Web UI, against the programs of the Python tests.
//!
//! Locks `tests/test_web_ui_identity_check_r856.py` (98 cases). The Python tests start a program
//! on a port of the loopback that answers `GET /api/health` with a canned answer. They look at it
//! with the sync check (`health_check_service`) and with the async one (`ensure_web_ui_running`
//! with the start stubbed). Here the sync check is `ManagedWebUi::health_check_service` and the
//! async check is `ensure_running` against a fake spawner. A start is the line that the provider
//! logs just before it calls the start, as in the other `service_gap_*` files.
//!
//! The real start looks at the port once more before it says that the port is taken. The Python
//! stub hides that look, so the tests that count requests count it.

mod service_gap_support;
mod service_support;

use ai_intervention_agent::mcp::web_client::WebClient;
use ai_intervention_agent::mcp::webui::WebUiProvider;
use ai_intervention_agent::service::client::Checks;
use ai_intervention_agent::service::version::{HealthNotes, own_version};
use serde_json::{Value, json};
use service_gap_support::program::{Program, ok_body};
use service_gap_support::real_web_ui::RealWebUi;
use service_gap_support::{Problems, Rig, config_for, target_on};
use service_support::world::{FakeSpawner, Script};
use service_support::{MANAGER, capture_lines, taken};

/// The release that the Python tests give the process (`OWN_VERSION`).
const OWN_VERSION: &str = "1.8.12";
const LOCAL: &str = "127.0.0.1";
const HTML_PAGE: &[u8] = b"<!doctype html><html><body><div id=app></div></body></html>";
const JSON: Option<&str> = Some("application/json");

type Requests = Vec<(String, String)>;

/// `count` requests of `GET /api/health`.
fn looks(count: usize) -> Requests {
    vec![("GET".to_owned(), "/api/health".to_owned()); count]
}

/// `set(requests)` of the Python tests, as a sorted list.
fn distinct(mut requests: Requests) -> Requests {
    requests.sort();
    requests.dedup();
    requests
}

/// One answer of the table `ANSWERS`.
struct Row {
    name: &'static str,
    status: u16,
    body: Vec<u8>,
    kind: Option<&'static str>,
    /// Is it this Web UI?
    ours: bool,
}

fn row(
    name: &'static str,
    status: u16,
    body: impl Into<Vec<u8>>,
    kind: Option<&'static str>,
    ours: bool,
) -> Row {
    Row {
        name,
        status,
        body: body.into(),
        kind,
        ours,
    }
}

/// `ANSWERS` of the Python file: the 23 things that can answer `GET /api/health`.
fn answers() -> Vec<Row> {
    vec![
        row("ours-every-version", 200, ok_body(&json!({})), JSON, true),
        row(
            "ours-with-version",
            200,
            ok_body(&json!({"version": OWN_VERSION})),
            JSON,
            true,
        ),
        row(
            "ours-with-extra-keys",
            200,
            ok_body(&json!({"uptime": 3})),
            JSON,
            true,
        ),
        row(
            "ours-wrong-content-type",
            200,
            ok_body(&json!({})),
            Some("text/plain"),
            true,
        ),
        row("dev-server-html", 200, HTML_PAGE, Some("text/html"), false),
        row("plain-ok", 200, b"OK", Some("text/plain"), false),
        row("empty", 200, b"", None, false),
        row(
            "another-json-shape",
            200,
            br#"{"healthy": true}"#,
            JSON,
            false,
        ),
        row("status-missing", 200, b"{}", JSON, false),
        row("status-not-ok", 200, br#"{"status": "error"}"#, JSON, false),
        row(
            "status-other-case",
            200,
            br#"{"status": "OK"}"#,
            JSON,
            false,
        ),
        row("status-is-true", 200, br#"{"status": true}"#, JSON, false),
        row("json-list", 200, br#"["ok"]"#, JSON, false),
        row("json-string", 200, br#""ok""#, JSON, false),
        row("json-null", 200, b"null", JSON, false),
        row("json-number", 200, b"1", JSON, false),
        row("broken-json", 200, br#"{"status": "#, JSON, false),
        row("not-utf8", 200, b"\xff\xfe\x00", JSON, false),
        row("ok-body-but-503", 503, ok_body(&json!({})), JSON, false),
        row("ok-body-but-404", 404, ok_body(&json!({})), JSON, false),
        row("ok-body-but-301", 301, ok_body(&json!({})), JSON, false),
        row("plain-404", 404, b"", None, false),
        row("plain-500", 500, b"boom", Some("text/plain"), false),
    ]
}

/// A provider on `port` that thinks it runs release `own`. The fake spawner is never meant to
/// launch anything in these tests, and a test that sees a launch says so.
fn rig_for(port: u16, own: &str) -> Rig {
    let spawner = FakeSpawner::new(Script::Exit(1));
    Rig::new(config_for(port, LOCAL, true), own, &spawner, |_| {})
}

/// `_sync_says_running`.
async fn sync_says_running(rig: &Rig, port: u16) -> bool {
    rig.manager
        .health_check_service(&target_on(LOCAL, port))
        .await
}

/// `_async_says_running`: `ensure_web_ui_running` returned without trying to start a Web UI. A
/// foreign program ends the call in `port_in_use`, which is not what is asked here.
async fn async_says_running(rig: &Rig) -> bool {
    let before = rig.said().starts();
    let _ = rig.manager.ensure_running().await;
    rig.said().starts() == before
}

/// `warned()`: the WARNING lines logged so far.
fn warned(rig: &Rig) -> Vec<String> {
    rig.said().warnings()
}

/// `_about_health`: the lines that report another program answering `/api/health`.
fn about_health(lines: &[String]) -> Vec<String> {
    lines
        .iter()
        .filter(|line| line.contains("/api/health"))
        .cloned()
        .collect()
}

fn repo_file(path: &str) -> String {
    let root = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../..");
    std::fs::read_to_string(root.join(path)).unwrap_or_else(|error| panic!("{path}: {error}"))
}

/// The version of the project, which `get_project_version()` reads from the package of Python.
fn project_version() -> String {
    repo_file("pyproject.toml")
        .lines()
        .find_map(|line| line.strip_prefix("version = \"")?.strip_suffix('"'))
        .expect("a version in pyproject.toml")
        .to_owned()
}

// ----------------------------------------------------------------- what counts as this Web UI

#[test]
fn the_table_is_the_one_of_the_python_file() {
    let rows = answers();
    assert_eq!(rows.len(), 23);
    assert_eq!(rows.iter().filter(|row| row.ours).count(), 4);
    let mut names: Vec<&str> = rows.iter().map(|row| row.name).collect();
    names.sort_unstable();
    names.dedup();
    assert_eq!(names.len(), 23, "an answer is named twice");
}

/// `TestWhatCountsAsThisWebUI::test_the_sync_check` (23 answers)
#[tokio::test]
async fn the_sync_check() {
    let mut problems = Problems::default();
    for row in answers() {
        let other = Program::start(row.status, row.body.clone(), row.kind);
        let rig = rig_for(other.port, OWN_VERSION);

        let verdict = sync_says_running(&rig, other.port).await;

        problems.same(row.name, "the verdict", &verdict, &row.ours);
        problems.same(row.name, "the requests", &other.requests(), &looks(1));
    }
    problems.done("the sync check");
}

/// `TestWhatCountsAsThisWebUI::test_the_async_check` (23 answers)
///
/// A Web UI that is ours is looked at once. Python stubs the start, so a program that is not ours
/// is looked at once there too. The real start looks again, before it names the port as taken.
#[tokio::test]
async fn the_async_check() {
    let mut problems = Problems::default();
    for row in answers() {
        let other = Program::start(row.status, row.body.clone(), row.kind);
        let rig = rig_for(other.port, OWN_VERSION);

        let verdict = async_says_running(&rig).await;

        problems.same(row.name, "the verdict", &verdict, &row.ours);
        let want = if row.ours { looks(1) } else { looks(2) };
        problems.same(row.name, "the requests", &other.requests(), &want);
        problems.same(
            row.name,
            "the launched processes",
            &rig.spawner.launched().len(),
            &0,
        );
    }
    problems.done("the async check");
}

/// `TestWhatCountsAsThisWebUI::test_both_checks_agree_and_say_so_once` (23 answers)
#[tokio::test]
async fn both_checks_agree_and_say_so_once() {
    let mut problems = Problems::default();
    for row in answers() {
        let other = Program::start(row.status, row.body.clone(), row.kind);
        let rig = rig_for(other.port, OWN_VERSION);

        let sync_verdict = sync_says_running(&rig, other.port).await;
        let async_verdict = async_says_running(&rig).await;

        problems.same(row.name, "the sync verdict", &sync_verdict, &row.ours);
        problems.same(row.name, "the async verdict", &async_verdict, &row.ours);
        // Only "200, but not us" is news. A plain error status is the existing failure path.
        let foreign_answer = row.status == 200 && !row.ours;
        problems.same(
            row.name,
            "the lines about /api/health",
            &about_health(&warned(&rig)).len(),
            &usize::from(foreign_answer),
        );
    }
    problems.done("both checks");
}

// ------------------------------------------------------------ another program is reported once

/// `TestAnotherProgramIsReportedOnce::test_the_line_names_the_port_and_what_answered`
#[tokio::test]
async fn the_line_names_the_port_and_what_answered() {
    let dev_server = Program::start(200, HTML_PAGE, Some("text/html"));
    let rig = rig_for(dev_server.port, OWN_VERSION);

    assert!(!sync_says_running(&rig, dev_server.port).await);

    let lines = about_health(&warned(&rig));
    assert_eq!(lines.len(), 1, "{lines:?}");
    assert!(lines[0].contains(&dev_server.port.to_string()));
    assert!(lines[0].contains("<!doctype html>"));
    assert!(lines[0].contains("web_ui.port"));
}

/// `TestAnotherProgramIsReportedOnce::test_a_long_answer_is_cut_and_an_empty_one_is_called_empty`
#[tokio::test]
async fn a_long_answer_is_cut_and_an_empty_one_is_called_empty() {
    let chatty = Program::start(200, vec![b'x'; 5000], Some("text/plain"));
    let silent = Program::start(200, b"", None);
    let rig = rig_for(chatty.port, OWN_VERSION);

    sync_says_running(&rig, chatty.port).await;
    sync_says_running(&rig, silent.port).await;

    let lines = about_health(&warned(&rig));
    assert_eq!(lines.len(), 2, "{lines:?}");
    let (long_line, empty_line) = (&lines[0], &lines[1]);
    assert!(long_line.contains(&"x".repeat(80)));
    assert!(!long_line.contains(&"x".repeat(81)));
    assert!(long_line.contains('…'));
    assert!(empty_line.contains("空响应体"));
}

/// `TestAnotherProgramIsReportedOnce::test_every_tool_call_does_not_add_a_line`
#[tokio::test]
async fn every_tool_call_does_not_add_a_line() {
    let dev_server = Program::start(200, HTML_PAGE, Some("text/html"));
    let rig = rig_for(dev_server.port, OWN_VERSION);

    for _ in 0..3 {
        sync_says_running(&rig, dev_server.port).await;
        async_says_running(&rig).await;
    }

    assert_eq!(about_health(&warned(&rig)).len(), 1);
}

/// `TestAnotherProgramIsReportedOnce::test_another_port_is_reported_again`
#[tokio::test]
async fn another_program_on_another_port_is_reported_again() {
    let first = Program::start(200, HTML_PAGE, Some("text/html"));
    let second = Program::start(200, HTML_PAGE, Some("text/html"));
    let rig = rig_for(first.port, OWN_VERSION);

    sync_says_running(&rig, first.port).await;
    sync_says_running(&rig, second.port).await;

    let lines = about_health(&warned(&rig));
    assert_eq!(lines.len(), 2, "{lines:?}");
    assert!(lines[0].contains(&first.port.to_string()));
    assert!(lines[1].contains(&second.port.to_string()));
}

// ---------------------------------------------------- another version is reported, not refused

/// `TestAnotherVersionIsReportedNotRefused::test_the_line_names_both_versions_and_the_way_out`
#[tokio::test]
async fn the_line_names_both_versions_and_the_way_out() {
    let old = Program::web_ui(&json!({"version": "1.7.0"}));
    let rig = rig_for(old.port, OWN_VERSION);

    assert!(sync_says_running(&rig, old.port).await);

    let lines = warned(&rig);
    assert_eq!(lines.len(), 1, "{lines:?}");
    assert!(lines[0].contains("1.7.0"));
    assert!(lines[0].contains(OWN_VERSION));
    assert!(lines[0].contains(&old.port.to_string()));
    assert!(lines[0].contains("lsof"));
    assert!(lines[0].contains("web_ui.port"));
}

/// `TestAnotherVersionIsReportedNotRefused::test_once_per_port_however_many_calls`
#[tokio::test]
async fn the_version_is_reported_once_per_port_however_many_calls() {
    let old = Program::web_ui(&json!({"version": "1.7.0"}));
    let rig = rig_for(old.port, OWN_VERSION);

    for _ in 0..3 {
        assert!(sync_says_running(&rig, old.port).await);
        assert!(async_says_running(&rig).await);
    }

    assert_eq!(warned(&rig).len(), 1, "{:?}", warned(&rig));
}

/// `TestAnotherVersionIsReportedNotRefused::test_another_port_is_reported_again`
#[tokio::test]
async fn the_version_on_another_port_is_reported_again() {
    let first = Program::web_ui(&json!({"version": "1.7.0"}));
    let second = Program::web_ui(&json!({"version": "1.7.0"}));
    let rig = rig_for(first.port, OWN_VERSION);

    sync_says_running(&rig, first.port).await;
    sync_says_running(&rig, second.port).await;

    assert_eq!(warned(&rig).len(), 2);
}

/// `TestAnotherVersionIsReportedNotRefused::test_a_third_version_on_the_same_port_is_reported_again`
#[test]
fn a_third_version_on_the_same_port_is_reported_again() {
    let http = WebClient::new().expect("client");
    let notes = HealthNotes::new();
    let checks = Checks {
        http: &http,
        notes: &notes,
        own_version: OWN_VERSION,
    };
    let target = target_on(LOCAL, 18856);

    let (lines, guard) = capture_lines(&[MANAGER]);
    checks.warn_if_other_version(&target, &json!("1.7.0"), None);
    checks.warn_if_other_version(&target, &json!("1.7.0"), None);
    checks.warn_if_other_version(&target, &json!("1.6.0"), None);
    drop(guard);

    let lines: Vec<String> = taken(&lines)
        .as_array()
        .expect("lines")
        .iter()
        .filter(|line| line[0] == "warning")
        .map(|line| line[1].as_str().expect("text").to_owned())
        .collect();
    assert_eq!(lines.len(), 2, "{lines:?}");
    assert!(lines[0].contains("1.7.0"));
    assert!(lines[1].contains("1.6.0"));
}

/// `TestAnotherVersionIsReportedNotRefused::test_these_say_nothing` (8 bodies)
#[tokio::test]
async fn these_versions_say_nothing() {
    let bodies: [(&str, Value); 8] = [
        ("old-web-ui-without-version", json!({})),
        ("same-version", json!({"version": OWN_VERSION})),
        ("null", json!({"version": null})),
        ("number", json!({"version": 12})),
        ("list", json!({"version": ["1.7.0"]})),
        ("empty", json!({"version": ""})),
        ("unknown", json!({"version": "unknown"})),
        ("source-checkout", json!({"version": "0.0.0+local"})),
    ];
    let mut problems = Problems::default();
    for (name, extra) in bodies {
        let other = Program::web_ui(&extra);
        let rig = rig_for(other.port, OWN_VERSION);

        problems.expect(
            sync_says_running(&rig, other.port).await,
            name,
            "the sync check refused it",
        );
        problems.expect(
            async_says_running(&rig).await,
            name,
            "the async check tried to start one",
        );
        problems.same(name, "the warnings", &warned(&rig), &Vec::new());
    }
    problems.done("the versions that say nothing");
}

/// `TestAnotherVersionIsReportedNotRefused::test_a_local_version_that_cannot_be_read_says_nothing`
#[tokio::test]
async fn a_local_version_that_cannot_be_read_says_nothing() {
    let other = Program::web_ui(&json!({"version": "1.7.0"}));
    let rig = rig_for(other.port, "");

    assert!(sync_says_running(&rig, other.port).await);

    assert_eq!(warned(&rig), Vec::<String>::new());
}

/// `TestAnotherVersionIsReportedNotRefused::test_the_local_version_is_read_once_from_the_installed_package`
/// and `::test_a_package_that_is_not_installed_has_no_version`
///
/// Python reads the release of the installed package once, and a package that is not installed has
/// none. A build knows its release, so it is read at compile time and never missing. The
/// silence for a release that is missing is the test above.
#[test]
fn the_local_version_is_the_version_of_the_package() {
    assert_eq!(own_version(), project_version());
    assert!(!own_version().is_empty());
}

// ------------------------------------------------------------ a foreign program blocks the start

/// `TestAForeignProgramBlocksTheStart::test_ensure_web_ui_running_raises_port_in_use`
///
/// The error that the call returns carries the message and not the code, so the code is told by
/// the sentence that only `port_in_use` has.
#[tokio::test]
async fn ensure_web_ui_running_raises_port_in_use() {
    let dev_server = Program::start(200, HTML_PAGE, Some("text/html"));
    let rig = rig_for(dev_server.port, OWN_VERSION);

    let Err(error) = rig.manager.ensure_running().await else {
        panic!("a foreign program holds the port, and the call went on");
    };

    assert!(error.message.contains(&dev_server.port.to_string()));
    assert!(
        error
            .message
            .contains("已被占用（health-check 未识别为本服务）")
    );
    assert!(error.message.contains("lsof"));
    assert!(!dev_server.requests().is_empty());
    assert_eq!(distinct(dev_server.requests()), looks(1));
    assert_eq!(
        rig.spawner.launched().len(),
        0,
        "a Web UI process was started"
    );
}

/// `TestAForeignProgramBlocksTheStart::test_start_web_service_does_not_call_it_already_running`
///
/// The start is not a public call here. The call that reaches it finds the program foreign, so the
/// start has to decide on its own that nothing runs: it must not say "already running", and it
/// must end in the error of a taken port.
#[tokio::test]
async fn the_start_does_not_call_a_foreign_program_already_running() {
    let dev_server = Program::start(200, HTML_PAGE, Some("text/html"));
    let rig = rig_for(dev_server.port, OWN_VERSION);

    let Err(error) = rig.manager.ensure_running().await else {
        panic!("a foreign program holds the port, and the call went on");
    };

    assert!(error.message.contains("已被占用"));
    let lines = rig.take_lines();
    assert!(
        lines
            .iter()
            .all(|(_, text)| !text.contains("Web 服务已在运行")),
        "{lines:?}"
    );
    assert!(
        lines
            .iter()
            .any(|(level, text)| level == "error" && text.contains("已被占用")),
        "{lines:?}"
    );
    assert_eq!(rig.spawner.launched().len(), 0);
}

/// `TestAForeignProgramBlocksTheStart::test_this_web_ui_on_the_port_is_left_alone`
///
/// Python calls the call and then the start on a Web UI that is ours. Here the call looks at it
/// once and goes on. A second program shows the start: it answers 503 to the first look and says
/// that it is ours to the second, and the start must call it running.
#[tokio::test]
async fn this_web_ui_on_the_port_is_left_alone() {
    let ours = Program::web_ui(&json!({"version": OWN_VERSION}));
    let rig = rig_for(ours.port, OWN_VERSION);
    rig.manager
        .ensure_running()
        .await
        .expect("a Web UI of ours runs");
    assert_eq!(rig.spawner.launched().len(), 0);
    assert_eq!(distinct(ours.requests()), looks(1));

    let late = Program::start(503, ok_body(&json!({})), JSON).then(
        200,
        ok_body(&json!({"version": OWN_VERSION})),
        JSON,
    );
    let rig = rig_for(late.port, OWN_VERSION);
    rig.manager
        .ensure_running()
        .await
        .expect("the start finds it running");
    assert_eq!(rig.spawner.launched().len(), 0);
    assert_eq!(distinct(late.requests()), looks(1));
    assert!(
        rig.take_lines()
            .iter()
            .any(|(level, text)| level == "info" && text.starts_with("Web 服务已在运行")),
        "the start did not call it running"
    );
}

// ----------------------------------------------------------------------- the real Web UI

/// `TestTheRealWebUI::test_health_carries_the_status_and_the_version`
#[tokio::test]
async fn health_carries_the_status_and_the_version() {
    let real = RealWebUi::start().await;
    let http = WebClient::new().expect("client");

    let reply = http
        .health(&target_on(LOCAL, real.port))
        .await
        .expect("an answer");

    assert_eq!(reply.status, 200);
    assert_eq!(
        reply.json(),
        Some(json!({"status": "ok", "version": project_version()}))
    );
    real.finish().await;
}

/// `TestTheRealWebUI::test_it_passes_both_checks_without_a_warning`
///
/// The provider runs as the release of this build, the one that the real Web UI reports.
#[tokio::test]
async fn the_real_web_ui_passes_both_checks_without_a_warning() {
    let real = RealWebUi::start().await;
    let rig = rig_for(real.port, own_version());

    assert!(sync_says_running(&rig, real.port).await);
    assert!(async_says_running(&rig).await);

    assert_eq!(warned(&rig), Vec::<String>::new());
    real.finish().await;
}

/// `TestTheRealWebUI::test_a_different_local_version_is_noticed_on_the_real_thing`
#[tokio::test]
async fn a_different_local_version_is_noticed_on_the_real_thing() {
    let real = RealWebUi::start().await;
    let rig = rig_for(real.port, "99.0.0");

    assert!(sync_says_running(&rig, real.port).await);

    let lines = warned(&rig);
    assert_eq!(lines.len(), 1, "{lines:?}");
    assert!(lines[0].contains(&project_version()));
    assert!(lines[0].contains("99.0.0"));
    real.finish().await;
}

// ---------------------------------------------------------------- the troubleshooting guide

/// The text of a guide before its second section (`re.split(r"^## 2\. ", ...)[0]`).
fn port_in_use_section(text: &str) -> &str {
    text.find("\n## 2. ").map_or(text, |at| &text[..=at])
}

/// `" ".join(section.split())`
fn one_line(text: &str) -> String {
    text.split_whitespace().collect::<Vec<_>>().join(" ")
}

/// `TestTheTroubleshootingGuideSaysHowItIsRecognised::test_the_port_in_use_section_names_the_health_answer`
/// (2 guides)
#[test]
fn the_port_in_use_section_names_the_health_answer() {
    let mut problems = Problems::default();
    for guide in ["docs/troubleshooting.md", "docs/troubleshooting.zh-CN.md"] {
        let text = repo_file(guide);
        let section = port_in_use_section(&text);
        problems.expect(section.contains("/api/health"), guide, "no /api/health");
        problems.expect(
            section.contains(r#"{"status": "ok"}"#),
            guide,
            "no health answer",
        );
    }
    problems.done("the troubleshooting guides");
}

/// `TestTheTroubleshootingGuideSaysHowItIsRecognised::test_the_port_in_use_section_says_another_version_is_reused`
/// (2 guides)
#[test]
fn the_port_in_use_section_says_another_version_is_reused() {
    let guides = [
        (
            "docs/troubleshooting.md",
            "Every other Web UI of another version is reused, and the MCP server logs one `WARNING`",
        ),
        (
            "docs/troubleshooting.zh-CN.md",
            "其余情况下 MCP 服务会继续使用它，并记一次 `WARNING`",
        ),
    ];
    let mut problems = Problems::default();
    for (guide, said) in guides {
        let text = repo_file(guide);
        let section = one_line(port_in_use_section(&text));
        problems.expect(
            section.contains(said),
            guide,
            &format!("does not say: {said}"),
        );
    }
    problems.done("the troubleshooting guides");
}

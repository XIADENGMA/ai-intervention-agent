//! `tests/test_web_ui_routes_system.py` at the level of the crate.
//!
//! The Python file patches the editor search, `Popen`, `shutil.which` and the base URL resolvers
//! and then looks at one answer. Here the machine is a temporary tree with fake programs on a
//! `PATH` of its own, and a launcher that records the command instead of starting it. Where the
//! Python test patches a function to return something, the setup of the tree makes the real code
//! return the same thing. The assertion is the one of the Python test. No test starts an editor.
//!
//! Locks, by the name of the Python test (the class is in front of the name where two classes
//! share one):
//!
//! - open-config-file: `test_non_loopback_request_returns_403`, `test_invalid_path_type_returns_400`,
//!   `test_unresolvable_path_returns_400`, `test_path_outside_allowlist_returns_403`,
//!   `test_default_path_with_detected_editor_returns_200`, `test_no_editor_falls_back_to_system_opener`,
//!   `test_no_editor_no_system_fallback_returns_500`, `test_unknown_editor_param_falls_back_to_auto_detect`,
//!   `test_explicit_editor_in_allowlist_used`, `test_explicit_system_editor_uses_fallback_directly`,
//!   `test_popen_oserror_returns_500`, `test_popen_filenotfound_returns_500`,
//!   `test_no_allowed_paths_returns_400`, `test_default_target_does_not_exist_returns_400`,
//!   `test_explicit_editor_not_in_path_falls_back_to_auto_detect`
//! - open-config-file/info: the three tests of `TestOpenConfigFileInfoEndpoint`
//! - helpers: `test_resolve_loopback_ips_covers_v4_and_v6`,
//!   `test_detect_default_editor_respects_env_override`,
//!   `test_detect_default_editor_skips_invalid_env`,
//!   `test_resolve_allowed_paths_includes_default_template`,
//!   `test_system_open_command_returns_argv_or_none`
//! - network-base-url-status: the four tests that need no injected exception
//! - health: `test_healthy_when_all_checks_pass`, `test_degraded_when_recent_errors_seen`,
//!   `test_unhealthy_when_subsystem_check_fails`, `test_payload_carries_no_sensitive_fields`
//! - recent-logs: the six tests that need no injected exception
//!
//! The two tests named `test_internal_exception_returns_500` make a resolver or the log ring raise.
//! A Rust function of the same job cannot raise, so no request reaches that answer. See
//! `docs/rust-rewrite/api/gap-system.md`.

#![cfg(unix)]

mod gap_system_support;
#[path = "system_host_support/rig.rs"]
mod rig;
mod system_host_support;

use std::time::{Duration, Instant};

use ai_intervention_agent::logging;
use ai_intervention_agent::web::system_health::{
    HealthInputs, HostDetails, RecentErrorsCheck, TaskQueueCheck, health_report,
    notification_summary,
};
use ai_intervention_agent::web::system_host::editor::OPEN_WITH_VARIABLE;
use ai_intervention_agent::web::system_host::{
    EditorLauncher, LaunchError, ProcessLauncher, RecordingLauncher,
};
use gap_system_support::turn;
use rig::{Reply, Rig, Setup};
use serde_json::{Value, json};
use system_host_support::Tree;

const OPEN: &str = "/api/system/open-config-file";
const INFO: &str = "/api/system/open-config-file/info";
const STATUS: &str = "/api/system/network-base-url-status";
const HEALTH: &str = "/api/system/health";
const LOGS: &str = "/api/system/recent-logs";

fn at(rig: &Rig, rel: &str) -> String {
    rig.tree.path(rel).to_string_lossy().into_owned()
}

async fn open(rig: &Rig, body: &Value) -> Reply {
    rig.local("POST", OPEN, &body.to_string()).await
}

fn error_of(reply: &Reply) -> String {
    reply.json()["error"]
        .as_str()
        .expect("an error text")
        .to_lowercase()
}

/// A machine whose `bin` directory holds exactly these programs, as the Python tests make
/// `shutil.which` find one name and no other.
fn machine(programs: &[&str]) -> Setup<'static> {
    let mut files = serde_json::Map::new();
    for name in programs {
        files.insert(format!("bin/{name}"), json!(["#!/bin/sh\n", "755"]));
    }
    files.insert("config/config.toml".to_owned(), json!(["", "644"]));
    files.insert(
        "templates/config.toml.default".to_owned(),
        json!(["# template\n", "644"]),
    );
    Setup {
        template: Some("templates/config.toml.default"),
        tree: Some(json!({
            "dirs": ["work", "home", "bin_empty"],
            "files": files,
            "links": {},
        })),
        ..Setup::default()
    }
}

// ---------------------------------------------------------------- POST open-config-file

#[tokio::test]
async fn test_non_loopback_request_returns_403() {
    let rig = Setup::default().build();
    let reply = rig.remote("POST", OPEN, &[], "{}").await;
    assert_eq!(reply.status, 403);
    assert_eq!(reply.json()["success"], false);
    assert!(error_of(&reply).contains("loopback"));
    assert!(rig.launcher.calls().is_empty());
}

#[tokio::test]
async fn test_invalid_path_type_returns_400() {
    let rig = Setup::default().build();
    let reply = open(&rig, &json!({"path": 12345})).await;
    assert_eq!(reply.status, 400);
    assert!(error_of(&reply).contains("string"));
}

#[tokio::test]
async fn test_unresolvable_path_returns_400() {
    let rig = Setup::default().build();
    let reply = open(&rig, &json!({"path": "/tmp/with\u{0}null"})).await;
    assert_eq!(reply.status, 400);
    assert!(error_of(&reply).contains("resolve"));
}

#[tokio::test]
async fn test_path_outside_allowlist_returns_403() {
    let rig = Setup::default().build();
    let reply = open(&rig, &json!({"path": "/etc/passwd"})).await;
    assert_eq!(reply.status, 403);
    assert!(error_of(&reply).contains("allow-list"));
    assert!(rig.launcher.calls().is_empty());
}

#[tokio::test]
async fn test_default_path_with_detected_editor_returns_200() {
    let rig = Setup::default().build();
    let reply = open(&rig, &json!({})).await;
    assert_eq!(reply.status, 200);
    let data = reply.json();
    assert_eq!(data["success"], true);
    assert_eq!(data["editor"], "cursor");
    assert!(!data["path"].as_str().expect("a path").is_empty());
    // The first item of the command is the absolute path of the editor.
    let calls = rig.launcher.calls();
    assert_eq!(calls.len(), 1);
    assert_eq!(calls[0][0], at(&rig, "bin/cursor"));
    assert!(calls[0].contains(&"--reuse-window".to_owned()));
}

#[test]
fn the_editor_starts_in_a_group_of_its_own_and_no_shell_reads_its_arguments() {
    // The kwargs of `test_default_path_with_detected_editor_returns_200`: `shell=False` and
    // `start_new_session=True`. Rust asks for a process group instead of a session, which is
    // the difference that the notes list. A script writes the arguments it got and its group.
    let script = concat!(
        "#!/bin/sh\n",
        "here=$(dirname \"$0\")\n",
        "printf '%s\\n' \"$@\" > \"$here/args\"\n",
        "ps -o pgid= -p $$ > \"$here/group.tmp\"\n",
        "mv \"$here/group.tmp\" \"$here/group\"\n",
    );
    let tree = Tree::build(&json!({"dirs": [], "files": {"probe.sh": [script, "755"]}}));
    let command = vec![
        tree.path("probe.sh").to_string_lossy().into_owned(),
        "$(touch hacked)".to_owned(),
        "a b;c".to_owned(),
    ];
    ProcessLauncher.launch(&command).expect("the script starts");

    let done = tree.path("group");
    let deadline = Instant::now() + Duration::from_secs(10);
    while !done.exists() {
        assert!(Instant::now() < deadline, "the script did not finish");
        std::thread::sleep(Duration::from_millis(20));
    }
    let args = std::fs::read_to_string(tree.path("args")).expect("the arguments");
    assert_eq!(args, "$(touch hacked)\na b;c\n");
    assert!(
        !tree.path("hacked").exists(),
        "a shell expanded an argument"
    );

    let child = std::fs::read_to_string(&done).expect("the group of the script");
    let ours = std::process::Command::new("ps")
        .args(["-o", "pgid=", "-p", &std::process::id().to_string()])
        .output()
        .expect("ps runs");
    let ours = String::from_utf8_lossy(&ours.stdout).trim().to_owned();
    assert!(!ours.is_empty());
    assert_ne!(child.trim(), ours, "the editor shares our process group");
}

#[tokio::test]
async fn test_no_editor_falls_back_to_system_opener() {
    // `gio_bin` holds `gio` alone: no editor, one system opener.
    let rig = Setup {
        path: "<root>/gio_bin".to_owned(),
        ..Setup::default()
    }
    .build();
    let reply = open(&rig, &json!({})).await;
    assert_eq!(reply.status, 200);
    assert_eq!(reply.json()["editor"], "system");
    assert_eq!(rig.launcher.calls().len(), 1);
}

#[tokio::test]
async fn test_no_editor_no_system_fallback_returns_500() {
    let rig = Setup {
        path: "<root>/bin_empty".to_owned(),
        ..Setup::default()
    }
    .build();
    let reply = open(&rig, &json!({})).await;
    assert_eq!(reply.status, 500);
    assert!(error_of(&reply).contains("editor"));
    assert!(rig.launcher.calls().is_empty());
}

#[tokio::test]
async fn test_unknown_editor_param_falls_back_to_auto_detect() {
    let rig = machine(&["code"]).build();
    let reply = open(&rig, &json!({"editor": "notepad++"})).await;
    assert_eq!(reply.status, 200);
    assert_eq!(reply.json()["editor"], "code");
}

#[tokio::test]
async fn test_explicit_editor_in_allowlist_used() {
    let rig = machine(&["cursor", "code"]).build();
    let reply = open(&rig, &json!({"editor": "cursor"})).await;
    assert_eq!(reply.status, 200);
    assert_eq!(reply.json()["editor"], "cursor");
    assert_eq!(rig.launcher.calls()[0][0], at(&rig, "bin/cursor"));
}

#[tokio::test]
async fn test_explicit_system_editor_uses_fallback_directly() {
    // Editors are on the `PATH`, and the body still asks for the system opener.
    let rig = Setup::default().build();
    let reply = open(&rig, &json!({"editor": "system"})).await;
    assert_eq!(reply.status, 200);
    assert_eq!(reply.json()["editor"], "system");
    assert_eq!(rig.launcher.calls()[0][0], at(&rig, "bin/xdg-open"));
}

#[tokio::test]
async fn test_popen_oserror_returns_500() {
    let rig = Setup {
        launcher: RecordingLauncher::failing(LaunchError::Failed("Permission denied".to_owned())),
        ..Setup::default()
    }
    .build();
    let reply = open(&rig, &json!({})).await;
    assert_eq!(reply.status, 500);
    let error = reply.json()["error"].as_str().expect("text").to_owned();
    assert!(error.to_lowercase().contains("launch editor"));
    assert!(
        error.to_lowercase().contains("check server logs"),
        "the text must send the operator to the log"
    );
    assert!(!error.contains("Permission denied"), "the detail leaked");
}

#[tokio::test]
async fn test_popen_filenotfound_returns_500() {
    let rig = Setup {
        launcher: RecordingLauncher::failing(LaunchError::NotFound("binary vanished".to_owned())),
        ..Setup::default()
    }
    .build();
    let reply = open(&rig, &json!({})).await;
    assert_eq!(reply.status, 500);
    assert!(error_of(&reply).contains("vanish"));
}

#[tokio::test]
async fn test_no_allowed_paths_returns_400() {
    // No config file and no template: the list of allowed paths is empty.
    let rig = Setup {
        config_file: None,
        template: None,
        ..Setup::default()
    }
    .build();
    let reply = open(&rig, &json!({})).await;
    assert_eq!(reply.status, 400);
    assert_eq!(reply.json()["success"], false);
    assert!(error_of(&reply).contains("config file path"));
    assert!(rig.launcher.calls().is_empty());
}

#[tokio::test]
async fn test_default_target_does_not_exist_returns_400() {
    let rig = Setup::default().build();
    std::fs::remove_file(rig.tree.path("config/config.toml")).expect("remove the config file");
    let reply = open(&rig, &json!({})).await;
    assert_eq!(reply.status, 400);
    assert!(error_of(&reply).contains("does not exist"));
    assert!(
        rig.launcher.calls().is_empty(),
        "a process started for a missing file"
    );
}

#[tokio::test]
async fn test_explicit_editor_not_in_path_falls_back_to_auto_detect() {
    let rig = machine(&["code"]).build();
    let reply = open(&rig, &json!({"editor": "cursor"})).await;
    assert_eq!(reply.status, 200);
    let data = reply.json();
    assert_eq!(data["success"], true);
    assert_eq!(data["editor"], "code");
}

// ---------------------------------------------------------------- GET open-config-file/info

#[tokio::test]
async fn test_info_non_loopback_returns_403() {
    // TestOpenConfigFileInfoEndpoint.test_non_loopback_returns_403
    let rig = Setup::default().build();
    let reply = rig.remote("GET", INFO, &[], "").await;
    assert_eq!(reply.status, 403);
    assert_eq!(reply.json()["success"], false);
}

#[tokio::test]
async fn test_loopback_with_editor_returns_full_info() {
    let rig = machine(&["cursor"]).build();
    let reply = rig.local("GET", INFO, "").await;
    assert_eq!(reply.status, 200);
    let data = reply.json();
    assert_eq!(data["success"], true);
    assert_eq!(data["editor"], "cursor");
    assert_eq!(data["editor_available"], true);
    assert!(data["allowed_paths"].is_array());
    assert!(!data["allowed_paths"].as_array().expect("a list").is_empty());
    assert!(!data["primary_path"].is_null());
}

#[tokio::test]
async fn test_loopback_without_editor_still_succeeds() {
    let rig = Setup {
        path: "<root>/bin_empty".to_owned(),
        ..Setup::default()
    }
    .build();
    let reply = rig.local("GET", INFO, "").await;
    assert_eq!(reply.status, 200);
    let data = reply.json();
    assert_eq!(data["success"], true);
    assert!(data["editor"].is_null());
    assert_eq!(data["editor_available"], false);
}

// ---------------------------------------------------------------- the helpers

#[tokio::test]
async fn test_resolve_loopback_ips_covers_v4_and_v6() {
    // The helper answers with the addresses that count as this computer. The route is where
    // they count: a visitor from either address is let in, and one from the network is not.
    let rig = Setup::default().build();
    for peer in ["127.0.0.1", "::1"] {
        let reply = rig.send("POST", OPEN, peer, &[], "{}").await;
        assert_eq!(reply.status, 200, "{peer}");
    }
    let reply = rig.send("POST", OPEN, "192.168.1.5", &[], "{}").await;
    assert_eq!(reply.status, 403);
}

#[tokio::test]
async fn test_detect_default_editor_respects_env_override() {
    let rig = Setup {
        extra_env: vec![(OPEN_WITH_VARIABLE, "cursor".to_owned())],
        ..machine(&["cursor", "code"])
    }
    .build();
    let reply = open(&rig, &json!({})).await;
    assert_eq!(reply.json()["editor"], "cursor");
    // The editor is the one that the user named, with no `--reuse-window` of ours.
    assert_eq!(
        rig.launcher.calls(),
        vec![vec![at(&rig, "bin/cursor"), at(&rig, "config/config.toml")]]
    );
}

#[tokio::test]
async fn test_detect_default_editor_skips_invalid_env() {
    let rig = Setup {
        extra_env: vec![(OPEN_WITH_VARIABLE, "nonexistent-editor".to_owned())],
        ..machine(&["code"])
    }
    .build();
    let reply = open(&rig, &json!({})).await;
    assert_eq!(reply.status, 200);
    assert_eq!(reply.json()["editor"], "code");
    assert_eq!(rig.launcher.calls()[0][0], at(&rig, "bin/code"));
}

#[tokio::test]
async fn test_resolve_allowed_paths_includes_default_template() {
    let rig = machine(&["cursor"]).build();
    let data = rig.local("GET", INFO, "").await.json();
    let paths: Vec<&str> = data["allowed_paths"]
        .as_array()
        .expect("a list")
        .iter()
        .filter_map(Value::as_str)
        .collect();
    assert!(
        paths
            .iter()
            .any(|path| path.ends_with("config.toml.default")),
        "the template is not allowed: {paths:?}"
    );
}

#[tokio::test]
async fn test_system_open_command_returns_argv_or_none() {
    // The system opener is a command of one or more words, or there is none.
    for (path, platform) in [
        ("<root>/bin", "linux"),
        ("<root>/bin", "darwin"),
        ("<root>/gio_bin", "linux"),
    ] {
        let rig = Setup {
            path: path.to_owned(),
            sys_platform: platform,
            ..Setup::default()
        }
        .build();
        let reply = open(&rig, &json!({"editor": "system"})).await;
        assert_eq!(reply.status, 200, "{path} {platform}");
        let calls = rig.launcher.calls();
        assert_eq!(calls.len(), 1);
        assert!(!calls[0].is_empty());
    }
    let rig = Setup {
        path: "<root>/bin_empty".to_owned(),
        ..Setup::default()
    }
    .build();
    assert_eq!(open(&rig, &json!({"editor": "system"})).await.status, 500);
}

// ---------------------------------------------------------------- network-base-url-status

async fn status_of(setup: Setup<'_>) -> Value {
    let rig = setup.build();
    let reply = rig.local("GET", STATUS, "").await;
    assert_eq!(reply.status, 200);
    reply.json()
}

#[tokio::test]
async fn test_external_safe_url_recommends_ok() {
    let body = status_of(Setup {
        config_text: "[web_ui]\nexternal_base_url = \"http://10.0.0.5:8080\"\n".to_owned(),
        ..Setup::default()
    })
    .await;
    assert_eq!(body["success"], true);
    assert_eq!(body["recommendation"], "ok");
    assert_eq!(body["is_loopback"], false);
    assert_eq!(body["effective_base_url"], "http://10.0.0.5:8080");
}

#[tokio::test]
async fn test_loopback_with_lan_suggestion_recommends_configure() {
    let body = status_of(Setup {
        config_text: "[network_security]\nbind_interface = \"192.0.2.7\"\n".to_owned(),
        ..Setup::default()
    })
    .await;
    assert_eq!(body["recommendation"], "configure_external_base_url");
    assert_eq!(body["is_loopback"], true);
    assert_eq!(
        body["suggested_lan_base_url"],
        format!("http://192.0.2.7:{}", rig::PORT)
    );
}

#[tokio::test]
async fn test_loopback_without_lan_suggestion_recommends_bind_lan() {
    let body = status_of(Setup::default()).await;
    assert_eq!(body["recommendation"], "bind_lan_interface");
    assert_eq!(body["is_loopback"], true);
    assert_eq!(body["suggested_lan_base_url"], "");
}

#[tokio::test]
async fn test_the_port_is_the_one_this_web_ui_listens_on() {
    // The config says 8080. The Web UI listens on another port, and every address that the
    // answer builds uses that one.
    let body = status_of(Setup {
        config_text:
            "[web_ui]\nport = 8080\n\n[network_security]\nbind_interface = \"192.0.2.7\"\n"
                .to_owned(),
        ..Setup::default()
    })
    .await;
    assert_ne!(rig::PORT, 8080);
    assert_eq!(body["port"], rig::PORT);
    let port = format!(":{}", rig::PORT);
    assert!(
        body["effective_base_url"]
            .as_str()
            .expect("text")
            .ends_with(&port)
    );
    assert_eq!(
        body["suggested_lan_base_url"],
        format!("http://192.0.2.7{port}")
    );
}

// ---------------------------------------------------------------- health

const ALLOWED_TOP: [&str; 8] = [
    "status",
    "ts_unix",
    "checks",
    "version",
    "uptime_seconds",
    "config_file_path",
    "build",
    "web_ui_env_overrides",
];

#[tokio::test]
async fn test_healthy_when_all_checks_pass() {
    let _turn = turn().await;
    let rig = Setup::default().build();
    let reply = rig.local("GET", HEALTH, "").await;
    assert_eq!(reply.status, 200);
    let body = reply.json();
    assert_eq!(body["status"], "healthy");
    assert_eq!(body["checks"]["sse_bus"]["ok"], true);
    assert_eq!(body["checks"]["task_queue"]["ok"], true);
    assert_eq!(body["checks"]["recent_errors"]["ok"], true);
}

#[tokio::test]
async fn test_degraded_when_recent_errors_seen() {
    let _turn = turn().await;
    let rig = Setup::default().build();
    logging::global().record_to_ring(logging::ERROR, "tests", "something broke");
    let reply = rig.local("GET", HEALTH, "").await;
    assert_eq!(reply.status, 200);
    let body = reply.json();
    assert_eq!(body["status"], "degraded");
    assert_eq!(body["checks"]["recent_errors"]["count_last_5min"], 1);
}

#[test]
fn test_unhealthy_when_subsystem_check_fails() {
    // The failing source is a typed result, as the vectors of `system_obs_health` feed it.
    let inputs = HealthInputs {
        now: 1_700_000_000.0,
        sse_bus: Err("sse bus crashed".to_owned()),
        task_queue: Ok(TaskQueueCheck {
            total: 0,
            max_tasks: 10,
        }),
        recent_errors: Ok(RecentErrorsCheck {
            count_last_5min: 0,
            buffer_total: 0,
        }),
        notification: notification_summary(&json!({}), 1_700_000_000.0),
        host: HostDetails {
            version: None,
            uptime_seconds: None,
            config_file_path: None,
            web_ui_env_overrides: None,
            build: None,
        },
        authorized: false,
    };
    let (status, body) = health_report(&inputs);
    assert_eq!(status.as_u16(), 503);
    assert_eq!(body["status"], "unhealthy");
    assert_eq!(body["checks"]["sse_bus"]["ok"], false);
    // The other checks are still asked.
    assert_eq!(body["checks"]["task_queue"]["ok"], true);
}

#[tokio::test]
async fn test_payload_carries_no_sensitive_fields() {
    let _turn = turn().await;
    let rig = Setup::default().build();
    let body = rig.local("GET", HEALTH, "").await.json();
    let object = body.as_object().expect("an object");
    for key in object.keys() {
        assert!(
            ALLOWED_TOP.contains(&key.as_str()),
            "an unlisted top-level field: {key}"
        );
    }
    assert!(body["ts_unix"].is_i64() || body["ts_unix"].is_u64());
    if let Some(version) = object.get("version") {
        assert!(version.is_null() || version.is_string());
    }
    if let Some(uptime) = object.get("uptime_seconds") {
        assert!(uptime.is_null() || uptime.is_number());
    }
    if let Some(path) = object.get("config_file_path") {
        assert!(path.is_null() || path.is_string());
    }
    if let Some(build) = object.get("build").filter(|build| !build.is_null()) {
        let mut keys: Vec<&str> = build
            .as_object()
            .expect("an object")
            .keys()
            .map(String::as_str)
            .collect();
        keys.sort_unstable();
        assert_eq!(keys, ["git_branch", "git_commit", "git_dirty"]);
        for (name, value) in build.as_object().expect("an object") {
            assert!(value.is_string(), "build.{name} is not text");
        }
    }
    if let Some(overrides) = object.get("web_ui_env_overrides").filter(|v| !v.is_null()) {
        for (name, value) in overrides.as_object().expect("an object") {
            assert!(
                [
                    "AI_INTERVENTION_AGENT_WEB_UI_HOST",
                    "AI_INTERVENTION_AGENT_WEB_UI_PORT",
                    "AI_INTERVENTION_AGENT_WEB_UI_LANGUAGE",
                ]
                .contains(&name.as_str()),
                "an unlisted override: {name}"
            );
            assert!(value.is_string(), "{name} is not text");
        }
    }
    for (name, check) in body["checks"].as_object().expect("checks") {
        assert!(check.is_object(), "checks[{name}] is not an object");
        assert!(check.get("ok").is_some(), "checks[{name}] has no ok");
    }
}

// ---------------------------------------------------------------- recent-logs

fn messages(reply: &Value) -> Vec<String> {
    reply["entries"]
        .as_array()
        .expect("entries")
        .iter()
        .map(|entry| entry["message"].as_str().expect("text").to_owned())
        .collect()
}

fn fill(count: usize) {
    for n in 0..count {
        logging::global().record_to_ring(logging::WARNING, "tests", &format!("line {n}"));
    }
}

async fn logs(rig: &Rig, query: &str) -> Value {
    let reply = rig.local("GET", &format!("{LOGS}{query}"), "").await;
    assert_eq!(reply.status, 200, "{query}");
    reply.json()
}

#[tokio::test]
async fn test_default_limit_is_50() {
    let _turn = turn().await;
    let rig = Setup::default().build();
    fill(60);
    let body = logs(&rig, "").await;
    assert_eq!(body["success"], true);
    assert_eq!(body["count"], 50);
    // The newest 50 of 60: the oldest ten are cut.
    assert_eq!(messages(&body)[0], "line 10");
    assert_eq!(messages(&body)[49], "line 59");
}

#[tokio::test]
async fn test_default_limit_on_an_empty_ring() {
    // The first half of `test_default_limit_is_50`: nothing logged, nothing listed.
    let _turn = turn().await;
    let rig = Setup::default().build();
    let body = logs(&rig, "").await;
    assert_eq!(body["success"], true);
    assert_eq!(body["count"], 0);
}

#[tokio::test]
async fn test_explicit_limit_is_passed_through() {
    let _turn = turn().await;
    let rig = Setup::default().build();
    fill(60);
    let body = logs(&rig, "?limit=37").await;
    assert_eq!(body["count"], 37);
    assert_eq!(messages(&body)[36], "line 59");
}

#[tokio::test]
async fn test_invalid_limit_falls_back_to_default() {
    let _turn = turn().await;
    let rig = Setup::default().build();
    fill(60);
    assert_eq!(logs(&rig, "?limit=not-a-number").await["count"], 50);
}

#[tokio::test]
async fn test_limit_above_buffer_capacity_falls_back_to_default() {
    let _turn = turn().await;
    let rig = Setup::default().build();
    fill(60);
    let over = logging::RING_MAXLEN + 100;
    assert_eq!(logs(&rig, &format!("?limit={over}")).await["count"], 50);
}

#[tokio::test]
async fn test_zero_limit_falls_back_to_default() {
    let _turn = turn().await;
    let rig = Setup::default().build();
    fill(60);
    assert_eq!(logs(&rig, "?limit=0").await["count"], 50);
}

#[tokio::test]
async fn test_returns_entries_in_payload() {
    let _turn = turn().await;
    let rig = Setup::default().build();
    logging::global().record_to_ring(logging::WARNING, "x", "warn 1");
    logging::global().record_to_ring(logging::ERROR, "y", "err 2");
    let body = logs(&rig, "?limit=2").await;
    assert_eq!(body["count"], 2);
    let entries = body["entries"].as_array().expect("entries");
    let shape = |entry: &Value| {
        (
            entry["level_no"].clone(),
            entry["level_name"].clone(),
            entry["logger_name"].clone(),
            entry["message"].clone(),
        )
    };
    assert_eq!(
        shape(&entries[0]),
        (json!(30), json!("WARNING"), json!("x"), json!("warn 1"))
    );
    assert_eq!(
        shape(&entries[1]),
        (json!(40), json!("ERROR"), json!("y"), json!("err 2"))
    );
    assert!(entries.iter().all(|entry| entry["ts_unix"].is_number()));
}

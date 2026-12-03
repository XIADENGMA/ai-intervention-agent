//! `GET /api/skills` on the app in process, with the trees and the settings of
//! `tests/test_skill_routes_r721.py`.
//!
//! Each test names the Python tests that it locks and makes the same assertion. The locks over the
//! real binary are the scenarios `misc_skills_catalog` and `routes_skills_methods`.

use std::collections::BTreeMap;
use std::fs;
use std::path::Path;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};

use ai_intervention_agent::clock::{Clock, ManualClock};
use ai_intervention_agent::config::sections::validate_section;
use ai_intervention_agent::config::{Config, ConfigHandle};
use ai_intervention_agent::notify::manager::NotificationManager;
use ai_intervention_agent::notify::settings::SettingsHandle;
use ai_intervention_agent::skills::normalize_skill_dirs;
use ai_intervention_agent::tasks::{DEFAULT_MAX_TASKS, TaskQueue};
use ai_intervention_agent::web::hosts::FixedCards;
use ai_intervention_agent::web::state::WebSettings;
use ai_intervention_agent::web::{self, AppState};
use axum::Router;
use routes_support::{Answer, get};
use serde_json::{Value, json};

mod routes_support;

/// A clock that fails when it is told to, as a scan that goes wrong. The skill route is the one
/// reader of the monotonic clock on its path, and it reads it inside the blocking task.
struct FailsOnCue {
    wall: ManualClock,
    armed: AtomicBool,
}

impl Clock for FailsOnCue {
    fn unix_seconds(&self) -> f64 {
        self.wall.unix_seconds()
    }

    fn monotonic_seconds(&self) -> f64 {
        assert!(
            !self.armed.load(Ordering::SeqCst),
            "the scan fails: /Users/secret/path exploded, config store unavailable"
        );
        self.wall.monotonic_seconds()
    }
}

fn app_on(skill_dirs: &[String], clock: Arc<dyn Clock>) -> Router {
    let mut config = Config::default();
    config.feedback.skill_dirs = skill_dirs.to_vec();
    let state = AppState::with_parts(
        "127.0.0.1".to_owned(),
        routes_support::PORT,
        Arc::new(ConfigHandle::new(config)),
        WebSettings::default(),
        clock.clone(),
        Arc::new(FixedCards::default()),
        Arc::new(TaskQueue::new(DEFAULT_MAX_TASKS, None, clock.clone())),
        Arc::new(NotificationManager::new(
            SettingsHandle::default(),
            clock.clone(),
            None,
        )),
    );
    web::app(state)
}

fn app(skill_dirs: &[String]) -> Router {
    app_on(skill_dirs, Arc::new(ManualClock::new(1_700_000_000.0)))
}

fn make_skill(root: &Path, folder: &str, front: &str, body: &str) {
    let path = root.join(folder).join("SKILL.md");
    fs::create_dir_all(path.parent().expect("a parent")).expect("skill folder");
    fs::write(path, format!("---\n{front}\n---\n{body}")).expect("skill file");
}

fn setting(paths: &[&Path]) -> Vec<String> {
    paths
        .iter()
        .map(|path| path.to_string_lossy().into_owned())
        .collect()
}

fn json_of(answer: &Answer) -> Value {
    serde_json::from_str(&answer.text).expect("a JSON answer")
}

/// Locks `test_lists_skills_from_the_configured_directories`. Python also checks that the route
/// asked the config for the `feedback` section. The Rust route reads a field of the config, so
/// that check has no twin.
#[tokio::test]
async fn lists_skills_from_the_configured_directories() {
    let dir = tempfile::tempdir().expect("temp dir");
    let root = dir.path().join("skills");
    make_skill(
        &root,
        "alpha",
        "name: alpha\ndescription: First skill",
        "BODY\n",
    );
    make_skill(
        &root,
        "beta",
        "name: \"Beta 显示名\"\ndescription: \"Second;触发名:beta-skill\"",
        "BODY\n",
    );
    let commands = dir.path().join("commands");
    fs::create_dir_all(&commands).expect("commands folder");
    fs::write(
        commands.join("ship.md"),
        "---\ndescription: Ship it\n---\nGo\n",
    )
    .expect("command file");

    let answer = get(&app(&setting(&[&root, &commands])), "/api/skills").await;

    assert_eq!(answer.status, 200);
    assert_eq!(answer.kind, "application/json");
    let payload = json_of(&answer);
    assert_eq!(payload["status"], "success");
    assert_eq!(payload["truncated"], false);
    let rows = payload["skills"].as_array().expect("rows");
    let by_insert: BTreeMap<&str, &Value> = rows
        .iter()
        .map(|row| (row["insert"].as_str().expect("an insert word"), row))
        .collect();
    assert_eq!(
        by_insert.keys().copied().collect::<Vec<_>>(),
        ["alpha", "beta-skill", "ship"]
    );
    assert_eq!(
        by_insert["alpha"],
        &json!({
            "name": "alpha",
            "insert": "alpha",
            "description": "First skill",
            "kind": "skill",
            "source": by_insert["alpha"]["source"],
        })
    );
    assert_eq!(by_insert["beta-skill"]["name"], "Beta 显示名");
    assert_eq!(by_insert["ship"]["kind"], "command");
    let order: Vec<&str> = rows
        .iter()
        .map(|row| row["insert"].as_str().expect("an insert word"))
        .collect();
    assert_eq!(order, ["alpha", "beta-skill", "ship"]);
}

/// Locks `test_response_never_contains_absolute_paths_or_file_bodies`.
#[tokio::test]
async fn the_answer_never_holds_an_absolute_path_or_a_file_body() {
    let dir = tempfile::tempdir().expect("temp dir");
    let root = dir.path().join("private-location").join("skills");
    make_skill(
        &root,
        "s",
        "name: s\ndescription: public",
        "TOP-SECRET-BODY\n",
    );

    let answer = get(&app(&setting(&[&root])), "/api/skills").await;

    assert!(answer.text.contains("public"));
    assert!(!answer.text.contains("TOP-SECRET-BODY"));
    assert!(!answer.text.contains(&*dir.path().to_string_lossy()));
    assert_eq!(
        json_of(&answer)["skills"][0]["source"],
        "private-location/skills"
    );
}

/// Locks `test_empty_setting_returns_an_empty_list`.
#[tokio::test]
async fn an_empty_setting_gives_an_empty_list() {
    let answer = get(&app(&[]), "/api/skills").await;

    assert_eq!(
        json_of(&answer),
        json!({"status": "success", "skills": [], "truncated": false})
    );
}

/// Locks `test_missing_setting_falls_back_to_the_auto_locations`. Python hands `None` to the
/// catalog when the section has no `skill_dirs`, and the catalog reads that as `["auto"]`. A
/// section that lacks the key is filled with its default before the Rust route sees it, so the
/// twin of the assertion is the value that the route reads.
#[test]
fn a_section_without_the_setting_holds_the_auto_locations() {
    assert_eq!(Config::default().feedback.skill_dirs, ["auto"]);
    assert_eq!(
        validate_section("feedback", &json!({}))["skill_dirs"],
        json!(["auto"])
    );
    assert_eq!(normalize_skill_dirs(&Value::Null), ["auto"]);
}

/// Locks `test_scan_failure_returns_a_generic_error` and
/// `test_config_failure_returns_a_generic_error`. Python makes the catalog call and the config
/// call raise. The Rust route has no failing call, since the config is a field of the state.
/// Work inside its blocking task that goes wrong ends in a panic, and a panic is the one way to
/// the 500 answer. The answer must say nothing of the cause.
#[tokio::test]
async fn work_that_fails_gives_a_generic_error() {
    let clock = Arc::new(FailsOnCue {
        wall: ManualClock::new(1_700_000_000.0),
        armed: AtomicBool::new(false),
    });
    let app = app_on(
        &setting(&[Path::new("/nonexistent/aiia-routes")]),
        clock.clone(),
    );
    clock.armed.store(true, Ordering::SeqCst);

    let answer = get(&app, "/api/skills").await;

    assert_eq!(answer.status, 500);
    assert_eq!(
        json_of(&answer),
        json!({"status": "error", "message": "Internal server error"})
    );
    assert!(!answer.text.contains("secret"));
    assert!(!answer.text.contains("unavailable"));
}

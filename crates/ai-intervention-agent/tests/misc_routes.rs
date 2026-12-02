//! The small routes end to end, in process: health, capabilities, the clock, the close of the
//! server, the language, the skills, the page settings and the API docs page. The goldens
//! compare the same routes with Python. These tests run fast and say which route broke.

use std::fs;
use std::net::SocketAddr;
use std::path::Path;
use std::sync::Arc;
use std::time::Duration;

use ai_intervention_agent::clock::ManualClock;
use ai_intervention_agent::config::env::MapEnv;
use ai_intervention_agent::config::paths::{PathContext, Platform};
use ai_intervention_agent::config::timers::ManualTimers;
use ai_intervention_agent::config::{Config, ConfigHandle, ConfigManager};
use ai_intervention_agent::notify::manager::NotificationManager;
use ai_intervention_agent::notify::settings::SettingsHandle;
use ai_intervention_agent::tasks::{DEFAULT_MAX_TASKS, NewTask, TaskQueue};
use ai_intervention_agent::web::hosts::FixedCards;
use ai_intervention_agent::web::state::WebSettings;
use ai_intervention_agent::web::{self, AppState};
use axum::Router;
use axum::body::{Body, to_bytes};
use axum::extract::ConnectInfo;
use axum::http::{HeaderMap, Request};
use serde_json::{Map, Value, json};
use tower::ServiceExt;

const PORT: u16 = 8081;
const START: f64 = 1_700_000_000.5;
const VERSION: &str = env!("CARGO_PKG_VERSION");
const GOOD_FILE: &str = "[feedback]\nfrontend_countdown = 240\n";
// A table header that never closes: the file has content and no parser reads it.
const BROKEN_FILE: &str = "[web_ui\nlanguage = \"en\"\n";
const COMMENTED_FILE: &str =
    "# The page settings\n[web_ui]\n# The language of the page\nlanguage = \"auto\"\n";

struct Rig {
    app: Router,
    state: AppState,
    clock: Arc<ManualClock>,
}

struct Reply {
    status: u16,
    headers: HeaderMap,
    body: String,
}

impl Reply {
    fn header(&self, name: &str) -> &str {
        self.headers
            .get(name)
            .and_then(|value| value.to_str().ok())
            .unwrap_or("")
    }

    fn json(&self) -> Value {
        serde_json::from_str(&self.body).expect("a JSON body")
    }
}

impl Rig {
    fn new() -> Self {
        let clock = Arc::new(ManualClock::new(START));
        let state = AppState::for_tests_with_clock(Arc::clone(&clock));
        Self {
            app: web::app(state.clone()),
            state,
            clock,
        }
    }

    /// A rig whose configuration lives in a file with `text`, behind a manager with manual
    /// timers.
    fn on_a_file(dir: &Path, text: &str) -> (Self, Arc<ConfigHandle>) {
        let path = dir.join("config.toml");
        fs::write(&path, text).expect("write the config");
        let env = MapEnv::default();
        let ctx = PathContext {
            platform: Platform::current(),
            env: &env,
            cwd: std::env::current_dir().ok(),
            exe: std::env::current_exe().ok(),
        };
        let clock = Arc::new(ManualClock::new(START));
        let manager = ConfigManager::open_in(
            &path.to_string_lossy(),
            &ctx,
            clock.clone(),
            Arc::new(ManualTimers::new()),
        );
        let handle = ConfigHandle::with_manager(manager);
        let state = AppState::with_parts(
            "127.0.0.1".to_owned(),
            PORT,
            Arc::clone(&handle),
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
        let rig = Self {
            app: web::app(state.clone()),
            state,
            clock,
        };
        (rig, handle)
    }

    fn change_config(&self, tweak: impl FnOnce(&mut Config)) {
        let mut config = Config::clone(&self.state.config.snapshot());
        tweak(&mut config);
        self.state.config.replace(config);
    }

    async fn send(
        &self,
        method: &str,
        target: &str,
        headers: &[(&str, &str)],
        body: &str,
    ) -> Reply {
        let mut builder = Request::builder()
            .method(method)
            .uri(target)
            .header("host", format!("127.0.0.1:{PORT}"));
        for (name, value) in headers {
            builder = builder.header(*name, *value);
        }
        let mut request = builder.body(Body::from(body.to_owned())).expect("request");
        request.extensions_mut().insert(ConnectInfo(SocketAddr::new(
            "127.0.0.1".parse().expect("peer address"),
            50_000,
        )));
        let response = self.app.clone().oneshot(request).await.expect("served");
        let (parts, body) = response.into_parts();
        let bytes = to_bytes(body, 1 << 22).await.expect("body");
        Reply {
            status: parts.status.as_u16(),
            headers: parts.headers,
            body: String::from_utf8_lossy(&bytes).into_owned(),
        }
    }

    async fn get(&self, target: &str) -> Reply {
        self.send("GET", target, &[], "").await
    }

    async fn post_json(&self, target: &str, body: &str) -> Reply {
        self.send(
            "POST",
            target,
            &[("content-type", "application/json")],
            body,
        )
        .await
    }
}

fn expect_object(value: Value) -> Map<String, Value> {
    match value {
        Value::Object(map) => map,
        other => panic!("not an object: {other}"),
    }
}

/// Wait for `condition`, which a background task makes true.
async fn eventually(what: &str, condition: impl Fn() -> bool) {
    for _ in 0..300 {
        if condition() {
            return;
        }
        tokio::time::sleep(Duration::from_millis(10)).await;
    }
    panic!("{what} did not happen in three seconds");
}

#[tokio::test]
async fn health_says_ok_in_the_bytes_of_flask() {
    let reply = Rig::new().get("/api/health").await;
    assert_eq!(reply.status, 200);
    assert_eq!(reply.header("content-type"), "application/json");
    assert_eq!(
        reply.body,
        format!("{{\"status\":\"ok\",\"version\":\"{VERSION}\"}}\n")
    );
}

#[tokio::test]
async fn capabilities_name_the_protocol_the_features_and_the_build() {
    let reply = Rig::new().get("/api/capabilities").await;
    assert_eq!(reply.status, 200);
    assert_eq!(reply.header("content-type"), "application/json");
    let build_id = std::env::var("AIIA_BUILD_ID").unwrap_or_default();
    assert_eq!(
        reply.json(),
        json!({
            "protocol_version": "1.0.0",
            "server_version": VERSION,
            "build_id": build_id,
            "features": {
                "sse": true,
                "polling": true,
                "multi_task": true,
                "capabilities_endpoint": true,
                "clock": true,
            },
        })
    );
}

#[tokio::test]
async fn the_clock_route_follows_the_clock_of_the_state() {
    let rig = Rig::new();
    let first = rig.get("/api/time").await;
    assert_eq!(first.status, 200);
    assert_eq!(
        first.body,
        "{\"monotonic_ms\":0,\"time_ms\":1700000000500}\n"
    );

    rig.clock.advance(2.25);
    let second = rig.get("/api/time").await;
    assert_eq!(
        second.body,
        "{\"monotonic_ms\":2250,\"time_ms\":1700000002750}\n"
    );
}

#[tokio::test]
async fn health_and_the_clock_take_no_other_method() {
    let rig = Rig::new();
    for (method, target) in [
        ("POST", "/api/health"),
        ("POST", "/api/time"),
        ("POST", "/api/capabilities"),
        ("GET", "/api/close"),
        ("GET", "/api/update-language"),
        ("POST", "/api/skills"),
        ("POST", "/api/config"),
        ("POST", "/apidocs"),
    ] {
        let reply = rig.send(method, target, &[], "").await;
        assert_eq!(reply.status, 405, "{method} {target}");
    }
}

#[tokio::test]
async fn close_answers_in_the_language_of_the_request_and_stops_the_server_later() {
    let cases = [
        (None, "Server is shutting down"),
        (Some("zh-CN,en;q=0.5"), "服务即将关闭"),
        (Some("zh-TW"), "服務即將關閉"),
        (Some("fr"), "Server is shutting down"),
    ];
    for (accept, message) in cases {
        let rig = Rig::new();
        let stopped =
            tokio::time::timeout(Duration::from_millis(100), rig.state.shutdown_requested()).await;
        assert!(stopped.is_err(), "the server stopped before it was asked");

        let headers: Vec<(&str, &str)> =
            accept.map(|a| ("accept-language", a)).into_iter().collect();
        let reply = rig.send("POST", "/api/close", &headers, "").await;
        assert_eq!(reply.status, 200, "{accept:?}");
        assert_eq!(
            reply.json(),
            json!({"status": "success", "message": message}),
            "{accept:?}"
        );
        // The stop comes half a second after the answer.
        let stopped =
            tokio::time::timeout(Duration::from_secs(3), rig.state.shutdown_requested()).await;
        assert!(stopped.is_ok(), "the server did not stop: {accept:?}");
    }
}

#[tokio::test(start_paused = true)]
async fn the_server_stops_half_a_second_after_the_close_answer() {
    let rig = Rig::new();
    let reply = rig.send("POST", "/api/close", &[], "").await;
    assert_eq!(reply.status, 200);

    // The clock of the runtime is paused, so each wait ends at the moment that it names.
    let early =
        tokio::time::timeout(Duration::from_millis(499), rig.state.shutdown_requested()).await;
    assert!(early.is_err(), "the server stopped before half a second");
    let late = tokio::time::timeout(Duration::from_millis(2), rig.state.shutdown_requested()).await;
    assert!(late.is_ok(), "the server did not stop at half a second");
}

#[tokio::test]
async fn close_uses_the_setting_when_the_request_names_no_language() {
    let rig = Rig::new();
    rig.change_config(|config| config.web_ui.language = "zh-TW".to_owned());
    let reply = rig.send("POST", "/api/close", &[], "").await;
    assert_eq!(reply.json()["message"], "服務即將關閉");
}

#[tokio::test]
async fn the_language_is_stored_when_it_is_one_of_four() {
    let cases = [
        ("{}", "auto"),
        (r#"{"language":"en"}"#, "en"),
        (r#"{"language":" zh-CN\n"}"#, "zh-CN"),
        (r#"{"language":"zh-TW"}"#, "zh-TW"),
        (r#"{"language":"auto","other":1}"#, "auto"),
    ];
    for (body, want) in cases {
        let rig = Rig::new();
        rig.change_config(|config| config.web_ui.language = "en".to_owned());
        let reply = rig.post_json("/api/update-language", body).await;
        assert_eq!(reply.status, 200, "{body}");
        assert_eq!(
            reply.json(),
            json!({"status": "success", "language": want}),
            "{body}"
        );
        assert_eq!(rig.state.config.snapshot().web_ui.language, want, "{body}");
    }
}

#[tokio::test]
async fn a_language_outside_the_four_is_refused_and_changes_nothing() {
    let cases = [
        (r#"{"language":"fr"}"#, "fr"),
        (r#"{"language":""}"#, ""),
        (r#"{"language":"EN"}"#, "EN"),
        (r#"{"language":"zh-cn"}"#, "zh-cn"),
        (r#"{"language":null}"#, "None"),
        (r#"{"language":true}"#, "True"),
        (r#"{"language":false}"#, "False"),
        (r#"{"language":1.5}"#, "1.5"),
        (r#"{"language":7}"#, "7"),
        (r#"{"language":["en"]}"#, "['en']"),
        (r#"{"language":{"a":"b"}}"#, "{'a': 'b'}"),
        (r#"{"language":"  fr  "}"#, "fr"),
    ];
    for (body, shown) in cases {
        let rig = Rig::new();
        rig.change_config(|config| config.web_ui.language = "zh-CN".to_owned());
        let reply = rig.post_json("/api/update-language", body).await;
        assert_eq!(reply.status, 400, "{body}");
        assert_eq!(
            reply.json(),
            json!({"status": "error", "message": format!("不支持的语言: {shown}")}),
            "{body}"
        );
        assert_eq!(
            rig.state.config.snapshot().web_ui.language,
            "zh-CN",
            "{body}"
        );
    }
}

#[tokio::test]
async fn a_body_that_is_no_json_object_is_refused_before_the_language_is_read() {
    let rig = Rig::new();
    const JSON: &[(&str, &str)] = &[("content-type", "application/json")];
    let cases = [
        (JSON, "[]", "invalid_body"),
        (JSON, "\"en\"", "invalid_body"),
        (JSON, "{", "invalid_json"),
        (&[][..], r#"{"language":"en"}"#, "invalid_json"),
    ];
    for (headers, body, error) in cases {
        let reply = rig
            .send("POST", "/api/update-language", headers, body)
            .await;
        assert_eq!(reply.status, 400, "{body}");
        assert_eq!(reply.json()["error"], error, "{body}");
    }
    assert_eq!(rig.state.config.snapshot().web_ui.language, "auto");
}

#[tokio::test]
async fn the_language_route_allows_thirty_requests_a_minute() {
    let rig = Rig::new();
    for count in 1..=30 {
        let reply = rig.post_json("/api/update-language", "{}").await;
        assert_eq!(reply.status, 200, "request {count}");
    }
    let refused = rig.post_json("/api/update-language", "{}").await;
    assert_eq!(refused.status, 429);
    rig.clock.advance(61.0);
    assert_eq!(
        rig.post_json("/api/update-language", "{}").await.status,
        200
    );
}

#[tokio::test]
async fn the_routes_without_a_limit_of_their_own_allow_ten_requests_a_second() {
    let routes = [
        ("GET", "/api/health"),
        ("GET", "/api/capabilities"),
        ("GET", "/api/time"),
        ("GET", "/apidocs"),
        ("GET", "/apidocs/"),
        ("POST", "/api/close"),
    ];
    for (method, path) in routes {
        // Each route has its own count, so each gets a fresh server.
        let rig = Rig::new();
        for count in 1..=10 {
            let reply = rig.send(method, path, &[], "").await;
            assert_eq!(reply.status, 200, "{method} {path} request {count}");
            assert_eq!(reply.header("x-ratelimit-limit"), "10", "{method} {path}");
        }
        let refused = rig.send(method, path, &[], "").await;
        assert_eq!(refused.status, 429, "{method} {path}");
    }
}

#[tokio::test]
async fn a_change_of_language_shows_in_the_page_settings() {
    let rig = Rig::new();
    assert_eq!(rig.get("/api/config").await.json()["language"], "auto");
    rig.post_json("/api/update-language", r#"{"language":"zh-TW"}"#)
        .await;
    assert_eq!(rig.get("/api/config").await.json()["language"], "zh-TW");
}

fn write_skill(root: &Path, dir: &str, name: &str, description: &str) {
    let folder = root.join(dir);
    fs::create_dir_all(&folder).expect("make the folder");
    fs::write(
        folder.join("SKILL.md"),
        format!("---\nname: {name}\ndescription: {description}\n---\nbody\n"),
    )
    .expect("write the skill");
}

#[tokio::test]
async fn skills_list_the_directories_of_the_setting_and_keep_the_scan_for_thirty_seconds() {
    let dir = tempfile::tempdir().expect("temp dir");
    let root = dir.path().join("skills");
    write_skill(&root, "beta", "Beta", "The second one");
    write_skill(&root, "alpha", "Alpha", "The first one");
    let rig = Rig::new();
    rig.change_config(|config| {
        config.feedback.skill_dirs = vec![root.to_string_lossy().into_owned()];
    });

    let first = rig.get("/api/skills").await;
    assert_eq!(first.status, 200);
    assert_eq!(first.header("content-type"), "application/json");
    let body = first.json();
    assert_eq!(body["status"], "success");
    assert_eq!(body["truncated"], false);
    let names: Vec<&str> = body["skills"]
        .as_array()
        .expect("a list")
        .iter()
        .map(|entry| entry["insert"].as_str().expect("insert"))
        .collect();
    // The word after the `/` is the name of the front matter.
    assert_eq!(names, ["Alpha", "Beta"]);
    let alpha = &body["skills"][0];
    assert_eq!(alpha["name"], "Alpha");
    assert_eq!(alpha["description"], "The first one");
    assert_eq!(alpha["kind"], "skill");
    assert!(
        alpha["source"]
            .as_str()
            .is_some_and(|label| label.ends_with("/skills")),
        "{alpha}"
    );

    write_skill(&root, "gamma", "Gamma", "Added later");
    rig.clock.advance(29.0);
    let cached = rig.get("/api/skills").await.json();
    assert_eq!(cached["skills"].as_array().map(Vec::len), Some(2));

    rig.clock.advance(2.0);
    let fresh = rig.get("/api/skills").await.json();
    assert_eq!(fresh["skills"].as_array().map(Vec::len), Some(3));
}

#[tokio::test]
async fn skills_without_a_directory_are_an_empty_list() {
    let dir = tempfile::tempdir().expect("temp dir");
    let rig = Rig::new();
    rig.change_config(|config| {
        config.feedback.skill_dirs =
            vec![dir.path().join("nothing").to_string_lossy().into_owned()];
    });
    let reply = rig.get("/api/skills").await;
    assert_eq!(reply.status, 200);
    assert_eq!(
        reply.body,
        "{\"skills\":[],\"status\":\"success\",\"truncated\":false}\n"
    );
}

#[tokio::test]
async fn the_skills_route_allows_sixty_requests_a_minute() {
    let dir = tempfile::tempdir().expect("temp dir");
    let rig = Rig::new();
    rig.change_config(|config| {
        config.feedback.skill_dirs = vec![dir.path().to_string_lossy().into_owned()];
    });
    for count in 1..=60 {
        assert_eq!(rig.get("/api/skills").await.status, 200, "request {count}");
    }
    assert_eq!(rig.get("/api/skills").await.status, 429);
}

#[tokio::test]
async fn the_page_settings_of_a_server_with_no_task_are_the_single_question() {
    let rig = Rig::new();
    let reply = rig.get("/api/config").await;
    assert_eq!(reply.status, 200);
    assert_eq!(reply.header("content-type"), "application/json");
    assert_eq!(
        reply.body,
        concat!(
            "{\"auto_resubmit_timeout\":240,\"has_content\":false,\"initial_empty\":true,",
            "\"language\":\"auto\",\"persistent\":true,\"predefined_options\":[],",
            "\"predefined_options_defaults\":[],\"prompt\":\"\",\"prompt_html\":\"\",",
            "\"remaining_time\":240,\"task_id\":null}\n"
        )
    );
}

#[tokio::test]
async fn the_single_question_shows_what_the_process_was_started_with() {
    let rig = Rig::new();
    {
        let mut single = rig.state.single_task.lock();
        single.prompt = "Pick one".to_owned();
        single.options = vec!["a".to_owned(), "b".to_owned()];
        single.options_defaults = vec![true, false];
        single.task_id = Some("single-1".to_owned());
        single.has_content = true;
        single.initial_empty = false;
        single.timeout_explicit = true;
        single.auto_resubmit_timeout = 500;
    }
    rig.change_config(|config| config.feedback.frontend_countdown = 88);
    let body = rig.get("/api/config").await.json();
    assert_eq!(
        body,
        json!({
            "prompt": "Pick one",
            "prompt_html": "",
            "predefined_options": ["a", "b"],
            "predefined_options_defaults": [true, false],
            "task_id": "single-1",
            "auto_resubmit_timeout": 500,
            "remaining_time": 500,
            "language": "auto",
            "persistent": true,
            "has_content": true,
            "initial_empty": false,
        })
    );
}

#[tokio::test]
async fn the_single_question_follows_the_countdown_setting_until_a_caller_names_one() {
    let cases = [
        (0, 0),
        (-3, 0),
        (4, 10),
        (77, 77),
        (3600, 3600),
        (9000, 3600),
    ];
    for (setting, shown) in cases {
        let rig = Rig::new();
        rig.change_config(|config| config.feedback.frontend_countdown = setting);
        let body = rig.get("/api/config").await.json();
        assert_eq!(body["auto_resubmit_timeout"], shown, "{setting}");
        assert_eq!(body["remaining_time"], shown, "{setting}");
        // The shown value is stored, so the next reader sees it.
        assert_eq!(
            rig.state.single_task.snapshot().auto_resubmit_timeout,
            shown
        );
    }
}

fn first_task() -> NewTask {
    let mut task = NewTask::new("t1", "First question");
    task.predefined_options = Some(vec!["yes".to_owned(), "no".to_owned()]);
    task.predefined_options_defaults = Some(vec![true, false]);
    task.auto_resubmit_timeout = 100;
    task.feedback_placeholder = Some("Type here".to_owned());
    task.header_label = Some("Step 1".to_owned());
    task.loop_id = Some("loop-a".to_owned());
    task.loop_objective = Some("Finish".to_owned());
    task.loop_phase = Some("plan".to_owned());
    task.success_criteria = Some("Tests pass".to_owned());
    task.iteration_label = Some("1/3".to_owned());
    task
}

#[tokio::test]
async fn an_active_task_is_shown_with_the_clock_readings_of_the_answer() {
    let rig = Rig::new();
    rig.state.tasks.add_task(first_task()).expect("fits");
    rig.state
        .tasks
        .add_task(NewTask::new("t2", "Second question"))
        .expect("fits");
    rig.clock.advance(30.0);

    let body = rig.get("/api/config").await.json();

    let created = rig
        .state
        .tasks
        .get_task("t1")
        .expect("in the queue")
        .created_at
        .timestamp()
        .expect("aware");
    assert_eq!(created, START);
    assert_eq!(
        body,
        json!({
            "prompt": "First question",
            "prompt_html": "",
            "predefined_options": ["yes", "no"],
            "predefined_options_defaults": [true, false],
            "task_id": "t1",
            "auto_resubmit_timeout": 100,
            "remaining_time": 70,
            "server_time": START + 30.0,
            "deadline": START + 100.0,
            "language": "auto",
            "persistent": true,
            "has_content": true,
            "initial_empty": false,
            "feedback_placeholder": "Type here",
            "header_label": "Step 1",
            "loop_id": "loop-a",
            "loop_objective": "Finish",
            "loop_phase": "plan",
            "success_criteria": "Tests pass",
            "iteration_label": "1/3",
        })
    );
}

#[tokio::test]
async fn a_task_without_options_shows_null_and_no_loop_fields() {
    let rig = Rig::new();
    rig.state
        .tasks
        .add_task(NewTask::new("t1", "Plain"))
        .expect("fits");
    let body = rig.get("/api/config").await.json();
    assert_eq!(body["predefined_options"], Value::Null);
    assert_eq!(body["predefined_options_defaults"], json!([]));
    for key in [
        "feedback_placeholder",
        "header_label",
        "loop_id",
        "loop_objective",
        "loop_phase",
        "success_criteria",
        "iteration_label",
    ] {
        assert_eq!(body[key], Value::Null, "{key}");
    }
    assert_eq!(body["remaining_time"], 240);
    assert_eq!(body["deadline"], START + 240.0);
}

#[tokio::test]
async fn the_next_task_is_shown_after_the_active_one_was_answered_and_then_the_empty_page() {
    let rig = Rig::new();
    for id in ["t1", "t2"] {
        rig.state
            .tasks
            .add_task(NewTask::new(id, format!("Question {id}")))
            .expect("fits");
    }
    rig.clock.advance(1.0);
    assert_eq!(rig.get("/api/config").await.json()["task_id"], "t1");

    rig.state
        .tasks
        .complete_task("t1", expect_object(json!({"user_input": "done"})))
        .expect("answered");
    assert_eq!(rig.get("/api/config").await.json()["task_id"], "t2");

    rig.state
        .tasks
        .complete_task("t2", expect_object(json!({"user_input": "done"})))
        .expect("answered");
    rig.change_config(|config| config.web_ui.language = "zh-CN".to_owned());
    let all_done = rig.get("/api/config").await;
    assert_eq!(all_done.status, 200);
    assert_eq!(
        all_done.json(),
        json!({
            "prompt": "",
            "prompt_html": "",
            "predefined_options": [],
            "predefined_options_defaults": [],
            "task_id": null,
            "auto_resubmit_timeout": 0,
            "language": "zh-CN",
            "persistent": true,
            "has_content": false,
            "initial_empty": false,
        })
    );
}

#[tokio::test]
async fn the_page_settings_allow_three_hundred_requests_a_minute() {
    let rig = Rig::new();
    for count in 1..=300 {
        assert_eq!(rig.get("/api/config").await.status, 200, "request {count}");
    }
    assert_eq!(rig.get("/api/config").await.status, 429);
}

#[tokio::test]
async fn both_api_docs_paths_answer_the_fixed_page() {
    let rig = Rig::new();
    let page = rig.get("/apidocs").await;
    let slash = rig.get("/apidocs/").await;
    for reply in [&page, &slash] {
        assert_eq!(reply.status, 200);
        assert_eq!(reply.header("content-type"), "text/html; charset=utf-8");
        assert!(
            reply
                .body
                .starts_with("<!DOCTYPE html>\n<html lang=\"en\">")
        );
        assert!(reply.body.contains("API docs are disabled by default"));
    }
    assert_eq!(page.body, slash.body);
}

#[tokio::test]
async fn the_first_page_request_sets_the_baseline_and_a_later_change_reaches_the_tasks() {
    let rig = Rig::new();
    rig.change_config(|config| config.feedback.frontend_countdown = 100);
    rig.state
        .tasks
        .add_task(NewTask::new("t1", "Question"))
        .expect("fits");
    let mut own = NewTask::new("t2", "Own countdown");
    own.auto_resubmit_timeout = 500;
    own.auto_resubmit_timeout_explicit = true;
    rig.state.tasks.add_task(own).expect("fits");

    // The first request registers the callback. It records the setting and moves no task.
    rig.get("/api/config").await;
    let timeout_of = |id: &str| {
        rig.state
            .tasks
            .get_task(id)
            .map(|t| t.auto_resubmit_timeout)
    };
    assert_eq!(timeout_of("t1"), Some(240));

    rig.change_config(|config| config.feedback.frontend_countdown = 120);
    eventually("the new countdown on the waiting task", || {
        timeout_of("t1") == Some(120)
    })
    .await;
    assert_eq!(timeout_of("t2"), Some(500));
    eventually("the new countdown on the single question", || {
        rig.state.single_task.snapshot().auto_resubmit_timeout == 120
    })
    .await;
}

#[tokio::test]
async fn a_change_before_the_first_page_request_is_not_applied_to_the_tasks() {
    let rig = Rig::new();
    rig.state
        .tasks
        .add_task(NewTask::new("t1", "Question"))
        .expect("fits");
    rig.change_config(|config| config.feedback.frontend_countdown = 120);
    rig.get("/api/config").await;
    tokio::time::sleep(Duration::from_millis(50)).await;
    assert_eq!(
        rig.state
            .tasks
            .get_task("t1")
            .map(|t| t.auto_resubmit_timeout),
        Some(240)
    );
}

#[tokio::test]
async fn a_change_of_another_setting_leaves_the_countdowns_alone() {
    let dir = tempfile::tempdir().expect("temp dir");
    let (rig, handle) = Rig::on_a_file(dir.path(), GOOD_FILE);
    let mut task = NewTask::new("t1", "Question");
    task.auto_resubmit_timeout = 99;
    rig.state.tasks.add_task(task).expect("fits");
    // The first request notes the countdown of the setting, which is 240.
    rig.get("/api/config").await;

    let mut change = Map::new();
    change.insert("language".to_owned(), json!("zh-TW"));
    handle.update("web_ui", &change).expect("updated");

    // The callback ran, found the same countdown as before and moved nothing.
    let timeout = rig
        .state
        .tasks
        .get_task("t1")
        .map(|task| task.auto_resubmit_timeout);
    assert_eq!(timeout, Some(99));
}

#[tokio::test]
async fn the_countdown_callback_is_registered_once_however_many_pages_ask() {
    let dir = tempfile::tempdir().expect("temp dir");
    let (rig, _handle) = Rig::on_a_file(dir.path(), GOOD_FILE);
    let before = Arc::strong_count(&rig.state.tasks);
    for _ in 0..3 {
        rig.get("/api/config").await;
    }
    // The one callback holds one handle on the queue.
    assert_eq!(Arc::strong_count(&rig.state.tasks), before + 1);
}

#[tokio::test]
async fn a_config_manager_runs_the_callback_inside_the_change() {
    let dir = tempfile::tempdir().expect("temp dir");
    let (rig, handle) = Rig::on_a_file(dir.path(), GOOD_FILE);
    rig.state
        .tasks
        .add_task(NewTask::new("t1", "Question"))
        .expect("fits");
    rig.get("/api/config").await;

    let mut change = Map::new();
    change.insert("frontend_countdown".to_owned(), json!(50));
    handle.update("feedback", &change).expect("updated");

    // No wait: the manager calls the callback before `update` returns.
    assert_eq!(
        rig.state
            .tasks
            .get_task("t1")
            .map(|t| t.auto_resubmit_timeout),
        Some(50)
    );
    assert_eq!(rig.state.single_task.snapshot().auto_resubmit_timeout, 50);
    let shown = rig.get("/api/config").await.json();
    assert_eq!(shown["task_id"], "t1");
    assert_eq!(shown["auto_resubmit_timeout"], 50);
}

#[tokio::test]
async fn a_language_saved_on_a_good_file_has_no_persisted_key() {
    let dir = tempfile::tempdir().expect("temp dir");
    let (rig, handle) = Rig::on_a_file(dir.path(), GOOD_FILE);
    let reply = rig
        .post_json("/api/update-language", r#"{"language":"zh-TW"}"#)
        .await;
    assert_eq!(reply.status, 200);
    assert_eq!(
        reply.json(),
        json!({"status": "success", "language": "zh-TW"})
    );
    assert_eq!(handle.snapshot().web_ui.language, "zh-TW");
}

#[tokio::test]
async fn a_saved_language_is_written_in_place_and_the_comments_of_the_file_stay() {
    let dir = tempfile::tempdir().expect("temp dir");
    let (rig, handle) = Rig::on_a_file(dir.path(), COMMENTED_FILE);
    let reply = rig
        .post_json("/api/update-language", r#"{"language":"zh-CN"}"#)
        .await;
    assert_eq!(reply.status, 200);

    // The manager writes after a pause of three seconds. The test asks for the write now.
    handle
        .manager()
        .expect("a manager")
        .force_save()
        .expect("saved");
    let text = fs::read_to_string(dir.path().join("config.toml")).expect("the file");
    // Python writes the same first four lines, and then the keys that the file did not have.
    assert!(
        text.starts_with(
            "# The page settings\n[web_ui]\n# The language of the page\nlanguage = \"zh-CN\"\n"
        ),
        "{text}"
    );
}

#[tokio::test]
async fn a_language_on_a_file_that_cannot_be_read_takes_effect_in_memory_and_says_so() {
    let dir = tempfile::tempdir().expect("temp dir");
    let (rig, handle) = Rig::on_a_file(dir.path(), BROKEN_FILE);
    assert!(handle.on_disk_config_invalid());
    let reply = rig
        .post_json("/api/update-language", r#"{"language":"zh-TW"}"#)
        .await;
    assert_eq!(reply.status, 200);
    assert_eq!(
        reply.json(),
        json!({"status": "success", "language": "zh-TW", "persisted": false})
    );
    assert_eq!(handle.snapshot().web_ui.language, "zh-TW");
}

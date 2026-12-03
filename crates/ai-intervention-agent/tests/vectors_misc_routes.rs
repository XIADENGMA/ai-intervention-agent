//! Replays `contract/vectors/misc_routes.json[.gz]`, recorded from the pure parts of the small
//! routes: the page settings of `GET /api/config`, the capabilities, the clock, the switch of the
//! API docs and the page that it hides.

use std::cell::RefCell;
use std::sync::Arc;

use ai_intervention_agent::clock::Clock;
use ai_intervention_agent::config::Config;
use ai_intervention_agent::tasks::pydatetime::PyDateTime;
use ai_intervention_agent::tasks::{Task, TaskStatus};
use ai_intervention_agent::web::json::flask_json;
use ai_intervention_agent::web::routes::apidocs::{page, swagger_enabled};
use ai_intervention_agent::web::routes::capabilities::get_capabilities;
use ai_intervention_agent::web::routes::config_api::{TaskSource, body_for};
use ai_intervention_agent::web::routes::time::server_clock;
use ai_intervention_agent::web::single_task::{SingleTask, SingleTaskState};
use aiia_contract::vectors::{self, Replay};
use serde_json::{Map, Value, json};

fn cases<'a>(data: &'a Value, name: &str) -> &'a [Value] {
    data[name]
        .as_array()
        .unwrap_or_else(|| panic!("vector set {name} is missing"))
}

fn text(value: &Value) -> &str {
    value.as_str().expect("a recorded text")
}

fn optional_text(value: &Value) -> Option<String> {
    value.as_str().map(str::to_owned)
}

/// The two readings of a recorded case.
struct PairClock {
    unix: f64,
    monotonic: f64,
}

impl Clock for PairClock {
    fn unix_seconds(&self) -> f64 {
        self.unix
    }

    fn monotonic_seconds(&self) -> f64 {
        self.monotonic
    }
}

/// The queue of a recorded case: the answers it gives, and the ids that the route made active.
struct FakeQueue {
    active: Option<Arc<Task>>,
    first: Option<Arc<Task>>,
    has_tasks: bool,
    activated: RefCell<Vec<String>>,
}

impl TaskSource for FakeQueue {
    fn get_active_task(&self) -> Option<Arc<Task>> {
        self.active.clone()
    }

    fn get_first_incomplete_task(&self) -> Option<Arc<Task>> {
        self.first.clone()
    }

    fn set_active_task(&self, task_id: &str) {
        self.activated.borrow_mut().push(task_id.to_owned());
    }

    fn has_tasks(&self) -> bool {
        self.has_tasks
    }
}

fn status_of(value: &Value) -> TaskStatus {
    match text(value) {
        "pending" => TaskStatus::Pending,
        "active" => TaskStatus::Active,
        "completed" => TaskStatus::Completed,
        other => panic!("unknown status {other}"),
    }
}

fn task_of(spec: &Value) -> Option<Arc<Task>> {
    if spec.is_null() {
        return None;
    }
    let strings = |value: &Value| -> Option<Vec<String>> {
        value.as_array().map(|items| {
            items
                .iter()
                .map(|item| text(item).to_owned())
                .collect::<Vec<_>>()
        })
    };
    let flags = |value: &Value| -> Option<Vec<bool>> {
        value.as_array().map(|items| {
            items
                .iter()
                .map(|item| item.as_bool().expect("a flag"))
                .collect::<Vec<_>>()
        })
    };
    Some(Arc::new(Task {
        task_id: text(&spec["task_id"]).to_owned(),
        prompt: text(&spec["prompt"]).to_owned(),
        predefined_options: strings(&spec["options"]),
        predefined_options_defaults: flags(&spec["defaults"]),
        auto_resubmit_timeout: spec["timeout"].as_i64().expect("a countdown"),
        auto_resubmit_timeout_explicit: false,
        created_at: PyDateTime::from_isoformat(text(&spec["created_at"])).expect("an ISO time"),
        created_at_monotonic: spec["created_at_monotonic"].as_f64().expect("a reading"),
        status: status_of(&spec["status"]),
        result: None,
        completed_at: None,
        extends_used: 0,
        typing_extends_used: 0,
        feedback_placeholder: optional_text(&spec["feedback_placeholder"]),
        header_label: optional_text(&spec["header_label"]),
        loop_id: optional_text(&spec["loop_id"]),
        loop_objective: optional_text(&spec["loop_objective"]),
        loop_phase: optional_text(&spec["loop_phase"]),
        success_criteria: optional_text(&spec["success_criteria"]),
        iteration_label: optional_text(&spec["iteration_label"]),
        prompt_images: Arc::from(Vec::new()),
    }))
}

fn single_of(spec: &Value) -> SingleTask {
    let strings = |value: &Value| -> Vec<String> {
        value
            .as_array()
            .expect("a list")
            .iter()
            .map(|item| text(item).to_owned())
            .collect()
    };
    SingleTask::new(SingleTaskState {
        prompt: text(&spec["prompt"]).to_owned(),
        options: strings(&spec["options"]),
        options_defaults: spec["defaults"]
            .as_array()
            .expect("a list")
            .iter()
            .map(|item| item.as_bool().expect("a flag"))
            .collect(),
        task_id: optional_text(&spec["task_id"]),
        auto_resubmit_timeout: spec["timeout"].as_i64().expect("a countdown"),
        timeout_explicit: spec["explicit"].as_bool().expect("a flag"),
        has_content: spec["has_content"].as_bool().expect("a flag"),
        initial_empty: spec["initial_empty"].as_bool().expect("a flag"),
        feedback_result: None,
    })
}

#[test]
fn page_settings_match() {
    let data = vectors::load("misc_routes").expect("load vectors");
    let mut replay = Replay::new();
    for case in cases(&data, "config_page") {
        let (spec, want) = (&case["input"], &case["output"]);
        let queue = FakeQueue {
            active: task_of(&spec["active"]),
            first: task_of(&spec["first"]),
            has_tasks: spec["has_tasks"].as_bool().expect("a flag"),
            activated: RefCell::new(Vec::new()),
        };
        let single = single_of(&spec["single"]);
        let mut config = Config::default();
        config.web_ui.language = text(&spec["language"]).to_owned();
        config.feedback.frontend_countdown = spec["setting"].as_i64().expect("a setting");
        let clock = PairClock {
            unix: spec["unix"].as_f64().expect("a reading"),
            monotonic: spec["mono"].as_f64().expect("a reading"),
        };

        let body = body_for(&queue, &single, &config, &clock);

        let got = json!({
            "status": 200,
            "body": flask_json(&body),
            "activated": queue.activated.take(),
            "stored_timeout": single.snapshot().auto_resubmit_timeout,
        });
        replay.check("config_page", spec, &got, want);
    }
    replay.finish("misc_routes config_page");
}

#[test]
fn capabilities_match() {
    let data = vectors::load("misc_routes").expect("load vectors");
    let mut replay = Replay::new();
    for case in cases(&data, "capabilities") {
        let extra: Option<&Map<String, Value>> = case[2].as_object();
        let caps = get_capabilities(text(&case[0]), case[1].as_str(), extra);
        replay.check(
            "get_capabilities",
            &json!([case[0], case[1], case[2]]),
            &json!(flask_json(&caps)),
            &case[3],
        );
    }
    replay.finish("misc_routes capabilities");
}

#[test]
fn clock_matches() {
    let data = vectors::load("misc_routes").expect("load vectors");
    let mut replay = Replay::new();
    for case in cases(&data, "clock") {
        let (time_ms, monotonic_ms) = server_clock(
            case[0].as_f64().expect("a reading"),
            case[1].as_f64().expect("a reading"),
        );
        let body = flask_json(&json!({"time_ms": time_ms, "monotonic_ms": monotonic_ms}));
        replay.check(
            "get_server_clock",
            &json!([case[0], case[1]]),
            &json!(body),
            &case[2],
        );
    }
    replay.finish("misc_routes clock");
}

#[test]
fn the_docs_switch_matches() {
    let data = vectors::load("misc_routes").expect("load vectors");
    let mut replay = Replay::new();
    for case in cases(&data, "swagger_switch") {
        // A variable that is not set reads as the empty text.
        let raw = case[0].as_str().unwrap_or("");
        replay.check(
            "_is_swagger_enabled_via_env",
            &case[0],
            &json!(swagger_enabled(raw)),
            &case[1],
        );
    }
    replay.finish("misc_routes swagger_switch");
}

/// The head of the page (the markup and the style) is the one that Python rendered. The words of
/// the body changed at the cutover (decision `cutover-apidocs-text`): the Python page told the
/// reader to set a variable that does nothing here and named an import that does not exist.
#[test]
fn the_docs_page_has_the_head_that_python_rendered_and_a_new_body() {
    let data = vectors::load("misc_routes").expect("load vectors");
    let python = text(&data["apidocs_page"]);
    let head = |page: &str| page[..page.find("<h1>").expect("a heading")].to_owned();
    assert_eq!(head(page()), head(python));
    assert!(python.contains("<h1>API docs are disabled by default</h1>"));
    assert!(python.contains("flasgger"));
    assert!(page().contains("<h1>API docs are not available</h1>"));
    assert!(page().ends_with("</body></html>\n"));
    assert_ne!(page(), python);
}

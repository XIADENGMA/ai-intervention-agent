//! Replays `contract/vectors/ui_wire.json`: bodies that the Python oracle wrote for the task
//! routes and the event stream. Every body must read into the page types and write back to the
//! same JSON. Key order is not part of the contract here, so both sides are sorted.

use aiia_contract::vectors::{self, Replay};
use aiia_types::{
    ExtendRequest, ExtendResult, SseEvent, TaskDetailResponse, TaskStatus, TasksResponse,
};
use serde::Serialize;
use serde::de::DeserializeOwned;
use serde_json::{Map, Value, json};

fn sorted(value: &Value) -> Value {
    match value {
        Value::Object(map) => {
            let mut keys: Vec<&String> = map.keys().collect();
            keys.sort();
            let mut out = Map::new();
            for key in keys {
                out.insert(key.clone(), sorted(&map[key]));
            }
            Value::Object(out)
        }
        Value::Array(items) => Value::Array(items.iter().map(sorted).collect()),
        other => other.clone(),
    }
}

fn through<T: DeserializeOwned + Serialize>(replay: &mut Replay, what: &str, body: &Value) -> T {
    let parsed: T = serde_json::from_value(body.clone())
        .unwrap_or_else(|error| panic!("{what} does not read: {error}"));
    let written = serde_json::to_value(&parsed).expect("a page type writes JSON");
    replay.check(what, body, &sorted(&written), &sorted(body));
    parsed
}

#[test]
fn the_list_reads_and_writes_back() {
    let vectors = vectors::load("ui_wire").unwrap();
    let mut replay = Replay::new();
    let body = &vectors["list"]["body"];
    let list: TasksResponse = through(&mut replay, "GET /api/tasks", body);
    let tasks = list.tasks.expect("the list has tasks");
    let statuses: Vec<TaskStatus> = tasks.iter().map(|task| task.status).collect();
    assert_eq!(
        statuses,
        [
            TaskStatus::Active,
            TaskStatus::Pending,
            TaskStatus::Pending,
            TaskStatus::Completed
        ]
    );
    assert_eq!(tasks[0].header_label.as_deref(), Some("Review"));
    assert_eq!(tasks[0].deadline, Some(1_700_000_240.5));
    assert_eq!(tasks[1].header_label, None);
    assert_eq!(list.stats.expect("stats").total, 4);
    replay.finish("ui_wire list");
}

#[test]
fn a_task_reads_with_its_options_and_a_missing_one_with_its_error() {
    let vectors = vectors::load("ui_wire").unwrap();
    let mut replay = Replay::new();
    for (id, answer) in vectors["details"].as_object().expect("details") {
        let detail: TaskDetailResponse = through(
            &mut replay,
            &format!("GET /api/tasks/{id}"),
            &answer["body"],
        );
        assert!(detail.success, "{id}");
    }
    let open: TaskDetailResponse =
        serde_json::from_value(vectors["details"]["wire-open"]["body"].clone())
            .expect("the open task reads");
    let task = open.task.expect("the task");
    assert_eq!(
        task.predefined_options.as_deref().map(<[String]>::len),
        Some(2)
    );
    assert_eq!(task.predefined_options_defaults, Some(vec![false, true]));
    assert_eq!(
        task.prompt.chars().count(),
        150 + "Pick one, then say why.\n\n".chars().count()
    );

    let missing: TaskDetailResponse =
        through(&mut replay, "missing task", &vectors["missing"]["body"]);
    assert!(!missing.success);
    assert_eq!(missing.task, None);
    assert!(missing.error.is_some());
    replay.finish("ui_wire details");
}

#[test]
fn extend_requests_write_what_the_page_sends_and_every_answer_reads() {
    let vectors = vectors::load("ui_wire").unwrap();
    let mut replay = Replay::new();
    let mut limit_answers = 0;
    for entry in vectors["extends"].as_array().expect("extends") {
        let request = &entry["request"];
        let status = entry["status"].as_u64().expect("status");
        let result: ExtendResult = through(&mut replay, "extend answer", &entry["body"]);
        if result.is_limit_reached() {
            assert_eq!(status, 422);
            limit_answers += 1;
        }
        assert_eq!(result.success, status == 200);
        if request.get("reason").is_some() && request["seconds"].is_i64() {
            let parsed: Result<ExtendRequest, _> = serde_json::from_value(request.clone());
            match parsed {
                Ok(body) => {
                    let written = serde_json::to_value(&body).expect("a request writes JSON");
                    replay.check("extend request", request, &written, request);
                }
                Err(_) => assert_ne!(request["reason"], json!("typing")),
            }
        }
    }
    assert_eq!(limit_answers, 2);
    replay.finish("ui_wire extends");
}

#[test]
fn every_event_data_reads_and_writes_back() {
    let vectors = vectors::load("ui_wire").unwrap();
    let mut replay = Replay::new();
    let mut names = Vec::new();
    for entry in vectors["sse"].as_array().expect("sse") {
        let name = entry["event"].as_str().expect("event name");
        let data = entry["data"].as_str().expect("event data");
        let event = SseEvent::parse(name, data)
            .unwrap_or_else(|error| panic!("{name} {data} does not read: {error}"))
            .expect("the page handles this event");
        let want = json!({"event": name, "data": serde_json::from_str::<Value>(data).unwrap()});
        replay.check(
            name,
            &json!(data),
            &sorted(&serde_json::to_value(&event).unwrap()),
            &sorted(&want),
        );
        names.push(name.to_owned());
    }
    for expected in ["task_changed", "gap_warning", "config_changed", "heartbeat"] {
        assert!(
            names.iter().any(|name| name == expected),
            "no {expected} sample"
        );
    }
    replay.finish("ui_wire sse");
}

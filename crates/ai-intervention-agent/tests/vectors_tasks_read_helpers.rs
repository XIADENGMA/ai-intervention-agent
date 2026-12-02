//! Replays `contract/vectors/tasks_read_helpers.json.gz`, recorded from the helpers of
//! `web_ui_routes/task.py` that the task read routes share.

use std::borrow::Cow;
use std::sync::Arc;

use ai_intervention_agent::config::pyjson::dumps_indent2;
use ai_intervention_agent::tasks::pydatetime::PyDateTime;
use ai_intervention_agent::tasks::{Task, TaskStatus};
use ai_intervention_agent::web::task_view::{
    Reading, list_item, longest_backtick_run, markdown_code_span, markdown_fence,
    markdown_list_item, parse_bool_query, parse_since_iso, strip_images_from_result,
    task_id_unusable_reason, task_modified_since,
};
use aiia_contract::vectors::{self, Replay};
use serde_json::{Value, json};

fn cases<'a>(data: &'a Value, name: &str) -> &'a [Value] {
    data[name]
        .as_array()
        .unwrap_or_else(|| panic!("vector set {name} is missing"))
}

fn moment(text: &str) -> PyDateTime {
    PyDateTime::from_isoformat(text).unwrap_or_else(|_| panic!("a recorded time: {text}"))
}

fn task(prompt: &str, created_at: PyDateTime, completed_at: Option<PyDateTime>) -> Task {
    Task {
        task_id: "t".to_owned(),
        prompt: prompt.to_owned(),
        predefined_options: None,
        predefined_options_defaults: None,
        auto_resubmit_timeout: 0,
        auto_resubmit_timeout_explicit: false,
        created_at,
        created_at_monotonic: 0.0,
        status: TaskStatus::Pending,
        result: None,
        completed_at,
        extends_used: 0,
        typing_extends_used: 0,
        feedback_placeholder: None,
        header_label: None,
        loop_id: None,
        loop_objective: None,
        loop_phase: None,
        success_criteria: None,
        iteration_label: None,
        prompt_images: Arc::from(Vec::new()),
    }
}

#[test]
fn task_id_check_names_the_same_reason() {
    let data = vectors::load("tasks_read_helpers").expect("load vectors");
    let mut replay = Replay::new();
    for case in cases(&data, "task_ids") {
        let text = case[0].as_str().expect("task id");
        let got = json!(task_id_unusable_reason(text).map(|reason| reason.to_string()));
        replay.check("task_id_unusable_reason", &case[0], &got, &case[1]);
    }
    replay.finish("tasks_read_helpers task_ids");
}

#[test]
fn markdown_fences_and_code_spans_match() {
    let data = vectors::load("tasks_read_helpers").expect("load vectors");
    let mut replay = Replay::new();
    for case in cases(&data, "fences") {
        let text = case[0].as_str().expect("text");
        let got = json!([
            longest_backtick_run(text),
            markdown_fence(text),
            markdown_code_span(text)
        ]);
        let want = json!([case[1], case[2], case[3]]);
        replay.check("fence, code span", &case[0], &got, &want);
    }
    replay.finish("tasks_read_helpers fences");
}

#[test]
fn list_items_lose_their_line_breaks() {
    let data = vectors::load("tasks_read_helpers").expect("load vectors");
    let mut replay = Replay::new();
    for case in cases(&data, "list_items") {
        let (marker, text) = (
            case[0].as_str().expect("marker"),
            case[1].as_str().expect("text"),
        );
        let got = json!(markdown_list_item(marker, text));
        replay.check(
            "markdown_list_item",
            &json!([case[0], case[1]]),
            &got,
            &case[2],
        );
    }
    replay.finish("tasks_read_helpers list_items");
}

#[test]
fn bool_queries_follow_the_word_lists() {
    let data = vectors::load("tasks_read_helpers").expect("load vectors");
    let mut replay = Replay::new();
    for case in cases(&data, "bools") {
        let default = case[1].as_bool().expect("default");
        let got = json!(parse_bool_query(case[0].as_str(), default));
        replay.check(
            "parse_bool_query",
            &json!([case[0], case[1]]),
            &got,
            &case[2],
        );
    }
    replay.finish("tasks_read_helpers bools");
}

#[test]
fn since_parses_or_is_refused_like_python() {
    let data = vectors::load("tasks_read_helpers").expect("load vectors");
    let mut replay = Replay::new();
    for case in cases(&data, "since") {
        let got = match parse_since_iso(case[0].as_str()) {
            Ok(Some(parsed)) => json!([parsed.isoformat(), null]),
            Ok(None) => json!([null, null]),
            Err(error) => json!([null, error.to_string()]),
        };
        replay.check(
            "parse_since_iso",
            &case[0],
            &got,
            &json!([case[1], case[2]]),
        );
    }
    replay.finish("tasks_read_helpers since");
}

#[test]
fn modified_since_compares_instants() {
    let data = vectors::load("tasks_read_helpers").expect("load vectors");
    let mut replay = Replay::new();
    for case in cases(&data, "modified") {
        let created = moment(case[0].as_str().expect("created"));
        let completed = case[1].as_str().map(moment);
        let since = moment(case[2].as_str().expect("since"));
        let got = json!(task_modified_since(&task("", created, completed), &since));
        replay.check(
            "task_modified_since",
            &json!([case[0], case[1], case[2]]),
            &got,
            &case[3],
        );
    }
    replay.finish("tasks_read_helpers modified");
}

#[test]
fn stripping_images_keeps_the_rest_of_the_result() {
    let data = vectors::load("tasks_read_helpers").expect("load vectors");
    let mut replay = Replay::new();
    for case in cases(&data, "strip") {
        let include = case[1].as_bool().expect("include_images");
        let stripped = strip_images_from_result(case[0].as_object(), include);
        let same = matches!(stripped, None | Some(Cow::Borrowed(_)));
        let answer = stripped.map_or(Value::Null, |map| Value::Object(map.into_owned()));
        replay.check(
            "strip_images_from_result",
            &json!([case[0], case[1]]),
            &json!([answer, same]),
            &json!([case[2], case[3]]),
        );
    }
    replay.finish("tasks_read_helpers strip");
}

#[test]
fn json_export_text_is_what_json_dumps_wrote() {
    let data = vectors::load("tasks_read_helpers").expect("load vectors");
    let mut replay = Replay::new();
    for case in cases(&data, "dumps") {
        let got = json!(dumps_indent2(&case[0]));
        replay.check("json.dumps(indent=2)", &case[0], &got, &case[1]);
    }
    replay.finish("tasks_read_helpers dumps");
}

#[test]
fn the_list_cuts_a_prompt_at_a_hundred_characters() {
    let data = vectors::load("tasks_read_helpers").expect("load vectors");
    let reading = Reading {
        server_time: 0.0,
        now_monotonic: 0.0,
    };
    let mut replay = Replay::new();
    for case in cases(&data, "cuts") {
        let prompt = case[0].as_str().expect("prompt");
        let entry = list_item(&task(prompt, PyDateTime::UNIX_EPOCH, None), &reading);
        replay.check("prompt[:100]", &case[0], &entry["prompt"], &case[1]);
    }
    replay.finish("tasks_read_helpers cuts");
}

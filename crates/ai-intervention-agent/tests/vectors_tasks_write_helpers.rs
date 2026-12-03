//! The pure helpers of the write routes against the Python functions.
//!
//! `tools/golden/vectors/tasks_write_helpers.py` records `int(value)` on a JSON value,
//! `_sanitize_selected_options`, `_selected_options_from_form` and `WebFeedbackUI.update_content`.
//! The tests replay the inputs and compare the outputs.

use ai_intervention_agent::web::answers::{sanitize_selected_options, selected_options_from_form};
use ai_intervention_agent::web::countdown::int_from_value;
use ai_intervention_agent::web::single_task::{PageState, SingleTask};
use aiia_contract::vectors::{self, Replay};
use serde_json::{Value, json};

fn cases(section: &str) -> Vec<Value> {
    let data = vectors::load("tasks_write_helpers").expect("load vectors");
    data[section].as_array().expect("a list of cases").clone()
}

fn plain_json(raw: &str) -> Value {
    serde_json::from_str(raw).expect("the recorder wrote JSON that Rust reads")
}

#[test]
fn int_reads_a_json_value_like_python() {
    let mut replay = Replay::new();
    for case in cases("int") {
        let raw = case["json"].as_str().expect("json");
        let want = &case["out"];
        // The helper saturates where Python has an integer of more than 64 bits. Both callers
        // clamp to a few thousand, so the sign is what the recorder keeps.
        let got = match int_from_value(&plain_json(raw)) {
            None => json!({"error": true}),
            Some(number) if want.get("big").is_some() => json!({"big": match number {
                i64::MAX => "positive",
                i64::MIN => "negative",
                _ => "neither",
            }}),
            Some(number) => json!({"int": number}),
        };
        replay.check("int", &json!(raw), &got, want);
    }
    replay.finish("tasks_write_helpers int");
}

#[test]
fn selected_options_are_cleaned_like_python() {
    let mut replay = Replay::new();
    for case in cases("sanitize") {
        let raw = case["json"].as_str().expect("json");
        let got = json!(sanitize_selected_options(&plain_json(raw)));
        replay.check("sanitize", &json!(raw), &got, &case["out"]);
    }
    replay.finish("tasks_write_helpers sanitize");
}

#[test]
fn selected_options_of_a_form_field_are_read_like_python() {
    let mut replay = Replay::new();
    for case in cases("from_form") {
        let raw = case["raw"].as_str().expect("raw");
        let got = json!(selected_options_from_form(raw));
        replay.check("from_form", &json!(raw), &got, &case["out"]);
    }
    replay.finish("tasks_write_helpers from_form");
}

fn strings(value: &Value) -> Vec<String> {
    value
        .as_array()
        .map(|items| {
            items
                .iter()
                .map(|item| item.as_str().expect("a string").to_owned())
                .collect()
        })
        .unwrap_or_default()
}

fn render_page(page: &PageState) -> Value {
    json!({
        "prompt": page.current_prompt,
        "options": page.current_options,
        "defaults": page.current_options_defaults,
        "task_id": page.current_task_id,
        "timeout": page.current_auto_resubmit_timeout,
        "explicit": page.timeout_explicit,
        "has_content": page.has_content,
        "initial_empty": page.initial_empty,
        "feedback": page.feedback_result,
    })
}

#[test]
fn update_content_changes_the_page_like_python() {
    let mut replay = Replay::new();
    for case in cases("update") {
        let start = &case["start"];
        let mut page = PageState::new(
            start["prompt"].as_str().expect("prompt"),
            strings(&start["options"]),
            start["task_id"].as_str().map(str::to_owned),
            start["timeout"].as_i64().expect("timeout"),
        );
        page.feedback_result = start["feedback"].as_object().cloned();
        page.timeout_explicit = start["explicit"].as_bool().unwrap_or(false);
        page.current_options_defaults = start["defaults"]
            .as_array()
            .map(|items| {
                items
                    .iter()
                    .map(|item| item.as_bool().expect("a flag"))
                    .collect()
            })
            .unwrap_or_default();
        let single = SingleTask::new(page);
        single.update_content(
            case["prompt"].as_str().expect("prompt"),
            case["options"]
                .is_array()
                .then(|| strings(&case["options"])),
            case["task_id"].as_str().map(str::to_owned),
        );
        let got = render_page(&single.snapshot());
        let input = json!({
            "start": start,
            "prompt": case["prompt"],
            "options": case["options"],
            "task_id": case["task_id"],
        });
        replay.check("update_content", &input, &got, &case["page"]);
    }
    replay.finish("tasks_write_helpers update_content");
}

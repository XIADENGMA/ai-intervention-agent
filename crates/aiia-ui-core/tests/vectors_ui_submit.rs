//! Replays what `tools/golden/js/ui_submit.mjs` recorded from the old page: the classes of a failed
//! request, the address and the form of an answer, the words of a refused one, and what the page
//! decides when the answer comes back.
//!
//! A recorded case lists the facts of the page. The test reads the same facts and hands them to the
//! functions of `aiia_ui_core::submit`, as the page of the Rust build does.

use aiia_contract::vectors::{self, Replay};
use aiia_types::Task;
use aiia_ui_core::js;
use aiia_ui_core::submit::{
    ButtonOutcome, FetchFailure, Field, FieldValue, Reply, SUBMIT_TIMEOUT_MS, Said, TaskOutcome,
    answer_fields, answered_on_screen, button_outcome, classify_fetch_error, classify_http_status,
    extend_url, failure_said, is_empty_answer, next_open_task, restored_card_text, submit_url,
    target_still_current, task_failure_said, task_outcome, task_submit_url, typing_extend_request,
};
use serde_json::{Value, json};

fn cases<'a>(vectors: &'a Value, group: &str) -> &'a [Value] {
    vectors[group].as_array().expect("a group of cases")
}

fn mark(vectors: &Value) -> &str {
    vectors["key_mark"].as_str().expect("the mark of a key")
}

/// What the recorder wrote for a text that the page translated: the mark and the key.
fn said_text(mark: &str, said: &Said) -> String {
    match said {
        Said::Key(key) => format!("{mark}{key}"),
        Said::Text(text) => text.clone(),
    }
}

fn shown(mark: &str, said: &Said, kind: &str) -> Value {
    json!({ "text": said_text(mark, said), "kind": kind })
}

fn failure_of(error: &Value) -> FetchFailure {
    FetchFailure::new(
        error.get("name").and_then(Value::as_str).unwrap_or(""),
        error.get("message").and_then(Value::as_str).unwrap_or(""),
    )
}

fn strings(value: &Value) -> Vec<String> {
    value
        .as_array()
        .expect("a list of texts")
        .iter()
        .map(|item| item.as_str().expect("a text").to_owned())
        .collect()
}

/// The form as the recorder wrote it: a text, or the name of the file that the image carries.
fn form(fields: &[Field]) -> Value {
    fields
        .iter()
        .map(|field| match &field.value {
            FieldValue::Text(text) => json!([field.name, text]),
            FieldValue::Image(index) => {
                json!([field.name, { "file": format!("image-{index}.png") }])
            }
        })
        .collect()
}

/// An image that is a file, an image without a file, or a gap in the list.
fn has_file(images: &Value) -> Vec<bool> {
    images
        .as_array()
        .expect("the images")
        .iter()
        .map(|image| image == "file")
        .collect()
}

fn pick(value: &Value, keys: &[&str]) -> Value {
    let mut out = serde_json::Map::new();
    for key in keys {
        if let Some(found) = value.get(*key) {
            out.insert((*key).to_owned(), found.clone());
        }
    }
    Value::Object(out)
}

#[test]
fn a_failed_request_is_told_by_its_error() {
    let vectors = vectors::load("ui_submit").expect("the vectors are recorded");
    let mut replay = Replay::new();
    for (index, case) in cases(&vectors, "fetch_error").iter().enumerate() {
        let error = &case["error"];
        let got = if error.is_null() {
            classify_fetch_error(None)
        } else {
            classify_fetch_error(Some(&failure_of(error)))
        };
        replay.check(
            &format!("fetch error, case {index}"),
            case,
            &json!(got),
            &case["want"],
        );
    }
    replay.finish("ui_submit fetch error");
}

#[test]
fn a_refusal_is_told_by_its_status() {
    let vectors = vectors::load("ui_submit").expect("the vectors are recorded");
    let mut replay = Replay::new();
    for (index, case) in cases(&vectors, "http_status").iter().enumerate() {
        let status = u16::try_from(case["status"].as_u64().expect("a status")).expect("a status");
        replay.check(
            &format!("http status, case {index}"),
            case,
            &json!(classify_http_status(status)),
            &case["want"],
        );
    }
    replay.finish("ui_submit http status");
}

#[test]
fn an_answer_cleans_up_only_the_task_it_was_sent_for() {
    let vectors = vectors::load("ui_submit").expect("the vectors are recorded");
    let mut replay = Replay::new();
    for (index, case) in cases(&vectors, "target_current").iter().enumerate() {
        let got = target_still_current(
            case.get("target").and_then(Value::as_str),
            case["active"].as_str(),
        );
        replay.check(
            &format!("target, case {index}"),
            case,
            &json!(got),
            &case["want"],
        );
    }
    replay.finish("ui_submit target");
}

#[test]
fn the_button_posts_to_the_task_on_screen() {
    let vectors = vectors::load("ui_submit").expect("the vectors are recorded");
    let mut replay = Replay::new();
    for (index, case) in cases(&vectors, "button_url").iter().enumerate() {
        let got =
            json!({ "url": submit_url(case["active"].as_str()), "timeout": SUBMIT_TIMEOUT_MS });
        replay.check(
            &format!("button address, case {index}"),
            case,
            &got,
            &pick(&case["want"], &["url", "timeout"]),
        );
    }
    replay.finish("ui_submit button address");
}

#[test]
fn the_form_of_an_answer() {
    let vectors = vectors::load("ui_submit").expect("the vectors are recorded");
    let mut replay = Replay::new();
    for (index, case) in cases(&vectors, "task_answer").iter().enumerate() {
        let task_id = case["task_id"].as_str().expect("a task id");
        let fields = answer_fields(
            case["text"].as_str().expect("a text"),
            &strings(&case["options"]),
            case["only_prompt"] == json!(true),
            &has_file(&case["images"]),
        );
        let got = json!({
            "url": task_submit_url(task_id),
            "method": "POST",
            "timeout": SUBMIT_TIMEOUT_MS,
            "fields": form(&fields),
        });
        replay.check(
            &format!("task answer, case {index}"),
            case,
            &got,
            &case["want"],
        );
    }
    replay.finish("ui_submit task answer");
}

#[test]
fn the_form_of_the_button_is_the_same_without_the_prompt_flag() {
    let vectors = vectors::load("ui_submit").expect("the vectors are recorded");
    let mut replay = Replay::new();
    for (index, case) in cases(&vectors, "button_form").iter().enumerate() {
        let text = js::trim(case["text"].as_str().expect("a text"));
        let options = strings(&case["options"]);
        let files = has_file(&case["images"]);
        let sent = files.iter().filter(|has| **has).count();
        let got = if is_empty_answer(text, options.len(), sent) {
            Value::Null
        } else {
            json!({
                "url": task_submit_url("t1"),
                "timeout": SUBMIT_TIMEOUT_MS,
                "fields": form(&answer_fields(text, &options, false, &files)),
            })
        };
        replay.check(
            &format!("button form, case {index}"),
            case,
            &got,
            &case["want"],
        );
    }
    replay.finish("ui_submit button form");
}

#[test]
fn typing_asks_for_a_minute() {
    let vectors = vectors::load("ui_submit").expect("the vectors are recorded");
    let mut replay = Replay::new();
    for (index, case) in cases(&vectors, "extend").iter().enumerate() {
        let task_id = case["task_id"].as_str().expect("a task id");
        let body = serde_json::to_string(&typing_extend_request()).expect("a body");
        let got = json!({
            "url": extend_url(task_id),
            "method": "POST",
            "headers": { "Content-Type": "application/json" },
            "body": body,
        });
        replay.check(&format!("extend, case {index}"), case, &got, &case["want"]);
    }
    replay.finish("ui_submit extend");
}

#[test]
fn the_words_of_a_refused_answer() {
    let vectors = vectors::load("ui_submit").expect("the vectors are recorded");
    let mark = mark(&vectors);
    let mut replay = Replay::new();
    for (index, case) in cases(&vectors, "failure").iter().enumerate() {
        let status = case["status"]
            .as_u64()
            .map(|status| u16::try_from(status).expect("a status"));
        let error = case
            .get("error")
            .filter(|error| !error.is_null())
            .map(failure_of);
        let said = failure_said(status, case.get("result"), error.as_ref());
        replay.check(
            &format!("failure, case {index}"),
            case,
            &shown(mark, &said, "error"),
            &case["want"],
        );
    }
    replay.finish("ui_submit failure");
}

#[test]
fn a_card_text_that_is_given_back() {
    let vectors = vectors::load("ui_submit").expect("the vectors are recorded");
    let mut replay = Replay::new();
    for (index, case) in cases(&vectors, "card_text").iter().enumerate() {
        let translation = case["translation"].as_str();
        let restored = restored_card_text(
            case["key"].as_str(),
            case["text"].as_str().expect("a text"),
            |key| translation.unwrap_or(key).to_owned(),
        );
        let got = json!({ "attr": restored.attribute, "text": restored.text });
        replay.check(
            &format!("card text, case {index}"),
            case,
            &got,
            &case["want"],
        );
    }
    replay.finish("ui_submit card text");
}

/// What the Submit button's page does with an answer, as far as the rules decide it.
fn button_observed(mark: &str, case: &Value) -> Value {
    let status = u16::try_from(case["status"].as_u64().expect("a status")).expect("a status");
    let reply = Reply::from_text(status, case["body"].as_str().expect("a body"));
    let target = case["active"].as_str();
    let active_now = if case["switched"] == json!(true) {
        Some("other")
    } else {
        target
    };
    let (said, refreshed, cleaned) = match button_outcome(&reply) {
        ButtonOutcome::Sent { message } => (
            json!({ "text": message, "kind": "success" }),
            1,
            target_still_current(target, active_now),
        ),
        ButtonOutcome::Refused { said, refresh } => {
            (shown(mark, &said, "error"), u32::from(refresh), false)
        }
        ButtonOutcome::Failed { key } => (shown(mark, &Said::Key(key), "error"), 0, false),
    };
    json!({ "shown": [said], "refreshed": refreshed, "textarea_cleared": cleaned })
}

#[test]
fn the_button_decides_by_the_answer() {
    let vectors = vectors::load("ui_submit").expect("the vectors are recorded");
    let mark = mark(&vectors);
    let mut replay = Replay::new();
    for (index, case) in cases(&vectors, "button_reply").iter().enumerate() {
        replay.check(
            &format!("button reply, case {index}"),
            &pick(case, &["status", "body", "active", "switched"]),
            &button_observed(mark, case),
            &pick(&case["want"], &["shown", "refreshed", "textarea_cleared"]),
        );
    }
    replay.finish("ui_submit button reply");
}

fn open_tasks() -> Vec<Task> {
    [
        ("t1", "active"),
        ("done", "completed"),
        ("b", "pending"),
        ("c", "pending"),
    ]
    .iter()
    .map(|(id, status)| {
        serde_json::from_value(json!({ "task_id": id, "status": status })).expect("a task")
    })
    .collect()
}

/// What the page of a countdown does with an answer, as far as the rules decide it.
fn task_observed(mark: &str, case: &Value) -> Value {
    let status = u16::try_from(case["status"].as_u64().expect("a status")).expect("a status");
    let reply = Reply::from_text(status, case["body"].as_str().expect("a body"));
    let active = case["active"].as_str();
    let on_screen = answered_on_screen(active, "t1");
    let stream = case["sse"] == json!(true);
    let mut seen = json!({
        "shown": [],
        "focus": 0,
        "countdown_cleared": false,
        "textarea_cleared": false,
        "refreshed_now": 0,
        "timers": [],
        "switched": [],
    });
    match task_outcome(&reply, on_screen, case["onlyPrompt"] == json!(true)) {
        Ok(TaskOutcome::Accepted) => {
            seen["focus"] = json!(u32::from(on_screen));
            seen["countdown_cleared"] = json!(true);
            seen["textarea_cleared"] = json!(active == Some("t1"));
            if !stream {
                seen["timers"] = json!([200]);
                if on_screen {
                    let tasks = open_tasks();
                    seen["switched"] = json!(
                        next_open_task(&tasks, "t1")
                            .map(|task| task.task_id.as_str())
                            .into_iter()
                            .collect::<Vec<_>>()
                    );
                }
            }
        }
        Ok(TaskOutcome::AnsweredElsewhere) => {
            if !stream {
                seen["timers"] = json!([200]);
            }
        }
        Ok(TaskOutcome::Refused { said, refresh }) => {
            seen["shown"] = json!([shown(mark, &said, "error")]);
            seen["refreshed_now"] = json!(u32::from(refresh));
        }
        Ok(TaskOutcome::NotAnsweredInBackground { .. }) => {}
        Err(error) => {
            if let Some(said) = task_failure_said(on_screen, &error) {
                seen["shown"] = json!([shown(mark, &said, "error")]);
            }
        }
    }
    seen
}

#[test]
fn a_countdown_decides_by_the_answer() {
    let vectors = vectors::load("ui_submit").expect("the vectors are recorded");
    let mark = mark(&vectors);
    let mut replay = Replay::new();
    for (index, case) in cases(&vectors, "task_reply").iter().enumerate() {
        replay.check(
            &format!("task reply, case {index}"),
            &pick(case, &["status", "body", "active", "onlyPrompt", "sse"]),
            &task_observed(mark, case),
            &pick(
                &case["want"],
                &[
                    "shown",
                    "focus",
                    "countdown_cleared",
                    "textarea_cleared",
                    "refreshed_now",
                    "timers",
                    "switched",
                ],
            ),
        );
    }
    replay.finish("ui_submit task reply");
}

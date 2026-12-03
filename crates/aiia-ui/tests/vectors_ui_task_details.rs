//! Replays `loadTaskDetails` of `multi_task.js` against `aiia_ui::description::details`.
//!
//! The recorder is `tools/golden/js/ui_task_details.mjs`. It runs the real function with stubs for
//! the paint of the description, the option boxes, the placeholder, the countdown and the focus
//! request, over every kind of answer, every relation between the asked task and the active one
//! and every state of the list. Here the same answer goes through `DetailsLoader`, and every seam
//! writes into one list, so that the order across seams is compared too: the paint of the
//! description, then the options, the placeholder, the countdown, the focus request. The two have
//! to agree on that list, on the option set that was kept and on the id of the last details. The
//! set is kept by the rule of the option boxes of S5 ([`remember_set`]), which `DetailsLoader`
//! reaches through the seam, as the old function reached `rememberTaskOptionSet`.

use std::cell::RefCell;
use std::rc::Rc;

use aiia_contract::vectors::{Replay, load};
use aiia_ui::app_ctx::AppCtx;
use aiia_ui::description::details::{DetailsLoader, DetailsPage};
use aiia_ui::options_view::remember_set;
use aiia_ui::seams::{Countdown, Details, FocusRequests, OptionsView};
use aiia_ui::state::{CountdownRecord, Task, TaskId};
use aiia_ui_web::http::HttpError;
use aiia_ui_web::spawn::Spawner;
use leptos::prelude::{GetUntracked, Set};
use leptos::reactive::owner::Owner;
use serde_json::{Value, json};

const FIRST_START: &str = "First-time countdown start";

type Log = Rc<RefCell<Vec<Value>>>;

/// A number as the recorder writes it: whole seconds are integers.
fn number(x: f64) -> Value {
    if x.fract() == 0.0 && x.abs() < 1e15 {
        json!(x as i64)
    } else {
        json!(x)
    }
}

struct Page(Log);

impl DetailsPage for Page {
    fn show_prompt(&self, prompt: &str) {
        self.0.borrow_mut().push(json!(["description", prompt]));
    }

    fn log_error(&self, what: &str, detail: &str) {
        self.0.borrow_mut().push(json!(["error", what, detail]));
    }

    fn log_debug(&self, message: &str) {
        self.0.borrow_mut().push(json!(["debug", message]));
    }
}

struct Boxes(Log, AppCtx);

impl OptionsView for Boxes {
    fn show(&self, options: &[String], defaults: &[bool]) {
        self.0
            .borrow_mut()
            .push(json!(["options", options, defaults]));
    }

    fn remember(&self, id: &TaskId, options: &[String], defaults: &[bool]) {
        remember_set(&self.1, id, options, defaults);
    }

    fn show_remembered(&self) {}

    fn placeholder(&self, placeholder: Option<&str>) {
        self.0
            .borrow_mut()
            .push(json!(["placeholder", placeholder]));
    }
}

struct Clock(Log);

impl Countdown for Clock {
    fn start(&self, id: &TaskId, remaining_s: f64, total_s: Option<f64>) {
        self.0.borrow_mut().push(json!([
            "countdown",
            id.as_str(),
            number(remaining_s),
            total_s.map(number)
        ]));
    }

    fn stop(&self, _id: &TaskId) {}

    fn extend_blocked(&self, _id: &TaskId) -> bool {
        false
    }
}

struct Focus(Log);

impl FocusRequests for Focus {
    fn apply_pending(&self) {
        self.0.borrow_mut().push(json!(["focus"]));
    }
}

/// The old function starts a countdown for an answer that has neither `remaining_time` nor
/// `auto_resubmit_timeout`, with `undefined` for both numbers. The page starts none and logs the
/// line below. The server always sends both numbers, so no real answer meets this.
fn without_time(id: &str) -> String {
    format!("The details of {id} carry no time; no countdown starts")
}

/// The calls of the old function with that one difference applied.
fn as_the_page_does(calls: &[Value], id: &str) -> Vec<Value> {
    let no_time = calls
        .iter()
        .any(|call| call[0] == "countdown" && call[2].is_null() && call[3].is_null());
    let mut out = Vec::new();
    for call in calls {
        if no_time && call[0] == "countdown" {
            continue;
        }
        if no_time && call[0] == "debug" && call[1].as_str().unwrap().starts_with(FIRST_START) {
            out.push(json!(["debug", without_time(id)]));
            continue;
        }
        out.push(call.clone());
    }
    out
}

fn task(id: &str, status: &str) -> Task {
    Task {
        task_id: id.into(),
        status: serde_json::from_value(json!(status)).expect("a status word"),
        ..Task::default()
    }
}

fn play(scenario: &Value, want: &[Value]) -> Value {
    let id = scenario["id"].as_str().unwrap();
    let url = want[0][1].as_str().unwrap().to_owned();
    let owner = Owner::new();
    let got = owner.with(|| {
        let (ctx, handles) = AppCtx::for_tests();
        let log: Log = Rc::default();
        ctx.update_seams(|seams| {
            seams.options = Rc::new(Boxes(log.clone(), ctx));
            seams.countdown = Rc::new(Clock(log.clone()));
            seams.focus = Rc::new(Focus(log.clone()));
        });
        let loader = DetailsLoader::new(ctx, Rc::new(Page(log.clone())));

        ctx.active
            .set(scenario["active"].as_str().map(TaskId::from));
        ctx.tasks.set(match scenario["listed"].as_str().unwrap() {
            "open" => vec![task(id, "active")],
            "completed" => vec![task(id, "completed")],
            _ => vec![task("unrelated", "active")],
        });
        if let Some(key) = scenario["countdown"].as_str() {
            ctx.with_task_local(&TaskId::from(key), |record| {
                record.countdown = Some(CountdownRecord {
                    remaining: 50.0,
                    timeout: 120.0,
                });
            });
        }

        match scenario["answer"]["kind"].as_str().unwrap() {
            "body" => {
                handles
                    .http
                    .answer(&url, 200, &scenario["answer"]["body"].to_string());
            }
            "json_error" => {
                handles.http.answer(&url, 200, "<html>not json</html>");
            }
            "fetch_error" => {
                handles.http.fail(
                    &url,
                    HttpError::Timeout {
                        url: url.clone(),
                        after_ms: 10_000,
                    },
                );
            }
            other => panic!("unknown answer {other}"),
        }
        handles.spawner.spawn(loader.load(&TaskId::from(id)));
        handles.settle();

        let mut calls: Vec<Value> = handles
            .http
            .requests()
            .iter()
            .map(|request| json!(["fetch", request.url, "undefined", request.timeout_ms]))
            .collect();
        let requests = calls.len();
        for (at, call) in log.borrow().iter().enumerate() {
            let mut call = call.clone();
            if call[0] == "error" {
                // The text of an engine error is not part of the contract, only that one was
                // thrown.
                let thrown = want
                    .get(requests + at)
                    .is_some_and(|expected| expected[2].get("thrown").is_some());
                call[2] = if thrown {
                    json!({"thrown": true})
                } else {
                    json!({"text": call[2]})
                };
            }
            calls.push(call);
        }
        let remembered = ctx
            .with_task_local(&TaskId::from(id), |record| record.option_set.clone())
            .map(|set| json!({"options": set.options, "defaults": set.defaults}));
        json!({
            "calls": calls,
            "remembered": remembered,
            "details_task": ctx.details_task.get_untracked().map(|shown| shown.to_string()),
        })
    });
    owner.cleanup();
    got
}

#[test]
fn every_answer_reaches_the_seams_and_the_console_as_the_old_function_sent_it() {
    let vectors = load("ui_task_details").unwrap();
    let scenarios = vectors["scenarios"].as_array().unwrap();
    assert!(scenarios.len() >= 200, "the recording is not a stub");
    let mut replay = Replay::new();
    for scenario in scenarios {
        let expect = &scenario["expect"];
        let calls = as_the_page_does(
            expect["calls"].as_array().unwrap(),
            scenario["id"].as_str().unwrap(),
        );
        let want = json!({
            "calls": calls,
            "remembered": expect["remembered"],
            "details_task": expect["details_task"],
        });
        let got = play(scenario, &calls);
        let input = json!({
            "scenario": scenario["name"],
            "id": scenario["id"],
            "active": scenario["active"],
            "listed": scenario["listed"],
            "countdown": scenario["countdown"],
            "answer": scenario["answer"],
        });
        replay.check("loadTaskDetails", &input, &got, &want);
    }
    replay.finish("ui_task_details scenarios");
}

#[test]
fn the_recording_reaches_every_branch_of_the_function() {
    let vectors = load("ui_task_details").unwrap();
    let mut seen = std::collections::BTreeSet::new();
    for scenario in vectors["scenarios"].as_array().unwrap() {
        let expect = &scenario["expect"];
        for call in expect["calls"].as_array().unwrap() {
            if call[0] == "debug" {
                let text = call[1].as_str().unwrap();
                for key in [
                    "Skipping stale",
                    FIRST_START,
                    "Countdown already exists",
                    "Task details loaded",
                ] {
                    if text.starts_with(key) {
                        seen.insert(key);
                    }
                }
                if text.contains("total undefineds") {
                    seen.insert("a start with no total");
                }
            }
            if call[0] == "error" {
                seen.insert(if call[2].get("thrown").is_some() {
                    "a thrown error"
                } else {
                    "an error text"
                });
            }
        }
        if expect["remembered"].is_object() && expect["details_task"].is_null() {
            seen.insert("options kept for a task that is not shown");
        }
        if expect["remembered"].is_null() && !expect["details_task"].is_null() {
            seen.insert("a task shown that is not kept");
        }
    }
    for key in [
        "Skipping stale",
        FIRST_START,
        "Countdown already exists",
        "Task details loaded",
        "a start with no total",
        "a thrown error",
        "an error text",
        "options kept for a task that is not shown",
        "a task shown that is not kept",
    ] {
        assert!(seen.contains(key), "no scenario reaches: {key}");
    }
}

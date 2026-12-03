//! Replays `loadTaskDetails` of `multi_task.js` against the two pieces of the page that hold what
//! it painted and what it kept.
//!
//! The recorder is `tools/golden/js/ui_task_details.mjs`. It runs the real function with stubs for
//! the paint of the description, the option boxes, the placeholder, the countdown and the focus
//! request, over every kind of answer, every relation between the asked task and the active one
//! and every state of the list. In the joined page the function is not one piece. The board of S2
//! reads the answer, decides whether the task is still on screen, starts the countdown and asks
//! for the focus (`ui_board` replays that). What is left is the paint, which is
//! `DetailsHooks::show_details`, and the kept set of options, which is `remember_set`, the rule
//! of the option boxes of S5 that the driver reaches through the seam.
//!
//! A scenario paints when the asked task is the active one and the answer holds a task. The calls
//! of the three seams are compared with the recorded calls in order: the prompt, then the boxes,
//! then the placeholder. The kept set is compared too.

use std::cell::RefCell;
use std::rc::Rc;

use aiia_contract::vectors::{Replay, load};
use aiia_types::task::TaskDetailResponse;
use aiia_ui::app_ctx::AppCtx;
use aiia_ui::description::hooks::DetailsHooks;
use aiia_ui::options_view::remember_set;
use aiia_ui::seams::{BoardHooks, OptionsView, Render};
use aiia_ui::state::{Task, TaskId};
use leptos::prelude::Set;
use leptos::reactive::owner::Owner;
use serde_json::{Value, json};
use web_sys::Element;

type Log = Rc<RefCell<Vec<Value>>>;

struct Paint(Log);

impl Render for Paint {
    fn markdown_into(&self, _target: &Element, _text: &str) {}

    fn show_prompt(&self, prompt: &str) {
        self.0.borrow_mut().push(json!(["description", prompt]));
    }
}

struct Boxes(Log);

impl OptionsView for Boxes {
    fn show(&self, options: &[String], defaults: &[bool]) {
        self.0
            .borrow_mut()
            .push(json!(["options", options, defaults]));
    }

    fn remember(&self, _id: &TaskId, _options: &[String], _defaults: &[bool]) {}

    fn show_remembered(&self) {}

    fn placeholder(&self, placeholder: Option<&str>) {
        self.0
            .borrow_mut()
            .push(json!(["placeholder", placeholder]));
    }
}

fn task(id: &str, status: &str) -> Task {
    Task {
        task_id: id.into(),
        status: serde_json::from_value(json!(status)).expect("a status word"),
        ..Task::default()
    }
}

/// The answer of the scenario, when one came: the body of the `body` kind, read as the page reads
/// it.
fn answer_of(scenario: &Value) -> Option<TaskDetailResponse> {
    if scenario["answer"]["kind"] != "body" {
        return None;
    }
    serde_json::from_value(scenario["answer"]["body"].clone()).ok()
}

/// What the page paints and keeps for the scenario, in the shape of the recorded `expect`.
fn play(scenario: &Value) -> Value {
    let id = scenario["id"].as_str().unwrap();
    let owner = Owner::new();
    let got = owner.with(|| {
        let (ctx, _handles) = AppCtx::for_tests();
        let log: Log = Rc::default();
        ctx.update_seams(|seams| {
            seams.render = Rc::new(Paint(log.clone()));
            seams.options = Rc::new(Boxes(log.clone()));
        });
        ctx.tasks.set(match scenario["listed"].as_str().unwrap() {
            "open" => vec![task(id, "active")],
            "completed" => vec![task(id, "completed")],
            _ => vec![task("unrelated", "active")],
        });

        let answer = answer_of(scenario);
        let task_id = TaskId::from(id);
        if let Some(response) = &answer
            && response.success
            && let Some(detail) = &response.task
        {
            let options = detail.predefined_options.clone().unwrap_or_default();
            let defaults = detail
                .predefined_options_defaults
                .clone()
                .unwrap_or_default();
            remember_set(&ctx, &task_id, &options, &defaults);
            if scenario["active"].as_str() == Some(id) {
                DetailsHooks::new(ctx).show_details(&task_id, detail);
            }
        }

        let remembered = ctx
            .with_task_local(&task_id, |record| record.option_set.clone())
            .map(|set| json!({"options": set.options, "defaults": set.defaults}));
        json!({
            "painted": log.borrow().clone(),
            "remembered": remembered,
        })
    });
    owner.cleanup();
    got
}

/// The recorded calls of the three seams that the hooks and the option boxes own.
fn painted(expect: &Value) -> Vec<Value> {
    expect["calls"]
        .as_array()
        .unwrap()
        .iter()
        .filter(|call| {
            matches!(
                call[0].as_str(),
                Some("description" | "options" | "placeholder")
            )
        })
        .cloned()
        .collect()
}

#[test]
fn every_answer_paints_and_keeps_what_the_old_function_painted_and_kept() {
    let vectors = load("ui_task_details").unwrap();
    let scenarios = vectors["scenarios"].as_array().unwrap();
    assert!(scenarios.len() >= 200, "the recording is not a stub");
    let mut replay = Replay::new();
    for scenario in scenarios {
        let expect = &scenario["expect"];
        let want = json!({
            "painted": painted(expect),
            "remembered": expect["remembered"],
        });
        let input = json!({
            "scenario": scenario["name"],
            "id": scenario["id"],
            "active": scenario["active"],
            "listed": scenario["listed"],
            "answer": scenario["answer"],
        });
        replay.check("loadTaskDetails", &input, &play(scenario), &want);
    }
    replay.finish("ui_task_details scenarios");
}

#[test]
fn the_recording_reaches_every_branch_that_the_two_pieces_hold() {
    let vectors = load("ui_task_details").unwrap();
    let mut seen = std::collections::BTreeSet::new();
    for scenario in vectors["scenarios"].as_array().unwrap() {
        let expect = &scenario["expect"];
        let calls = painted(expect);
        let kept = expect["remembered"].is_object();
        if !calls.is_empty() {
            seen.insert("a task painted");
            if !kept {
                seen.insert("a task painted that is not kept");
            }
        } else if kept {
            seen.insert("options kept for a task that is not shown");
        } else {
            seen.insert("an answer that paints and keeps nothing");
        }
        for call in &calls {
            if call[0] == "options" && call[1].as_array().is_some_and(Vec::is_empty) {
                seen.insert("a task without options");
            }
            if call[0] == "placeholder" && call[1].is_null() {
                seen.insert("a task without a placeholder");
            }
            if call[0] == "placeholder" && call[1].is_string() {
                seen.insert("a task with a placeholder");
            }
        }
    }
    for key in [
        "a task painted",
        "a task painted that is not kept",
        "options kept for a task that is not shown",
        "an answer that paints and keeps nothing",
        "a task without options",
        "a task without a placeholder",
        "a task with a placeholder",
    ] {
        assert!(seen.contains(key), "no scenario reaches: {key}");
    }
}

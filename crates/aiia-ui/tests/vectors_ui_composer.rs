//! Replays the park and load of the composer, and the two autosave handlers, against
//! `aiia_ui::composer_port`.
//!
//! The recorder is `tools/golden/js/ui_composer.mjs`. It loads the real `multi_task.js` in a vm
//! and runs `setActiveTaskId`, `handleRealtimeTextareaAutosave`,
//! `handleRealtimeOptionsAutosave` and `clearTaskLocalState` over fake elements. After every
//! step it writes what is on screen and what is parked for each task. This test makes the same
//! steps with the fake view and compares the two pictures.

use std::cell::Cell;
use std::collections::BTreeMap;
use std::rc::Rc;

use aiia_contract::vectors::{Replay, load};
use aiia_types::TaskStatus;
use aiia_ui::AppCtx;
use aiia_ui::composer_port::doubles::FakeComposerView;
use aiia_ui::composer_port::{ComposerView, WebComposer, set_active_task};
use aiia_ui::host::doubles::RecordingHost;
use aiia_ui::seams::doubles::FakeImages;
use aiia_ui::seams::{ComposerPort, Images};
use aiia_ui::state::{ImageItem, Task, TaskId};
use aiia_ui::unsent_bar::UnsentBar;
use aiia_ui::unsent_bar::doubles::FakeUnsentView;
use leptos::prelude::*;
use leptos::reactive::owner::Owner;
use serde_json::{Map, Value, json};

const START: f64 = 1_700_000_000_000.0;

fn text<'a>(value: &'a Value, key: &str) -> &'a str {
    value[key]
        .as_str()
        .unwrap_or_else(|| panic!("{key} in {value}"))
}

fn ids(list: &[ImageItem]) -> Vec<String> {
    list.iter().map(|image| image.id.clone()).collect()
}

fn whole(value: f64) -> Value {
    if value.fract() == 0.0 {
        Value::from(value as u64)
    } else {
        Value::from(value)
    }
}

struct Rig {
    ctx: AppCtx,
    handles: aiia_ui::Handles,
    view: Rc<FakeComposerView>,
    images: Rc<FakeImages>,
    composer: Rc<WebComposer>,
    loads: Rc<Cell<u32>>,
}

fn rig() -> Rig {
    let (ctx, handles) = AppCtx::for_tests();
    let view = Rc::new(FakeComposerView::default());
    let images = Rc::new(FakeImages::default());
    ctx.update_seams(|seams| seams.images = images.clone());
    let unsent = Rc::new(UnsentBar::new(
        &ctx,
        Rc::new(FakeUnsentView::default()),
        view.clone(),
    ));
    let composer = WebComposer::new(
        &ctx,
        view.clone(),
        Rc::new(RecordingHost::default()),
        unsent,
    );
    ctx.update_seams(|seams| seams.composer = composer.clone());
    let loads = Rc::new(Cell::new(0));
    let counter = loads.clone();
    composer.on_loaded(Box::new(move || counter.set(counter.get() + 1)));
    Rig {
        ctx,
        handles,
        view,
        images,
        composer,
        loads,
    }
}

fn apply(rig: &Rig, op: &Value) {
    match text(op, "op") {
        "tasks" => {
            let list = op["list"].as_array().expect("a list");
            let tasks = list
                .iter()
                .map(|pair| Task {
                    task_id: pair[0].as_str().expect("an id").to_owned(),
                    status: serde_json::from_value::<TaskStatus>(pair[1].clone())
                        .expect("a known status"),
                    ..Task::default()
                })
                .collect();
            rig.ctx.tasks.set(tasks);
        }
        "activate" => {
            set_active_task(&rig.ctx, op["id"].as_str().map(TaskId::from));
        }
        "type" => {
            rig.view.set_text(text(op, "text"));
            rig.composer.on_text_input();
        }
        "type_quiet" => rig.view.set_text(text(op, "text")),
        "draw_options" => {
            let states: Vec<bool> = op["states"]
                .as_array()
                .expect("states")
                .iter()
                .map(|flag| flag.as_bool().expect("a flag"))
                .collect();
            rig.view.draw_options(text(op, "owner"), &states);
        }
        "tick" => {
            let index = usize::try_from(op["index"].as_u64().expect("index")).expect("small");
            rig.view
                .tick(index, op["checked"].as_bool().expect("checked"));
            rig.composer.on_option_change();
        }
        "images" => {
            let items: Vec<ImageItem> = op["ids"]
                .as_array()
                .expect("ids")
                .iter()
                .map(|id| ImageItem {
                    id: id.as_str().expect("an id").to_owned(),
                    name: id.as_str().expect("an id").to_owned(),
                    ..ImageItem::default()
                })
                .collect();
            rig.images.replace(&items);
        }
        "forget" => rig.ctx.clear_task_local(&TaskId::from(text(op, "id"))),
        other => panic!("unknown op {other}"),
    }
}

fn snapshot(rig: &Rig) -> Value {
    let mut parked_text = BTreeMap::new();
    let mut parked_options = BTreeMap::new();
    let mut parked_images = BTreeMap::new();
    rig.ctx.per_task.with_value(|records| {
        for (id, local) in records {
            if let Some(text) = &local.text {
                parked_text.insert(id.to_string(), json!(text));
            }
            if let Some(states) = &local.options_state {
                parked_options.insert(id.to_string(), json!(states));
            }
            if !local.images.is_empty() {
                parked_images.insert(id.to_string(), json!(ids(&local.images)));
            }
        }
    });
    let stamp = rig.ctx.typing.get_value();
    let object =
        |map: BTreeMap<String, Value>| Value::Object(map.into_iter().collect::<Map<_, _>>());
    json!({
        "active": rig.ctx.active.get_untracked().map(|id| id.to_string()),
        "text": rig.view.text(),
        "images": ids(&rig.images.current()),
        "options": {"owner": rig.view.options_owner(), "states": rig.view.option_states()},
        "parked": {
            "text": object(parked_text),
            "options": object(parked_options),
            "images": object(parked_images),
        },
        "loads": rig.loads.get(),
        "typing": {
            "at": whole(stamp.last_typing_at_ms),
            "task": stamp.last_typing_task.map(|id| id.to_string()),
        },
    })
}

fn play(ops: &[Value]) -> Vec<Value> {
    let owner = Owner::new();
    let steps = owner.with(|| {
        let rig = rig();
        ops.iter()
            .enumerate()
            .map(|(index, op)| {
                rig.handles
                    .clock
                    .jump_wall(START + (index as f64 + 1.0) * 1000.0);
                apply(&rig, op);
                snapshot(&rig)
            })
            .collect()
    });
    owner.cleanup();
    steps
}

#[test]
fn every_step_leaves_the_text_options_and_pictures_where_the_page_did() {
    let vectors = load("ui_composer").expect("the vectors are recorded");
    let scenarios = vectors["scenarios"].as_array().expect("scenarios");
    assert!(scenarios.len() >= 400, "the recording is not a stub");
    let mut replay = Replay::new();
    for (index, scenario) in scenarios.iter().enumerate() {
        let ops = scenario["ops"].as_array().expect("ops");
        let want = scenario["steps"].as_array().expect("steps");
        let got = play(ops);
        assert_eq!(got.len(), want.len(), "scenario {index}");
        for (step, (got, want)) in got.iter().zip(want).enumerate() {
            let input = json!({
                "scenario": text(scenario, "name"),
                "step": step,
                "ops": &ops[..=step],
            });
            replay.check("composer", &input, got, want);
        }
    }
    replay.finish("ui_composer scenarios");
}

#[test]
fn the_recording_reaches_every_branch_of_the_rule() {
    // A recording that never parks options or restores a picture would pass any implementation.
    let vectors = load("ui_composer").expect("the vectors are recorded");
    let mut seen = [false; 7];
    for scenario in vectors["scenarios"].as_array().expect("scenarios") {
        for step in scenario["steps"].as_array().expect("steps") {
            let parked = &step["parked"];
            seen[0] |= parked["text"].as_object().is_some_and(|m| !m.is_empty());
            seen[1] |= parked["options"].as_object().is_some_and(|m| !m.is_empty());
            seen[2] |= parked["images"].as_object().is_some_and(|m| !m.is_empty());
            seen[3] |= step["typing"]["at"].as_u64().is_some_and(|at| at > 0);
            seen[4] |= step["typing"]["at"] == json!(0);
            seen[5] |= step["images"].as_array().is_some_and(|l| !l.is_empty());
            seen[6] |= step["options"]["owner"].is_string();
        }
    }
    assert_eq!(seen, [true; 7]);
}

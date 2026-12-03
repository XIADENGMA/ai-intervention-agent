//! Replays the two paints of a message, `renderMarkdownContent` of `app.js` and
//! `updateDescriptionDisplay` of `multi_task.js`, against `aiia_ui::description::flow`.
//!
//! The recorder is `tools/golden/js/ui_description.mjs`. It runs the real functions in jsdom, with
//! spies for the steps that follow the markup, and writes after every call which steps ran in
//! which order, which marks the element carries and whether it has children. Here the same calls
//! go through the flow against a recording surface. The two have to agree on every skip, every
//! mark and every order, which is what makes the second paint of a message stay or go.

use std::rc::Rc;

use aiia_contract::vectors::{Replay, load};
use aiia_ui::description::flow::doubles::RecordingSurface;
use aiia_ui::description::flow::{self, Marks, Surface};
use aiia_ui_web::timers::{FRAME_MS, ManualScheduler};
use serde_json::{Value, json};

/// `{repeat, count}` stands for a long text, as in the recorder.
fn expand(text: &Value) -> String {
    match text {
        Value::String(text) => text.clone(),
        other => {
            let unit = other["repeat"].as_str().unwrap();
            unit.repeat(usize::try_from(other["count"].as_u64().unwrap()).unwrap())
        }
    }
}

/// A mark that is a run of one character is written as `{repeat, count}`, as in the recorder.
fn compact(mark: Option<&String>) -> Value {
    let Some(text) = mark else {
        return Value::Null;
    };
    let units = text.encode_utf16().count();
    let first = text.chars().next();
    match first {
        Some(first) if units > 100 && text.chars().all(|c| c == first) => {
            json!({"repeat": first.to_string(), "count": units})
        }
        _ => json!(text),
    }
}

fn mark_of(value: &Value) -> Option<String> {
    value.as_str().map(str::to_owned)
}

fn play(scenario: &Value) -> Vec<Value> {
    let initial = &scenario["initial"];
    let surface = Rc::new(RecordingSurface::new(Marks {
        content: mark_of(&initial["content"]),
        prompt: mark_of(&initial["prompt"]),
        has_children: initial["children"].as_bool().unwrap(),
    }));
    let scheduler = ManualScheduler::new();
    let mut pending = Vec::new();
    let mut results = Vec::new();
    for call in scenario["calls"].as_array().unwrap() {
        surface.take_trace();
        let mut scheduled = Value::Null;
        match call["op"].as_str().unwrap() {
            "markdown" => {
                let shared: Rc<dyn Surface> = surface.clone();
                let started = flow::markdown_into(&shared, &scheduler, &expand(&call["text"]));
                scheduled = json!(started.is_some());
                pending.extend(started);
            }
            "frame" => scheduler.advance(FRAME_MS),
            "update" => flow::update_now(surface.as_ref(), &expand(&call["text"])),
            other => panic!("unknown call {other}"),
        }
        let marks = surface.marks.borrow().clone();
        results.push(json!({
            "scheduled": scheduled,
            "steps": surface.take_trace(),
            "marks": {
                "content": compact(marks.content.as_ref()),
                "prompt": compact(marks.prompt.as_ref()),
            },
            "children": marks.has_children,
        }));
    }
    results
}

#[test]
fn every_call_skips_paints_marks_and_orders_the_steps_as_the_old_page_did() {
    let vectors = load("ui_description").unwrap();
    assert_eq!(vectors["limit"], json!(200_000));
    let scenarios = vectors["scenarios"].as_array().unwrap();
    assert!(scenarios.len() >= 130, "the recording is not a stub");
    let mut replay = Replay::new();
    for scenario in scenarios {
        let got = play(scenario);
        let want = scenario["results"].as_array().unwrap();
        assert_eq!(got.len(), want.len(), "{}", scenario["name"]);
        for (n, (got, want)) in got.iter().zip(want).enumerate() {
            let input = json!({
                "scenario": scenario["name"],
                "call": n,
                "initial": scenario["initial"],
                "calls": &scenario["calls"].as_array().unwrap()[..=n],
            });
            replay.check("description flow", &input, got, want);
        }
    }
    replay.finish("ui_description scenarios");
}

#[test]
fn the_recording_reaches_every_skip_and_every_path() {
    let vectors = load("ui_description").unwrap();
    let mut skipped_by_content = false;
    let mut skipped_by_prompt = false;
    let mut frame_gives_way = false;
    let mut two_frames_one_paint = false;
    for scenario in vectors["scenarios"].as_array().unwrap() {
        let calls = scenario["calls"].as_array().unwrap();
        let results = scenario["results"].as_array().unwrap();
        for (call, result) in calls.iter().zip(results) {
            let steps = result["steps"].as_array().unwrap();
            match call["op"].as_str().unwrap() {
                "markdown" => skipped_by_content |= result["scheduled"] == json!(false),
                "update" => skipped_by_prompt |= steps.is_empty(),
                "frame" => frame_gives_way |= steps.is_empty(),
                _ => {}
            }
        }
        let painted_frames = calls
            .iter()
            .zip(results)
            .filter(|(call, result)| {
                call["op"] == json!("frame")
                    && result["steps"]
                        .as_array()
                        .unwrap()
                        .contains(&json!("html copied"))
            })
            .count();
        let marked = calls
            .iter()
            .filter(|c| c["op"] == json!("markdown"))
            .count();
        two_frames_one_paint |= marked >= 2 && painted_frames == 1;
    }
    assert!(skipped_by_content && skipped_by_prompt && frame_gives_way && two_frames_one_paint);
}

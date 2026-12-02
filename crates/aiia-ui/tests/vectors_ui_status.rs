//! Replays the status line of `app.js` against `aiia_ui::status::StatusLine`.
//!
//! The recorder is `tools/golden/js/ui_status.mjs`. It loads the real script in a vm, drives
//! `showStatus` and `hideInlineStatus` with a fake page and a fake clock, and writes a snapshot of
//! the page after every step to `contract/vectors/ui_status.json.gz`. This test makes the same
//! steps with the fake view and the manual scheduler, and compares the snapshots one by one.

use std::rc::Rc;

use aiia_contract::vectors::{Replay, load};
use aiia_ui::status::doubles::FakeStatusView;
use aiia_ui::status::{StatusLine, TOAST_ID, TOAST_STYLE};
use aiia_ui_core::status::StatusKind;
use aiia_ui_web::timers::ManualScheduler;
use serde_json::{Value, json};

fn text<'a>(step: &'a Value, key: &str) -> &'a str {
    step[key]
        .as_str()
        .unwrap_or_else(|| panic!("{key} in {step}"))
}

fn flag(step: &Value, key: &str) -> bool {
    step[key]
        .as_bool()
        .unwrap_or_else(|| panic!("{key} in {step}"))
}

/// camelCase to the CSS name: `borderRadius` is `border-radius`.
fn kebab(name: &str) -> String {
    let mut out = String::new();
    for c in name.chars() {
        if c.is_ascii_uppercase() {
            out.push('-');
            out.push(c.to_ascii_lowercase());
        } else {
            out.push(c);
        }
    }
    out
}

fn play(steps: &[Value]) -> Vec<Value> {
    let view = Rc::new(FakeStatusView::new());
    let scheduler = ManualScheduler::new();
    let line = StatusLine::new(view.clone(), Rc::new(scheduler.clone()));
    steps
        .iter()
        .map(|step| {
            match text(step, "op") {
                "page" => view.set_page(
                    text(step, "display"),
                    flag(step, "settings_open"),
                    flag(step, "paste_open"),
                ),
                "show" => {
                    let kind = StatusKind::parse(text(step, "kind")).expect("a known kind");
                    line.show(text(step, "message"), kind);
                }
                "hide_inline" => line.hide_inline(),
                "advance" => {
                    scheduler.advance(u32::try_from(step["ms"].as_u64().unwrap()).unwrap())
                }
                other => panic!("unknown step {other}"),
            }
            view.snapshot()
        })
        .collect()
}

#[test]
fn every_snapshot_after_every_step_matches_the_script() {
    let vectors = load("ui_status").unwrap();
    let scenarios = vectors["scenarios"].as_array().unwrap();
    assert!(scenarios.len() >= 150, "the recording is not a stub");
    let mut replay = Replay::new();
    for (index, scenario) in scenarios.iter().enumerate() {
        let steps = scenario["steps"].as_array().unwrap();
        let want = scenario["snapshots"].as_array().unwrap();
        let got = play(steps);
        assert_eq!(got.len(), want.len(), "scenario {index}");
        for (n, (got, want)) in got.iter().zip(want).enumerate() {
            // The input names the scenario and the steps up to this one, so a failure can be
            // reproduced by hand.
            let input = json!({"scenario": index, "step": n, "steps": &steps[..=n]});
            replay.check("status", &input, got, want);
        }
    }
    replay.finish("ui_status scenarios");
}

#[test]
fn the_pill_has_the_id_the_attributes_and_the_style_that_the_script_writes() {
    let vectors = load("ui_status").unwrap();
    assert_eq!(vectors["toast_id"], json!(TOAST_ID));

    let attributes = vectors["toast_attributes"].as_object().unwrap();
    assert_eq!(attributes.get("role"), Some(&json!("status")));
    assert_eq!(attributes.get("aria-live"), Some(&json!("polite")));
    assert_eq!(attributes.len(), 2, "no other attribute: {attributes:?}");

    let want: Vec<(String, String)> = vectors["toast_style"]
        .as_array()
        .unwrap()
        .iter()
        .map(|pair| {
            let name = pair[0].as_str().unwrap();
            let value = pair[1].as_str().unwrap();
            (kebab(name), value.to_owned())
        })
        .collect();
    let got: Vec<(String, String)> = TOAST_STYLE
        .iter()
        .map(|(name, value)| ((*name).to_owned(), (*value).to_owned()))
        .collect();
    assert_eq!(got, want);
}

#[test]
fn the_recording_reaches_every_branch_of_the_rule() {
    // A recording that never shows an inline message or a toast would pass any implementation.
    let vectors = load("ui_status").unwrap();
    let mut seen = [false; 5];
    for scenario in vectors["scenarios"].as_array().unwrap() {
        for snapshot in scenario["snapshots"].as_array().unwrap() {
            seen[0] |= snapshot["task"]["display"] == json!("block");
            seen[1] |= snapshot["task"]["display"] == json!("none");
            seen[2] |= snapshot["no_content"]["display"] == json!("block");
            seen[3] |= snapshot["toast"]["opacity"] == json!("1");
            seen[4] |= snapshot["toast"]["opacity"] == json!("0");
        }
    }
    assert_eq!(seen, [true; 5]);
}

//! Replays `code-highlight.js` against `aiia_ui::description::loader::Loader`.
//!
//! The recorder is `tools/golden/js/ui_prism.mjs`. It loads the real script with a fake Prism,
//! calls the hooks of the script the way Prism does, finishes the scripts that the plugin added
//! (loaded or failed, with or without a grammar), and writes down after each step what the plugin
//! did: the scripts it asked for, the languages it shared under another name and the blocks it
//! highlighted again. This test makes the same steps against the loader and a fake browser.

use std::rc::Rc;

use aiia_contract::vectors::{Replay, load};
use aiia_ui::description::loader::doubles::FakePrism;
use aiia_ui::description::loader::{Loader, PrismEnv};
use aiia_ui_core::prism;
use aiia_ui_web::spawn::ManualSpawner;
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

fn number(step: &Value, key: &str) -> usize {
    usize::try_from(
        step[key]
            .as_u64()
            .unwrap_or_else(|| panic!("{key} in {step}")),
    )
    .unwrap()
}

struct Played {
    steps: Vec<Value>,
    waiting: Vec<String>,
}

fn play(scenario: &Value) -> Played {
    let env = Rc::new(FakePrism::default());
    let spawner = ManualSpawner::new();
    let version = scenario["version"].as_str().unwrap_or("");
    let loader = Loader::new(env.clone(), Rc::new(spawner.clone()), version);
    let mut steps = Vec::new();
    for step in scenario["steps"].as_array().unwrap() {
        let before = env.trace.borrow().len();
        let mut note = Value::Null;
        match text(step, "op") {
            "complete" => {
                let language = text(step, "language").to_owned();
                let element = text(step, "element").to_owned();
                let connected = flag(step, "connected");
                let sink = Rc::clone(&env);
                loader.on_complete(
                    &language.clone(),
                    flag(step, "grammar"),
                    number(step, "code_len"),
                    Box::new(move |loaded| {
                        let has = sink.has_grammar(&language);
                        if prism::should_rehighlight(loaded, has, connected) {
                            sink.trace
                                .borrow_mut()
                                .push(format!("rehighlight {element}"));
                        }
                    }),
                );
            }
            "before" => {
                let kept = flag(step, "grammar");
                note = json!(if prism::drops_grammar(number(step, "code_len")) {
                    "dropped"
                } else if kept {
                    "kept"
                } else {
                    "none"
                });
            }
            "grammar" => env.define(text(step, "name")),
            "finish" => {
                let loaded = text(step, "result") == "load";
                let defines = step["defines"].as_bool().unwrap_or(false);
                assert!(env.finish(text(step, "name"), loaded, defines), "{step}");
            }
            other => panic!("unknown step {other}"),
        }
        spawner.run_until_stalled();
        let effects: Vec<String> = env.trace.borrow()[before..].to_vec();
        steps.push(json!({"effects": effects, "note": note}));
    }
    Played {
        steps,
        waiting: env.waiting(),
    }
}

#[test]
fn every_scenario_asks_for_the_same_scripts_and_highlights_the_same_blocks() {
    let vectors = load("ui_prism").unwrap();
    let scenarios = vectors["scenarios"].as_array().unwrap();
    assert!(scenarios.len() >= 70, "the recording is not a stub");
    let mut replay = Replay::new();
    for scenario in scenarios {
        let got = play(scenario);
        let want = scenario["results"].as_array().unwrap();
        assert_eq!(got.steps.len(), want.len(), "{}", scenario["name"]);
        for (n, (got, want)) in got.steps.iter().zip(want).enumerate() {
            let input = json!({
                "scenario": scenario["name"],
                "step": n,
                "steps": &scenario["steps"].as_array().unwrap()[..=n],
                "version": scenario["version"],
            });
            replay.check("prism", &input, got, want);
        }
        let waiting = json!(got.waiting);
        replay.check(
            "prism waiting",
            &json!({"scenario": scenario["name"]}),
            &waiting,
            &scenario["waiting"],
        );
    }
    replay.finish("ui_prism scenarios");
}

#[test]
fn the_recording_reaches_every_branch_of_the_rules() {
    // A recording that never loads a component, fails one, or skips a block would pass anything.
    let vectors = load("ui_prism").unwrap();
    let mut seen = [false; 8];
    for scenario in vectors["scenarios"].as_array().unwrap() {
        for step in scenario["results"].as_array().unwrap() {
            let effects = step["effects"].as_array().unwrap();
            let has = |prefix: &str| {
                effects
                    .iter()
                    .any(|e| e.as_str().is_some_and(|s| s.starts_with(prefix)))
            };
            seen[0] |= has("script ");
            seen[1] |= has("share ");
            seen[2] |= has("rehighlight ");
            seen[3] |= step["note"] == json!("dropped");
            seen[4] |= step["note"] == json!("kept");
            seen[5] |= step["note"] == json!("none");
        }
        seen[6] |= scenario["steps"]
            .as_array()
            .unwrap()
            .iter()
            .any(|s| s["op"] == json!("finish") && s["result"] == json!("error"));
        seen[7] |= scenario["steps"]
            .as_array()
            .unwrap()
            .iter()
            .any(|s| s["op"] == json!("complete") && s["connected"] == json!(false));
    }
    assert_eq!(seen, [true; 8]);
}

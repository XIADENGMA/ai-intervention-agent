//! Replays `mathjax-loader.js` (`hasMathContent` and `loadMathJaxIfNeeded`) against
//! `aiia_ui::description::math`.
//!
//! The recorder is `tools/golden/js/ui_math_loader.mjs`. It loads the real script with fake
//! elements, calls it in sequences that start the load, finish it, fail it and call it again, and
//! writes what the script did after each step. This test keeps the three flags of the script in
//! a `MathState`, asks `plan` for the steps and turns each step into the same words.

use aiia_contract::vectors::{Replay, load};
use aiia_ui::description::math::{
    FAILED_NOTICE, IGNORE_CLASS, LOADED_NOTICE, LOADING_NOTICE, MathState, SCRIPT_ID, SCRIPT_URL,
    Step, has_math_content, plan,
};
use serde_json::{Value, json};

fn words(step: Step) -> String {
    match step {
        Step::MarkIgnored => format!("class {IGNORE_CLASS}"),
        Step::Typeset => "typeset".to_owned(),
        Step::Queue => "queue".to_owned(),
        Step::StartLoad => format!("load id={SCRIPT_ID} async=true src={SCRIPT_URL}"),
    }
}

fn flags(state: MathState) -> Value {
    json!({"loading": state.loading, "loaded": state.loaded, "typeset_ready": state.typeset_ready})
}

fn play(steps: &[Value]) -> (Vec<Value>, usize) {
    let mut state = MathState::default();
    let mut waiting = 0usize;
    let mut results = Vec::new();
    for step in steps {
        let mut effects = Vec::new();
        let mut logs = Vec::new();
        match step["op"].as_str().unwrap() {
            "call" => {
                let text = step["text"].as_str().unwrap();
                let formula = step["formula"].as_bool().unwrap();
                for planned in plan(text, formula, state) {
                    effects.push(words(planned));
                    if planned == Step::StartLoad {
                        state.loading = true;
                        waiting += 1;
                        logs.push(format!("debug {LOADING_NOTICE}"));
                    }
                }
            }
            "typesetter" => state.typeset_ready = step["on"].as_bool().unwrap(),
            "finish" => {
                assert!(
                    waiting > 0,
                    "the recording finishes a script that is not there"
                );
                waiting -= 1;
                if step["result"] == "load" {
                    state.loaded = true;
                    logs.push(format!("debug {LOADED_NOTICE}"));
                } else {
                    state.loading = false;
                    logs.push(format!("error {FAILED_NOTICE}"));
                }
            }
            other => panic!("unknown step {other}"),
        }
        results.push(json!({"effects": effects, "logs": logs, "flags": flags(state)}));
    }
    (results, waiting)
}

#[test]
fn every_sequence_does_what_the_script_did_in_the_same_order() {
    let vectors = load("ui_math_loader").unwrap();
    assert_eq!(vectors["script_url"], json!(SCRIPT_URL));
    let scenarios = vectors["scenarios"].as_array().unwrap();
    assert!(scenarios.len() >= 30, "the recording is not a stub");
    let mut replay = Replay::new();
    for scenario in scenarios {
        let steps = scenario["steps"].as_array().unwrap();
        let (results, waiting) = play(steps);
        let want = scenario["results"].as_array().unwrap();
        assert_eq!(results.len(), want.len(), "{}", scenario["name"]);
        for (n, (got, want)) in results.iter().zip(want).enumerate() {
            let input = json!({"scenario": scenario["name"], "step": n, "steps": &steps[..=n]});
            replay.check("math loader", &input, got, want);
        }
        replay.check(
            "math loader waiting",
            &json!({"scenario": scenario["name"]}),
            &json!(waiting),
            &scenario["waiting"],
        );
    }
    replay.finish("ui_math_loader scenarios");
}

#[test]
fn the_four_signs_are_found_in_the_same_texts() {
    let vectors = load("ui_math_loader").unwrap();
    let cases = vectors["has_math"].as_array().unwrap();
    assert!(cases.len() > 60);
    let mut replay = Replay::new();
    for case in cases {
        let text = case["text"].as_str().unwrap();
        replay.check(
            "has_math_content",
            &json!({"text": text}),
            &json!(has_math_content(text)),
            &case["result"],
        );
    }
    replay.finish("ui_math_loader has_math");
    let found = cases
        .iter()
        .filter(|case| case["result"] == json!(true))
        .count();
    assert!(
        found > 5 && found < cases.len(),
        "both answers are recorded"
    );
}

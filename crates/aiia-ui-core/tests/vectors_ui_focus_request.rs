//! Replays the `focus` table of `contract/vectors/ui_composer.json.gz`: what
//! `maybeApplyPendingInputFocus` of the old page did for a request of a given age, a page that
//! was hidden or not, and a box in each state. Recorded by `tools/golden/js/ui_composer.mjs`.

use aiia_contract::vectors::{self, Replay};
use aiia_ui_core::focus_request::{Field, Step, apply};
use serde_json::{Value, json};

const NOW: f64 = 1_700_000_000_000.0;

fn field(name: &str) -> Field {
    match name {
        "shown" => Field::Shown,
        "hidden" => Field::Hidden,
        "missing" | "no_focus" => Field::Missing,
        other => panic!("unknown box state {other}"),
    }
}

#[test]
fn a_request_is_used_ended_or_kept_like_in_the_old_page() {
    let vectors = vectors::load("ui_composer").expect("the vectors are recorded");
    let cases = vectors["focus"].as_array().expect("focus cases");
    assert!(cases.len() >= 60, "the recording is not a stub");
    let mut replay = Replay::new();
    for case in cases {
        let requested_at = case["ago"].as_f64().map_or(0.0, |ago| NOW - ago);
        let step = apply(
            requested_at,
            NOW,
            case["hidden"].as_bool().expect("hidden"),
            field(case["field"].as_str().expect("field")),
        );
        let got = json!({
            "focused": u32::from(step == Step::Focus),
            "request": if step == Step::Keep { "kept" } else { "ended" },
        });
        let want = json!({ "focused": case["focused"], "request": case["request"] });
        replay.check(
            "request",
            &json!({"ago": case["ago"], "hidden": case["hidden"], "field": case["field"]}),
            &got,
            &Value::from(want),
        );
    }
    replay.finish("ui_composer focus");
}

//! Replays what `tools/golden/js/ui_answer.mjs` recorded from the old page: the text, the options
//! and the images that go out when a countdown ends, the resubmit prompt that goes out when nothing
//! was entered, and the grace of the "service stopped" card.
//!
//! A recorded case lists the facts of the page. The page of the Rust build reads the same facts
//! itself and hands them to the functions, so this test does that step: a value that the old page
//! checks with `typeof x === "string"` becomes `Some` only when it is a JSON string, and a check
//! box counts as ticked only when `checked === true`.

use aiia_contract::vectors::{self, Replay};
use aiia_ui_core::board::{CLOSED_CARD_GRACE_MS, closed_card_may_leave};
use aiia_ui_core::countdown::{
    AutoAnswer, DrawnOptions, OptionBox, SavedOptions, auto_answer, prompt_answer,
    selected_options, typed_feedback,
};
use serde_json::{Value, json};

fn on_screen(facts: &Value) -> bool {
    facts["active"].as_bool().expect("the active flag")
}

fn typed(facts: &Value) -> String {
    typed_feedback(
        on_screen(facts),
        facts.get("textarea").and_then(Value::as_str),
        facts.get("saved").and_then(Value::as_str),
    )
}

fn drawn_boxes(container: &Value) -> Vec<OptionBox> {
    container["boxes"]
        .as_array()
        .expect("boxes")
        .iter()
        .map(|item| OptionBox {
            label: item["value"].as_str().expect("a label").to_owned(),
            checked: item["checked"] == json!(true),
            recommended: item.get("recommended") == Some(&json!("true")),
        })
        .collect()
}

fn options(task_id: &str, facts: &Value) -> Vec<String> {
    let container = facts.get("container");
    let boxes = container.map(drawn_boxes).unwrap_or_default();
    // A container without `querySelectorAll` offers no boxes, and the page passes none.
    let drawn = container
        .filter(|spec| spec.get("query") != Some(&json!(false)))
        .map(|spec| DrawnOptions {
            rendered_for: spec.get("rendered").and_then(Value::as_str),
            boxes: &boxes,
        });
    let labels: Vec<String> = facts
        .get("known")
        .map(|known| {
            known["options"]
                .as_array()
                .expect("options")
                .iter()
                .map(|label| label.as_str().expect("a label").to_owned())
                .collect()
        })
        .unwrap_or_default();
    let defaults: Vec<bool> = facts
        .get("known")
        .map(|known| {
            known["defaults"]
                .as_array()
                .expect("defaults")
                .iter()
                .map(|flag| *flag == json!(true))
                .collect()
        })
        .unwrap_or_default();
    let saved = facts.get("known").map(|_| SavedOptions {
        options: &labels,
        defaults: &defaults,
        ticks: facts.get("states"),
    });
    selected_options(task_id, on_screen(facts), drawn, saved)
}

/// The images that have a file once compression has ended.
fn image_count(facts: &Value) -> usize {
    let list = facts.get("processed").or_else(|| facts.get("images"));
    list.and_then(Value::as_array).map_or(0, |items| {
        items
            .iter()
            .filter(|item| item.get("file") == Some(&json!(true)))
            .count()
    })
}

fn answer(task_id: &str, facts: &Value) -> Value {
    let text = typed(facts);
    match auto_answer(&text, options(task_id, facts), image_count(facts)) {
        AutoAnswer::Send { answer } => serde_json::to_value(answer).expect("an answer"),
        AutoAnswer::NeedPrompt => {
            let prompt = facts
                .get("prompts")
                .and_then(|prompts| prompts.get("resubmit_prompt"))
                .and_then(Value::as_str);
            prompt_answer(prompt).map_or(Value::Null, |answer| {
                serde_json::to_value(answer).expect("an answer")
            })
        }
    }
}

fn cases<'a>(vectors: &'a Value, group: &str) -> &'a [Value] {
    vectors[group].as_array().expect("a group of cases")
}

#[test]
fn the_text_that_was_typed() {
    let vectors = vectors::load("ui_answer").expect("the vectors are recorded");
    let task_id = vectors["task_id"].as_str().expect("a task id");
    let mut replay = Replay::new();
    for (index, case) in cases(&vectors, "typed").iter().enumerate() {
        replay.check(
            &format!("typed text, case {index}"),
            &case["facts"],
            &json!(typed(&case["facts"])),
            &case["want"],
        );
    }
    assert!(!task_id.is_empty());
    replay.finish("ui_answer typed");
}

#[test]
fn the_options_that_were_chosen() {
    let vectors = vectors::load("ui_answer").expect("the vectors are recorded");
    let task_id = vectors["task_id"].as_str().expect("a task id");
    let mut replay = Replay::new();
    for (index, case) in cases(&vectors, "options").iter().enumerate() {
        replay.check(
            &format!("chosen options, case {index}"),
            &case["facts"],
            &json!(options(task_id, &case["facts"])),
            &case["want"],
        );
    }
    replay.finish("ui_answer options");
}

#[test]
fn the_answer_that_goes_out_when_time_is_up() {
    let vectors = vectors::load("ui_answer").expect("the vectors are recorded");
    let task_id = vectors["task_id"].as_str().expect("a task id");
    let mut replay = Replay::new();
    for (index, case) in cases(&vectors, "answer").iter().enumerate() {
        replay.check(
            &format!("answer, case {index}"),
            &case["facts"],
            &answer(task_id, &case["facts"]),
            &case["want"],
        );
    }
    replay.finish("ui_answer answer");
}

#[test]
fn the_closed_card_leaves_after_its_grace() {
    let vectors = vectors::load("ui_answer").expect("the vectors are recorded");
    assert_eq!(
        vectors["grace_ms"].as_i64(),
        Some(CLOSED_CARD_GRACE_MS),
        "the grace of the card"
    );
    let mut replay = Replay::new();
    for (index, case) in cases(&vectors, "closed_card").iter().enumerate() {
        let now = case["now"].as_i64().expect("a time");
        // No card is shown: there is nothing to leave.
        let got = case["closed_at"]
            .as_i64()
            .is_some_and(|closed_at| closed_card_may_leave(closed_at, now));
        replay.check(
            &format!("closed card, case {index}"),
            case,
            &json!(got),
            &case["want"],
        );
    }
    replay.finish("ui_answer closed card");
}

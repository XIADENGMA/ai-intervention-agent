//! Replays `contract/vectors/gap_page_c_prompts.json.gz` on the readers of the page.
//!
//! The tables are those of the prompt-switching tests of the Python project (`r1099`, `r1100`,
//! `r1101`), with what `prompt_switching.py` makes of them. The server replays the same file, so a
//! reader of the page and a reader of the server answer the same sample the same way.

use aiia_contract::vectors::{self, Replay};
use aiia_ui_core::board::DEFAULT_COUNTDOWN_S;
use aiia_ui_core::jscompat::JsValue;
use aiia_ui_core::settings_rules::{
    DEFAULT_COUNTDOWN, PRESET_LABEL_MAX, PRESET_PHASE_MAX, PROMPT_TEXT_MAX, Preset,
    RESUBMIT_FOLLOWUPS_MAX, RESUBMIT_MODES, SUFFIX_PRESETS_MAX, cut, normalize_countdown,
    read_followups, read_mode, read_presets,
};
use aiia_ui_core::task_diff::DEFAULT_RING_TOTAL;
use serde_json::{Value, json};

fn data() -> Value {
    vectors::load("gap_page_c_prompts").expect("load vectors")
}

fn list<'a>(value: &'a Value, what: &str) -> &'a [Value] {
    value
        .as_array()
        .unwrap_or_else(|| panic!("vector set {what} is missing"))
}

/// A recipe, `{"$repeat": [text, count]}` or `{"$concat": [...]}`, as the long text it stands for.
fn expand(value: &Value) -> Value {
    match value {
        Value::Array(items) => Value::Array(items.iter().map(expand).collect()),
        Value::Object(map) => {
            if let Some(Value::Array(parts)) = map.get("$repeat") {
                let text = parts[0].as_str().expect("repeat text");
                let count = parts[1].as_u64().expect("repeat count") as usize;
                return Value::String(text.repeat(count));
            }
            if let Some(Value::Array(parts)) = map.get("$concat") {
                let joined: String = parts
                    .iter()
                    .map(|part| expand(part).as_str().expect("concat text").to_owned())
                    .collect();
                return Value::String(joined);
            }
            Value::Object(map.iter().map(|(k, v)| (k.clone(), expand(v))).collect())
        }
        other => other.clone(),
    }
}

/// A set of scalar values, written as `[first, last]` ranges, as a table to look up.
fn table(ranges: &Value) -> Vec<bool> {
    let mut marks = vec![false; 0x11_0000];
    for range in list(ranges, "ranges") {
        let first = range[0].as_u64().expect("first") as usize;
        let last = range[1].as_u64().expect("last") as usize;
        marks[first..=last].fill(true);
    }
    marks
}

fn presets_json(presets: &[Preset]) -> Value {
    Value::Array(presets.iter().map(Preset::to_json).collect())
}

#[test]
fn the_readers_of_the_page_give_what_python_gives_on_every_sample() {
    let data = data();
    let mut replay = Replay::new();
    for case in list(&data["mode"], "mode") {
        let got = json!(read_mode(&case["in"]));
        replay.check("read_mode", &case["in"], &got, &case["out"]);
    }
    for case in list(&data["followups"], "followups") {
        let got = json!(read_followups(&expand(&case["in"])));
        replay.check("read_followups", &case["in"], &got, &case["out"]);
    }
    for case in list(&data["presets"], "presets") {
        let got = presets_json(&read_presets(&expand(&case["in"])));
        replay.check("read_presets", &case["in"], &got, &case["out"]);
    }
    replay.finish("gap_page_c_prompts page readers");
}

#[test]
fn what_a_reader_has_read_is_read_again_as_it_is() {
    let data = data();
    for case in list(&data["followups"], "followups") {
        let once = read_followups(&expand(&case["in"]));
        assert_eq!(read_followups(&json!(once)), once);
    }
    for case in list(&data["presets"], "presets") {
        let once = read_presets(&expand(&case["in"]));
        assert_eq!(read_presets(&presets_json(&once)), once);
    }
    for case in list(&data["mode"], "mode") {
        let once = read_mode(&case["in"]);
        assert_eq!(read_mode(&json!(once)), once);
    }
}

#[test]
fn the_white_space_that_is_stripped_is_that_of_python_for_every_scalar_value() {
    let data = data();
    let sweep = &data["sweep"];
    let (blank_set, first_set) = (
        table(&sweep["followups_blank"]),
        table(&sweep["phase_first"]),
    );
    let (last_set, mode_set) = (table(&sweep["phase_last"]), table(&sweep["mode_first"]));
    let phase_len = |kept: &[Preset]| kept.first().map(|preset| preset.phase.chars().count());
    let mut wrong = Vec::new();
    for c in (0..=0x10_FFFF_u32).filter_map(char::from_u32) {
        let at = c as usize;
        let blank = read_followups(&json!([c.to_string()])).is_empty();
        let first = read_presets(&json!([{ "phase": format!("{c}x") }]));
        let last = read_presets(&json!([{ "phase": format!("x{c}") }]));
        let mode = read_mode(&json!(format!("{c}rotate"))) == "rotate";
        let seen = [
            (blank, blank_set[at], "followups"),
            (phase_len(&first) == Some(1), first_set[at], "phase first"),
            (phase_len(&last) == Some(1), last_set[at], "phase last"),
            (mode, mode_set[at], "mode"),
        ];
        for (got, want, what) in seen {
            if got != want {
                wrong.push(format!("U+{at:04X} {what}: got {got}, Python {want}"));
            }
        }
    }
    assert!(
        wrong.is_empty(),
        "{} differ: {:?}",
        wrong.len(),
        &wrong[..wrong.len().min(10)]
    );
}

#[test]
fn the_limits_of_the_page_are_the_limits_of_the_server_and_count_code_points() {
    let data = data();
    let constants = &data["constants"];
    assert_eq!(constants["modes"], json!(RESUBMIT_MODES));
    assert_eq!(constants["followups_max"], json!(RESUBMIT_FOLLOWUPS_MAX));
    assert_eq!(constants["presets_max"], json!(SUFFIX_PRESETS_MAX));
    assert_eq!(constants["text_max"], json!(PROMPT_TEXT_MAX));
    assert_eq!(constants["phase_max"], json!(PRESET_PHASE_MAX));
    assert_eq!(constants["label_max"], json!(PRESET_LABEL_MAX));
    assert_eq!(
        constants["mode_default"],
        json!(RESUBMIT_MODES[0]),
        "the first mode is the one that anything else becomes"
    );

    let sentence = "😀".repeat(PROMPT_TEXT_MAX + 3);
    let phase = "😀".repeat(PRESET_PHASE_MAX + 3);
    let label = "😀".repeat(PRESET_LABEL_MAX + 3);
    let followups = read_followups(&json!([sentence]));
    let presets = read_presets(&json!([{ "phase": phase, "label": label, "suffix": sentence }]));
    let limits = &data["limits"];
    assert_eq!(limits["sentence"], json!(followups[0].chars().count()));
    assert_eq!(limits["phase"], json!(presets[0].phase.chars().count()));
    assert_eq!(limits["label"], json!(presets[0].label.chars().count()));
    assert_eq!(limits["suffix"], json!(presets[0].suffix.chars().count()));
    assert_eq!(cut("😀😀😀", 2), "😀😀");
}

/// The template of the page, which the cutover rewrites. The number box keeps its bound there.
const TEMPLATE: &str = include_str!("../../../src/ai_intervention_agent/templates/web_ui.html");

/// The value of the attribute `name` of the tag that holds `id="…"`.
fn attribute_of(html: &str, id: &str, name: &str) -> Option<String> {
    let start = html.find(&format!("id=\"{id}\""))?;
    let tag_start = html[..start].rfind('<')?;
    let tag_end = start + html[start..].find('>')?;
    let tag = &html[tag_start..tag_end];
    let at = tag.find(&format!("{name}=\""))? + name.len() + 2;
    let end = at + tag[at..].find('"')?;
    Some(tag[at..end].to_owned())
}

#[test]
fn the_countdown_box_and_the_default_of_the_page_are_the_limits_of_the_server() {
    // test_frontend_input_range_parity and test_frontend_countdown_fallback_default: the number
    // box holds the bounds that the server holds, and every place of the page that falls back to
    // a countdown falls back to the default of the server.
    let data = vectors::load("gap_page_c_prompts").expect("load vectors");
    let constants = &data["constants"];
    let (min, max, default) = (
        constants["countdown_min"].as_u64().expect("min"),
        constants["countdown_max"].as_u64().expect("max"),
        constants["countdown_default"].as_u64().expect("default"),
    );
    let read = |text: &str| normalize_countdown(&JsValue::from(text));
    let bounds = [
        (min - 1, min),
        (min, min),
        (max, max),
        (max + 1, max),
        (max * 10, max),
    ];
    for (given, kept) in bounds {
        assert_eq!(read(&given.to_string()), Some(kept as u32), "{given}");
    }
    assert_eq!(read("0"), Some(0), "zero turns the countdown off");
    assert_eq!(
        attribute_of(TEMPLATE, "feedback-countdown", "max").as_deref(),
        Some(max.to_string().as_str())
    );
    for fallback in [DEFAULT_COUNTDOWN, DEFAULT_COUNTDOWN_S, DEFAULT_RING_TOTAL] {
        assert_eq!(fallback, default as f64);
    }
}

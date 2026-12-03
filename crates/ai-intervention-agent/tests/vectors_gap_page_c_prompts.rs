//! Replays `contract/vectors/gap_page_c_prompts.json.gz` on `config::prompt_switching`.
//!
//! The tables are those of the prompt-switching tests of the Python project (`r1099`, `r1100`,
//! `r1101`). The page replays the same file in `aiia-ui-core`, so a reader of the page and a
//! reader of the server answer the same sample the same way. The sets `section` and `server`
//! are replayed here only: they follow a `[feedback]` section through the section model and the
//! view that the MCP process reads.

use ai_intervention_agent::config::prompt_switching as ps;
use ai_intervention_agent::config::sections::{typed_config, validate_section};
use ai_intervention_agent::constants::{
    AUTO_RESUBMIT_TIMEOUT_DEFAULT, AUTO_RESUBMIT_TIMEOUT_MAX, AUTO_RESUBMIT_TIMEOUT_MIN,
    HEADER_LABEL_MAX_LENGTH, LOOP_LABEL_MAX_LENGTH,
};
use ai_intervention_agent::mcp::response::{
    ContentBlock, append_prompt_suffix, parse_structured_response,
};
use ai_intervention_agent::mcp::settings::FeedbackSettings;
use aiia_contract::vectors::{self, Replay};
use serde_json::{Map, Value, json};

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

#[test]
fn the_check_for_a_body_names_the_same_fields_as_python() {
    let data = data();
    let mut replay = Replay::new();
    for case in list(&data["unusable"], "unusable") {
        let values: Map<String, Value> = case["in"].as_object().cloned().unwrap_or_default();
        replay.check(
            "unusable_fields",
            &case["in"],
            &json!(ps::unusable_fields(&values)),
            &case["out"],
        );
    }
    replay.finish("gap_page_c_prompts unusable");
}

#[test]
fn the_three_readers_give_what_python_gives_on_every_sample() {
    let data = data();
    let mut replay = Replay::new();
    for case in list(&data["mode"], "mode") {
        let got = json!(ps::normalize_resubmit_mode(&case["in"]));
        replay.check("normalize_resubmit_mode", &case["in"], &got, &case["out"]);
    }
    for case in list(&data["followups"], "followups") {
        let got = json!(ps::normalize_resubmit_followups(&expand(&case["in"])));
        replay.check(
            "normalize_resubmit_followups",
            &case["in"],
            &got,
            &case["out"],
        );
    }
    for case in list(&data["presets"], "presets") {
        let got = json!(ps::normalize_suffix_presets(&expand(&case["in"])));
        replay.check("normalize_suffix_presets", &case["in"], &got, &case["out"]);
    }
    replay.finish("gap_page_c_prompts readers");
}

#[test]
fn what_a_reader_returns_is_accepted_by_the_check_and_read_again_as_it_is() {
    let data = data();
    for (key, set) in [
        ("resubmit_followups", "followups"),
        ("prompt_suffix_presets", "presets"),
        ("resubmit_mode", "mode"),
    ] {
        for case in list(&data[set], set) {
            let input = expand(&case["in"]);
            let (read, again) = match key {
                "resubmit_followups" => {
                    let once = json!(ps::normalize_resubmit_followups(&input));
                    let twice = json!(ps::normalize_resubmit_followups(&once));
                    (once, twice)
                }
                "prompt_suffix_presets" => {
                    let once = json!(ps::normalize_suffix_presets(&input));
                    let twice = json!(ps::normalize_suffix_presets(&once));
                    (once, twice)
                }
                _ => {
                    let once = json!(ps::normalize_resubmit_mode(&input));
                    let twice = json!(ps::normalize_resubmit_mode(&once));
                    (once, twice)
                }
            };
            assert_eq!(read, again, "{key} reads its own answer again");
            let mut body = Map::new();
            body.insert(key.to_owned(), read);
            assert!(
                ps::unusable_fields(&body).is_empty(),
                "{key} refuses what its reader returned"
            );
        }
    }
    for case in list(&data["settled"], "settled") {
        let name = case["name"].as_str().expect("name");
        let mut body = Map::new();
        body.insert(name.to_owned(), case["in"].clone());
        assert!(ps::unusable_fields(&body).is_empty(), "{name} is readable");
        assert_eq!(
            case["once"], case["twice"],
            "{name} is settled after one read"
        );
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
    let phase_len = |kept: &[Map<String, Value>]| {
        kept.first()
            .and_then(|preset| preset["phase"].as_str())
            .map(|phase| phase.chars().count())
    };
    let mut wrong = Vec::new();
    for c in (0..=0x10_FFFF_u32).filter_map(char::from_u32) {
        let at = c as usize;
        let blank = ps::normalize_resubmit_followups(&json!([c.to_string()])).is_empty();
        let first = ps::normalize_suffix_presets(&json!([{ "phase": format!("{c}x") }]));
        let last = ps::normalize_suffix_presets(&json!([{ "phase": format!("x{c}") }]));
        let mode = ps::normalize_resubmit_mode(&json!(format!("{c}rotate"))) == "rotate";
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
fn the_limits_and_the_cut_count_code_points_as_python_does() {
    let data = data();
    let constants = &data["constants"];
    assert_eq!(constants["modes"], json!(ps::RESUBMIT_MODES));
    assert_eq!(constants["mode_default"], json!(ps::RESUBMIT_MODE_DEFAULT));
    assert_eq!(
        constants["followups_max"],
        json!(ps::RESUBMIT_FOLLOWUPS_MAX)
    );
    assert_eq!(constants["presets_max"], json!(ps::SUFFIX_PRESETS_MAX));
    assert_eq!(constants["text_max"], json!(ps::PROMPT_TEXT_MAX_LENGTH));
    assert_eq!(constants["phase_max"], json!(LOOP_LABEL_MAX_LENGTH));
    assert_eq!(constants["label_max"], json!(HEADER_LABEL_MAX_LENGTH));

    let sentence = "😀".repeat(ps::PROMPT_TEXT_MAX_LENGTH + 3);
    let phase = "😀".repeat(LOOP_LABEL_MAX_LENGTH + 3);
    let label = "😀".repeat(HEADER_LABEL_MAX_LENGTH + 3);
    let followups = ps::normalize_resubmit_followups(&json!([sentence]));
    let presets = ps::normalize_suffix_presets(&json!([{
        "phase": phase, "label": label, "suffix": sentence,
    }]));
    let count = |value: &str| value.chars().count();
    let limits = &data["limits"];
    assert_eq!(limits["sentence"], json!(count(&followups[0])));
    assert_eq!(
        limits["phase"],
        json!(count(presets[0]["phase"].as_str().unwrap_or("")))
    );
    assert_eq!(
        limits["label"],
        json!(count(presets[0]["label"].as_str().unwrap_or("")))
    );
    assert_eq!(
        limits["suffix"],
        json!(count(presets[0]["suffix"].as_str().unwrap_or("")))
    );
}

#[test]
fn the_round_sentence_and_the_suffix_follow_the_tables_of_the_rule_tests() {
    let data = data();
    let mut replay = Replay::new();
    for case in list(&data["picks"]["resubmit"], "resubmit") {
        let args = &case["in"];
        let followups: Vec<String> = list(&args[2], "followups")
            .iter()
            .map(|item| item.as_str().expect("followup").to_owned())
            .collect();
        let got = ps::pick_resubmit_prompt(
            args[0].as_i64().expect("attempt"),
            args[1].as_str().expect("first"),
            &followups,
            args[3].as_str().expect("mode"),
        );
        replay.check("pick_resubmit_prompt", args, &json!(got), &case["out"]);
    }
    for case in list(&data["picks"]["suffix"], "suffix") {
        let args = &case["in"];
        let presets: Vec<Map<String, Value>> = list(&args[1], "presets")
            .iter()
            .map(|item| item.as_object().cloned().unwrap_or_default())
            .collect();
        let got = ps::pick_prompt_suffix(
            args[0].as_str().expect("default"),
            &presets,
            args[2].as_str(),
            args[3].as_str(),
        );
        replay.check("pick_prompt_suffix", args, &json!(got), &case["out"]);
    }
    replay.finish("gap_page_c_prompts picks");
}

#[test]
fn the_bounds_of_the_reply_countdown_are_those_of_python() {
    // test_frontend_input_range_parity: the page ties its number box to these three constants.
    let data = data();
    let constants = &data["constants"];
    assert_eq!(constants["countdown_min"], json!(AUTO_RESUBMIT_TIMEOUT_MIN));
    assert_eq!(constants["countdown_max"], json!(AUTO_RESUBMIT_TIMEOUT_MAX));
    assert_eq!(
        constants["countdown_default"],
        json!(AUTO_RESUBMIT_TIMEOUT_DEFAULT)
    );
}

/// The three keys of a section dump, which is what the sweep of the section model keeps.
fn three_keys(section: &Map<String, Value>) -> Value {
    let mut kept = Map::new();
    for key in [
        "resubmit_followups",
        "resubmit_mode",
        "prompt_suffix_presets",
    ] {
        kept.insert(
            key.to_owned(),
            section.get(key).cloned().unwrap_or(Value::Null),
        );
    }
    Value::Object(kept)
}

#[test]
fn the_section_model_reads_the_three_settings_as_python_does() {
    // TestTheSectionModel: the defaults, the values that are read the same way every time, and
    // the garbage that falls back without taking the section down.
    let data = data();
    let mut replay = Replay::new();
    for case in list(&data["section"]["literals"], "section literals") {
        let got = Value::Object(validate_section("feedback", &case["in"]));
        replay.check("FeedbackSectionConfig", &case["in"], &got, &case["out"]);
    }
    for case in list(&data["section"]["sweep"], "section sweep") {
        let got = three_keys(&validate_section("feedback", &case["in"]));
        replay.check("FeedbackSectionConfig", &case["in"], &got, &case["out"]);
    }
    replay.finish("gap_page_c_prompts section");
}

/// What `get_feedback_config` returns for a `[feedback]` section: the section is validated as the
/// config engine does, and the MCP view clamps and cuts what is left.
fn settings_of(section: &Value) -> FeedbackSettings {
    let mut sections = Map::new();
    sections.insert(
        "feedback".to_owned(),
        Value::Object(validate_section("feedback", section)),
    );
    FeedbackSettings::from_config(&typed_config(&sections).feedback)
}

fn dump(settings: &FeedbackSettings) -> Value {
    json!({
        "timeout": settings.timeout,
        "auto_resubmit_timeout": settings.auto_resubmit_timeout,
        "resubmit_prompt": settings.resubmit_prompt,
        "prompt_suffix": settings.prompt_suffix,
        "resubmit_followups": settings.resubmit_followups,
        "resubmit_mode": settings.resubmit_mode,
        "prompt_suffix_presets": settings.prompt_suffix_presets,
    })
}

#[test]
fn the_server_reads_the_feedback_section_as_python_does() {
    // TestTheServerSideConfig: the model, `get_feedback_config` on a section from before the
    // round, and on unusable values.
    let data = data();
    let mut replay = Replay::new();
    for case in list(&data["server"]["config"], "server config") {
        let got = dump(&settings_of(&case["in"]));
        replay.check("get_feedback_config", &case["in"], &got, &case["out"]);
    }
    replay.finish("gap_page_c_prompts server config");
}

#[test]
fn the_round_sentence_follows_the_configuration_as_python_does() {
    // test_pick_resubmit_text_follows_the_configuration
    let data = data();
    let mut replay = Replay::new();
    for case in list(&data["server"]["text"], "server text") {
        let args = &case["in"];
        let got = settings_of(&args[0]).pick_resubmit_text(
            args[1].as_str().expect("first"),
            args[2].as_i64().expect("attempt"),
        );
        replay.check("pick_resubmit_text", args, &json!(got), &case["out"]);
    }
    replay.finish("gap_page_c_prompts server text");
}

#[test]
fn the_suffix_of_an_answer_follows_the_task_as_python_does() {
    // test_append_prompt_suffix_follows_the_task and
    // test_parse_structured_response_passes_the_task_values_on
    let data = data();
    let mut replay = Replay::new();
    for case in list(&data["server"]["suffix"], "server suffix") {
        let args = &case["in"];
        let got = append_prompt_suffix(
            args[1].as_str().expect("text").to_owned(),
            &settings_of(&args[0]).suffix_settings(),
            args[2].as_str(),
            args[3].as_str(),
        );
        replay.check("_append_prompt_suffix", args, &json!(got), &case["out"]);
    }
    for case in list(&data["server"]["parse"], "server parse") {
        let args = &case["in"];
        let blocks = parse_structured_response(
            &args[1],
            &settings_of(&args[0]).suffix_settings(),
            args[2].as_str(),
            args[3].as_str(),
        )
        .expect("a text answer is read");
        let text = match blocks.last() {
            Some(ContentBlock::Text(text)) => json!(text),
            _ => Value::Null,
        };
        replay.check("parse_structured_response", args, &text, &case["out"]);
    }
    replay.finish("gap_page_c_prompts server suffix");
}

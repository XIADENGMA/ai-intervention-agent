//! Replays `contract/vectors/misc_skill_text.json.gz`, recorded from the text rules of
//! `skill_catalog.py`: the front matter parser, the picker row, the token and the clip, the
//! decode of a file head and the character sets of the patterns.

use ai_intervention_agent::skills::{
    self, Kind, ignorecase_is, is_control, is_slash_safe, is_trigger_continue, is_trigger_start,
};
use aiia_contract::vectors::{self, Replay};
use serde_json::{Value, json};

fn cases<'a>(data: &'a Value, name: &str) -> &'a [Value] {
    data[name]
        .as_array()
        .unwrap_or_else(|| panic!("vector set {name} is missing"))
}

fn text(value: &Value) -> &str {
    value.as_str().expect("a recorded text")
}

fn kind_of(value: &Value) -> Kind {
    match text(value) {
        "skill" => Kind::Skill,
        "command" => Kind::Command,
        other => panic!("unknown kind {other}"),
    }
}

fn from_hex(hex: &str) -> Vec<u8> {
    (0..hex.len())
        .step_by(2)
        .map(|at| u8::from_str_radix(&hex[at..at + 2], 16).expect("hex byte"))
        .collect()
}

/// One flag per code point: is it inside one of the recorded `[first, last]` ranges.
fn membership(ranges: &Value) -> Vec<bool> {
    let mut flags = vec![false; 0x11_0000];
    for range in ranges.as_array().expect("ranges") {
        let (first, last) = (
            usize::try_from(range[0].as_u64().expect("first")).expect("code point"),
            usize::try_from(range[1].as_u64().expect("last")).expect("code point"),
        );
        flags[first..=last].fill(true);
    }
    flags
}

fn every_char() -> impl Iterator<Item = (usize, char)> {
    (0..=0x10FFFF_u32)
        .filter_map(|cp| char::from_u32(cp).map(|c| (usize::try_from(cp).expect("code point"), c)))
}

#[test]
fn front_matter_scalars_and_body_match() {
    let data = vectors::load("misc_skill_text").expect("load vectors");
    let mut replay = Replay::new();
    for case in cases(&data, "frontmatter") {
        let (meta, body) = skills::parse_frontmatter(text(&case[0]));
        let pairs: Vec<Value> = meta
            .iter()
            .map(|(key, value)| json!([key, value]))
            .collect();
        replay.check(
            "parse_frontmatter",
            &case[0],
            &json!([pairs, body]),
            &json!([case[1], case[2]]),
        );
    }
    replay.finish("misc_skill_text frontmatter");
}

#[test]
fn picker_rows_match() {
    let data = vectors::load("misc_skill_text").expect("load vectors");
    let mut replay = Replay::new();
    for case in cases(&data, "entries") {
        let got = skills::build_entry(
            text(&case[0]),
            text(&case[1]),
            kind_of(&case[2]),
            text(&case[3]),
        )
        .map(|entry| entry.to_json());
        replay.check(
            "build_entry",
            &json!([case[0], case[1], case[2], case[3]]),
            &json!(got),
            &case[4],
        );
    }
    replay.finish("misc_skill_text entries");
}

#[test]
fn slash_tokens_match() {
    let data = vectors::load("misc_skill_text").expect("load vectors");
    let mut replay = Replay::new();
    for case in cases(&data, "tokens") {
        let got = skills::slash_token(text(&case[0]), text(&case[1]), text(&case[2]));
        replay.check(
            "slash_token",
            &json!([case[0], case[1], case[2]]),
            &json!(got),
            &case[3],
        );
    }
    replay.finish("misc_skill_text tokens");
}

#[test]
fn clips_match() {
    let data = vectors::load("misc_skill_text").expect("load vectors");
    let mut replay = Replay::new();
    for case in cases(&data, "clips") {
        let limit = usize::try_from(case[1].as_u64().expect("limit")).expect("small limit");
        let got = skills::clip(text(&case[0]), limit);
        replay.check("clip", &json!([case[0], case[1]]), &json!(got), &case[2]);
    }
    replay.finish("misc_skill_text clips");
}

#[test]
fn a_file_head_decodes_as_python_replaces_bad_bytes() {
    let data = vectors::load("misc_skill_text").expect("load vectors");
    let mut replay = Replay::new();
    for case in cases(&data, "decode") {
        let got = skills::decode_head(&from_hex(text(&case[0])));
        replay.check("decode_head", &case[0], &json!(got), &case[1]);
    }
    replay.finish("misc_skill_text decode");
}

#[test]
fn character_classes_match_the_patterns_for_every_code_point() {
    let data = vectors::load("misc_skill_text").expect("load vectors");
    let classes = &data["classes"];
    type Class = (&'static str, fn(char) -> bool);
    let checks: [Class; 4] = [
        ("trigger_start", is_trigger_start),
        ("trigger_continue", is_trigger_continue),
        ("slash_safe", is_slash_safe),
        ("control", is_control),
    ];
    let mut wrong = Vec::new();
    for (name, check) in checks {
        let flags = membership(&classes[name]);
        for (cp, c) in every_char() {
            if check(c) != flags[cp] {
                wrong.push(format!("{name} U+{cp:04X}"));
            }
        }
    }
    assert!(
        wrong.is_empty(),
        "{} differences, first: {:?}",
        wrong.len(),
        &wrong[..wrong.len().min(10)]
    );
}

#[test]
fn the_letters_of_the_trigger_label_match_the_same_characters() {
    let data = vectors::load("misc_skill_text").expect("load vectors");
    let letters = data["letters"].as_object().expect("letters");
    assert_eq!(letters.len(), 11);
    let mut wrong = Vec::new();
    for (key, ranges) in letters {
        let letter = key.chars().last().expect("letter");
        let flags = membership(ranges);
        for (cp, c) in every_char() {
            if ignorecase_is(c, letter) != flags[cp] {
                wrong.push(format!("{key} U+{cp:04X}"));
            }
        }
    }
    assert!(
        wrong.is_empty(),
        "{} differences, first: {:?}",
        wrong.len(),
        &wrong[..wrong.len().min(10)]
    );
}

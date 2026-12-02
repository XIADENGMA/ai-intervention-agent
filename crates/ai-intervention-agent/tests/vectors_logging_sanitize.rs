//! Replays `contract/vectors/logging_sanitize.json.gz`, recorded from `enhanced_logging.py`.

use ai_intervention_agent::logging::{LogSanitizer, REDACTED, sanitize_log_text};
use aiia_contract::vectors::{self, Replay};
use serde_json::{Value, json};

fn text(value: &Value) -> &str {
    value.as_str().expect("a string")
}

/// Inclusive `[first, last]` code point ranges from a recorded list.
fn ranges(value: &Value) -> Vec<(u32, u32)> {
    value
        .as_array()
        .expect("ranges")
        .iter()
        .map(|pair| {
            let first = pair[0].as_u64().expect("first");
            let last = pair[1].as_u64().expect("last");
            (
                u32::try_from(first).expect("code point"),
                u32::try_from(last).expect("code point"),
            )
        })
        .collect()
}

fn contains(ranges: &[(u32, u32)], code_point: u32) -> bool {
    let after = ranges.partition_point(|(_, last)| *last < code_point);
    ranges
        .get(after)
        .is_some_and(|(first, _)| *first <= code_point)
}

#[test]
fn sanitizer_matches_python() {
    let data = vectors::load("logging_sanitize").expect("load vectors");
    assert_eq!(data["redacted"], json!(REDACTED));
    let sanitizer = LogSanitizer::new();
    let mut replay = Replay::new();
    for case in data["cases"].as_array().expect("cases") {
        let input = &case["in"];
        replay.check(
            "LogSanitizer.sanitize",
            input,
            &json!(sanitizer.sanitize(text(input))),
            &case["sanitize"],
        );
        replay.check(
            "sanitize_log_text",
            input,
            &json!(sanitize_log_text(text(input))),
            &case["text"],
        );
    }
    replay.finish("logging_sanitize");
}

/// Builds the text that a probe puts one character into. The recorder has the same list.
fn probe_text(name: &str, c: char) -> String {
    match name {
        "word_after_token" => format!("hf_{}{c}", "a".repeat(34)),
        "word_before_token" => format!("{c}hf_{}", "a".repeat(34)),
        "space_before_separator" => format!("password{c}=abcdefg"),
        "space_after_separator" => format!("password={c}abcdef"),
        "space_is_not_value" => format!("password={c}abcde"),
        "space_inside_value" => format!("password=x{c}yyyyy"),
        "space_in_url_user" => format!("http://u{c}:p@h"),
        "space_in_url_password" => format!("http://u:p{c}q@h"),
        other => panic!("unknown probe {other}"),
    }
}

#[test]
fn word_and_space_characters_decide_like_python() {
    let data = vectors::load("logging_sanitize").expect("load vectors");
    let unassigned = ranges(&data["unassigned"]);
    let sanitizer = LogSanitizer::new();
    let probes = data["probes"].as_object().expect("probes");
    assert_eq!(probes.len(), 8);

    for (name, probe) in probes {
        let domain = ranges(&probe["domain"]);
        let changed = ranges(&probe["changed"]);
        let mut checked = 0;
        let mut wrong = Vec::new();
        for c in (0..=0x10_ffff_u32).filter_map(char::from_u32) {
            let code_point = u32::from(c);
            if !contains(&domain, code_point) || contains(&unassigned, code_point) {
                continue;
            }
            let input = probe_text(name, c);
            let redacted = sanitizer.sanitize(&input) != input.as_str();
            checked += 1;
            if redacted != contains(&changed, code_point) {
                wrong.push(format!("U+{code_point:04X}"));
            }
        }
        assert!(checked > 100, "{name}: only {checked} code points probed");
        assert!(
            wrong.is_empty(),
            "{name}: {} code points differ from Python, first {:?}",
            wrong.len(),
            &wrong[..wrong.len().min(12)]
        );
    }
}

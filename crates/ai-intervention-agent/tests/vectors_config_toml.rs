//! Replays `contract/vectors/config_toml.json.gz`, recorded from `config_modules/toml_engine.py`
//! and tomlkit.
//!
//! Parsing, the fresh dump and the data comparators must match Python text for text. The save
//! that keeps comments is compared text for text as well. Where `toml_edit` lays out a file
//! otherwise than tomlkit, the file must still mean the same and keep every comment, and the
//! number of such cases must not grow.

use ai_intervention_agent::config::toml_engine::{
    contains_toml_data, identical_toml_data, merged_toml_data, parse_toml, same_toml_data,
    save_network_security_toml, save_toml_with_comments, toml_as_intended,
};
use aiia_contract::vectors::{self, Replay};
use serde_json::{Map, Value, json};

fn list<'a>(value: &'a Value, what: &str) -> &'a [Value] {
    value
        .as_array()
        .unwrap_or_else(|| panic!("vector set {what} is missing"))
}

fn object(value: &Value) -> &Map<String, Value> {
    value.as_object().expect("an object")
}

fn outcome<E>(result: Result<String, E>) -> Value {
    match result {
        Ok(text) => json!({"ok": text}),
        Err(_) => json!({"error": true}),
    }
}

#[test]
fn parsing_matches_python() {
    let data = vectors::load("config_toml").expect("load vectors");
    let mut replay = Replay::new();
    for case in list(&data["parse"], "parse") {
        let text = case["in"].as_str().expect("text");
        let got = match parse_toml(text) {
            Ok(map) => json!({"ok": map}),
            Err(_) => json!({"error": true}),
        };
        replay.check("parse", &case["in"], &got, &case["out"]);
    }
    replay.finish("config_toml parse");
}

#[test]
fn fresh_dump_matches_python() {
    let data = vectors::load("config_toml").expect("load vectors");
    let mut replay = Replay::new();
    for case in list(&data["dump"], "dump") {
        let got = outcome(save_toml_with_comments(None, object(&case["in"])));
        replay.check("dump", &case["in"], &got, &case["out"]);
    }
    replay.finish("config_toml dump");
}

#[test]
fn comparators_match_python() {
    let data = vectors::load("config_toml").expect("load vectors");
    let mut replay = Replay::new();
    for case in list(&data["compare"], "compare") {
        let input = &case["in"];
        let (left, right) = (&input["left"], &input["right"]);
        let got = match input["fn"].as_str().expect("name") {
            "same" => json!(same_toml_data(left, right)),
            "identical" => json!(identical_toml_data(left, right)),
            "contains" => json!(contains_toml_data(left, right)),
            "merged" => merged_toml_data(left, right),
            other => panic!("unknown comparator {other}"),
        };
        replay.check("compare", input, &got, &case["out"]);
    }
    replay.finish("config_toml compare");
}

#[test]
fn check_of_written_text_matches_python() {
    let data = vectors::load("config_toml").expect("load vectors");
    let mut replay = Replay::new();
    for case in list(&data["intended"], "intended") {
        let input = &case["in"];
        let (text, original) = (&input["text"], &input["original"]);
        let got = outcome(toml_as_intended(
            text.as_str().expect("text"),
            original.as_str().expect("original"),
            object(&input["updates"]),
        ));
        replay.check("intended", input, &got, &case["out"]);
    }
    replay.finish("config_toml intended");
}

/// Not in the recorded set: JSON cannot hold these, so the port reads them as text, and it
/// refuses an integer that does not fit 64 bits where tomlkit reads it.
#[test]
fn values_that_json_cannot_hold() {
    let cases = [
        ("a = 1979-05-27\n", json!({"ok": {"a": "1979-05-27"}})),
        ("a = 07:32:00\n", json!({"ok": {"a": "07:32:00"}})),
        (
            "a = 1979-05-27T07:32:00Z\n",
            json!({"ok": {"a": "1979-05-27T07:32:00Z"}}),
        ),
        (
            "a = inf\nb = -inf\nc = nan\n",
            json!({"ok": {"a": "inf", "b": "-inf", "c": "nan"}}),
        ),
        (
            "a = 9223372036854775807\n",
            json!({"ok": {"a": 9223372036854775807_i64}}),
        ),
        ("a = 9223372036854775808\n", json!({"error": true})),
        ("a = -9223372036854775809\n", json!({"error": true})),
    ];
    for (text, want) in cases {
        let got = match parse_toml(text) {
            Ok(map) => json!({"ok": map}),
            Err(_) => json!({"error": true}),
        };
        assert_eq!(got, want, "{text:?}");
    }
}

/// The comment text of a file: whole comment lines and the notes after a value.
fn comment_marks(text: &str) -> Vec<String> {
    text.lines()
        .filter_map(|line| {
            let trimmed = line.trim();
            if trimmed.starts_with('#') {
                Some(trimmed.to_owned())
            } else {
                line.find(" #").map(|at| line[at..].trim_end().to_owned())
            }
        })
        .collect()
}

/// Both texts mean the same and the text from Rust keeps every comment of the text from Python.
fn same_meaning(got: &str, want: &str) -> bool {
    let (Ok(a), Ok(b)) = (parse_toml(got), parse_toml(want)) else {
        return false;
    };
    same_toml_data(&Value::Object(a), &Value::Object(b))
        && comment_marks(want).iter().all(|mark| got.contains(mark))
}

/// What a save has to mean when the file from Python does not mean it: the data of the file
/// before the save, with the updates laid over it.
fn means_what_was_asked(text: &str, original: &str, updates: &Map<String, Value>) -> bool {
    let Ok(before) = parse_toml(original) else {
        return false;
    };
    let expected = merged_toml_data(&Value::Object(before), &Value::Object(updates.clone()));
    parse_toml(text).is_ok_and(|data| same_toml_data(&Value::Object(data), &expected))
}

#[derive(Default)]
struct Saves {
    total: usize,
    exact: usize,
    same_meaning: usize,
    python_flawed: usize,
    wrong: Vec<String>,
    different: Vec<String>,
}

/// The lines around the first difference of two texts, from both ends.
fn window(got: &str, want: &str) -> String {
    let (g, w): (Vec<&str>, Vec<&str>) = (got.lines().collect(), want.lines().collect());
    let start = g.iter().zip(&w).take_while(|(a, b)| a == b).count();
    let from = start.saturating_sub(2);
    let show = |lines: &[&str]| {
        lines
            .iter()
            .skip(from)
            .take(9)
            .map(|line| line.chars().take(90).collect::<String>())
            .collect::<Vec<_>>()
            .join("\n    ")
    };
    format!("  rust:\n    {}\n  python:\n    {}", show(&g), show(&w))
}

impl Saves {
    /// `updates` is what the save was asked to write. It is read only for a save where tomlkit
    /// wrote a file that does not mean it.
    fn record(
        &mut self,
        what: &str,
        case: &Value,
        got: &Value,
        updates: impl FnOnce() -> Map<String, Value>,
    ) {
        let (input, want) = (&case["in"], &case["out"]);
        self.total += 1;
        if got == want {
            self.exact += 1;
            return;
        }
        if case["flaw"].as_bool() == Some(true)
            && let (Some(original), Some(text)) = (input["original"].as_str(), got["ok"].as_str())
            && means_what_was_asked(text, original, &updates())
        {
            self.python_flawed += 1;
            return;
        }
        if let Ok(path) = std::env::var("AIIA_DUMP_DIFFS") {
            use std::io::Write;
            let line = json!({"what": what, "n": self.total, "in": input, "rust": got, "py": want});
            let mut file = std::fs::OpenOptions::new()
                .create(true)
                .append(true)
                .open(path)
                .expect("dump file");
            writeln!(file, "{line}").expect("write dump");
        }
        let both_ok = got["ok"].as_str().zip(want["ok"].as_str());
        let shown = input.to_string();
        let small = if shown.len() < 300 {
            format!("\n  input: {shown}")
        } else {
            String::new()
        };
        let note = match both_ok {
            Some((g, w)) => format!("{what} #{}{small}\n{}", self.total, window(g, w)),
            None => format!(
                "{what} #{}{small}\n  rust:  {got}\n  python: {want}",
                self.total
            ),
        };
        match both_ok {
            Some((g, w)) if same_meaning(g, w) => {
                self.same_meaning += 1;
                self.different.push(note);
            }
            _ => self.wrong.push(note),
        }
    }
}

fn clip(text: &str) -> String {
    text.chars().take(1800).collect()
}

fn check_saves(name: &str, saves: &Saves, allowed: usize) {
    assert!(saves.total > 0, "{name}: no vectors were replayed");
    assert!(
        saves.wrong.is_empty(),
        "{name}: {} of {} saves differ from Python in meaning. First ones:\n{}",
        saves.wrong.len(),
        saves.total,
        saves
            .wrong
            .iter()
            .take(6)
            .map(|note| clip(note))
            .collect::<Vec<_>>()
            .join("\n")
    );
    assert!(
        saves.same_meaning == allowed,
        "{name}: {} of {} saves are laid out otherwise than tomlkit does (known {allowed}), {} are byte for byte. Change the known count only with a reason. First ones:\n{}",
        saves.same_meaning,
        saves.total,
        saves.exact,
        saves
            .different
            .iter()
            .take(8)
            .map(|note| clip(note))
            .collect::<Vec<_>>()
            .join("\n")
    );
    eprintln!(
        "{name}: {} saves, {} byte for byte, {} laid out otherwise, {} where Python wrote a file that means something else",
        saves.total, saves.exact, saves.same_meaning, saves.python_flawed
    );
}

/// Saves where `toml_edit` lays the file out otherwise than tomlkit does, and where the file still
/// means the same and keeps every comment. The causes are in `docs/rust-rewrite/api/config.md`.
/// All of them start from a hand-written file of an unusual shape: CRLF line ends, dotted keys,
/// inline tables, a header with spaces inside the brackets, or tables out of order. A file that
/// this program wrote, or the shipped template, never has them. The edits that move an item and
/// the tables without a header of their own are exact, see `vectors_config_toml_edits.rs`.
const SAVE_LAYOUT_DIFFERENCES: usize = 75;
const NETWORK_SAVE_LAYOUT_DIFFERENCES: usize = 22;

#[test]
fn save_keeps_comments_like_python() {
    let data = vectors::load("config_toml").expect("load vectors");
    let mut saves = Saves::default();
    for case in list(&data["save"], "save") {
        let input = &case["in"];
        let original = input["original"].as_str();
        let config = object(&input["config"]);
        let got = outcome(save_toml_with_comments(original, config));
        saves.record("save", case, &got, || {
            config
                .iter()
                .filter(|(key, _)| key.as_str() != "network_security")
                .map(|(key, value)| (key.clone(), value.clone()))
                .collect()
        });
    }
    check_saves("config_toml save", &saves, SAVE_LAYOUT_DIFFERENCES);
}

#[test]
fn network_security_save_matches_python() {
    let data = vectors::load("config_toml").expect("load vectors");
    let mut saves = Saves::default();
    for case in list(&data["save_ns"], "save_ns") {
        let input = &case["in"];
        let original = input["original"].as_str();
        let ns = object(&input["ns"]);
        let got = outcome(save_network_security_toml(original, ns));
        saves.record("save_ns", case, &got, || {
            Map::from_iter([("network_security".to_owned(), Value::Object(ns.clone()))])
        });
    }
    check_saves(
        "config_toml save_ns",
        &saves,
        NETWORK_SAVE_LAYOUT_DIFFERENCES,
    );
}

//! Replays `contract/vectors/service_gap_replace_switch.json`: what a `config.toml` makes of the
//! key `web_ui.replace_older_web_ui`.
//!
//! Locks `tests/test_an_older_web_ui_that_nobody_uses_is_replaced.py`: `TestTheSwitchValue` (the
//! 34 values of `_switch_is_on`), `TestTheSwitchComesFromTheFile` (the key in a real file) and
//! `test_it_is_on_in_a_config_that_says_nothing`. The Rust port has no `_switch_is_on`. The loader
//! of the file gives the bool, so the replay runs the whole path from the text of the file.
//! `None` and `object()` of the Python lists cannot come out of a TOML file, so no case holds them.
//!
//! The word `Disabled` is the one that the two ends of Python disagree on: `_switch_is_on` calls it
//! off, and the validation of the file does not read it, so the key keeps its default. The file
//! decides, and so do the cases.

use ai_intervention_agent::config::ConfigHandle;
use ai_intervention_agent::mcp::settings::WebUiSettings;
use aiia_contract::vectors::{self, Replay};
use serde_json::{Value, json};

/// The switch that the manager reads from a file whose `[web_ui]` table holds `line`.
fn switch_from_file(line: Option<&str>) -> bool {
    let dir = tempfile::tempdir().expect("temp dir");
    let path = dir.path().join("config.toml");
    let body = match line {
        None => "port = 8080".to_owned(),
        Some(line) => format!("replace_older_web_ui = {line}"),
    };
    std::fs::write(&path, format!("[web_ui]\n{body}\n")).expect("write the file");
    let handle = ConfigHandle::open(path.to_str().expect("a path of text"));
    let (settings, _) =
        WebUiSettings::from_config(&handle.snapshot(), &|_| None).expect("settings");
    settings.replace_older_web_ui
}

#[test]
fn the_switch_of_a_file_is_the_one_python_reads() {
    let data = vectors::load("service_gap_replace_switch").expect("load vectors");
    let mut replay = Replay::new();
    for case in data["cases"].as_array().expect("cases") {
        let line = case["line"].as_str();
        let got = json!(switch_from_file(line));
        replay.check("replace_older_web_ui", &case["line"], &got, &case["out"]);
    }
    replay.finish("service_gap_replace_switch");
}

#[test]
fn the_cases_hold_every_value_of_the_python_lists() {
    let data = vectors::load("service_gap_replace_switch").expect("load vectors");
    let lines: Vec<Value> = data["cases"]
        .as_array()
        .expect("cases")
        .iter()
        .map(|case| case["line"].clone())
        .collect();
    // `test_what_turns_it_off` and `test_everything_else_leaves_it_on`, as TOML.
    for line in [
        "false",
        "0",
        "0.0",
        "\"false\"",
        "\"False\"",
        "\"FALSE\"",
        "\" false \"",
        "\"0\"",
        "\"no\"",
        "\"No\"",
        "\"n\"",
        "\"off\"",
        "\"OFF\"",
        "\"Disabled\"",
        "true",
        "1",
        "2",
        "-1",
        "0.5",
        "\"true\"",
        "\"TRUE\"",
        "\"1\"",
        "\"yes\"",
        "\"on\"",
        "\"y\"",
        "\"\"",
        "\"  \"",
        "\"maybe\"",
        "\"falsey\"",
        "\"nope\"",
        "[]",
        "{}",
        // `TestTheSwitchComesFromTheFile`.
        "\"nonsense\"",
        "3.5",
    ] {
        assert!(lines.contains(&json!(line)), "line {line}");
    }
    assert!(lines.contains(&Value::Null), "the file without the key");
}

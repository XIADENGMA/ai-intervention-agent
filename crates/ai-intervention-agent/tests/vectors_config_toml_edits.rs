//! Replays `contract/vectors/config_toml_edits.json.gz`, recorded from `_save_toml_with_comments`
//! and tomlkit on files where an edit moves an item.
//!
//! The edits turn an array of tables into an empty array and back, add a key next to them,
//! and change arrays in place. Every file has blank lines and comments around the item, a table
//! or an array of tables after it, or the end of the file after it. The text of each save must
//! match tomlkit byte for byte.

use std::collections::BTreeMap;

use ai_intervention_agent::config::toml_engine::save_toml_with_comments;
use aiia_contract::vectors;
use serde_json::{Map, Value, json};

/// The lines around the first difference of two texts, from both ends.
fn window(got: &str, want: &str) -> String {
    let (g, w): (Vec<&str>, Vec<&str>) = (got.lines().collect(), want.lines().collect());
    let start = g.iter().zip(&w).take_while(|(a, b)| a == b).count();
    let from = start.saturating_sub(2);
    let show = |lines: &[&str]| {
        lines
            .iter()
            .skip(from)
            .take(8)
            .map(|line| format!("{:?}", line.chars().take(70).collect::<String>()))
            .collect::<Vec<_>>()
            .join("\n    ")
    };
    format!("  rust:\n    {}\n  python:\n    {}", show(&g), show(&w))
}

/// The family of a case for the summary: the first word and the edit at the end of its name.
fn family(name: &str) -> String {
    let first = name.split(' ').next().unwrap_or("");
    let edit = name.rsplit(' ').next().unwrap_or("");
    format!("{first} {edit}")
}

#[test]
fn saves_that_move_an_item_match_tomlkit() {
    let data = vectors::load("config_toml_edits").expect("load vectors");
    let cases = data["save"].as_array().expect("save cases");
    let mut groups: BTreeMap<String, (usize, usize, String)> = BTreeMap::new();
    let mut wrong = 0;
    // `AIIA_ONLY=part` replays the cases with `part` in their name, and `AIIA_DUMP_DIFFS=file`
    // writes the cases that differ to `file`, one JSON line each.
    let only = std::env::var("AIIA_ONLY").ok();
    for case in cases {
        let name = case["name"].as_str().expect("name");
        if only
            .as_ref()
            .is_some_and(|part| !name.contains(part.as_str()))
        {
            continue;
        }
        let input = &case["in"];
        let original = input["original"].as_str().expect("original");
        let config: &Map<String, Value> = input["config"].as_object().expect("config");
        let got = match save_toml_with_comments(Some(original), config) {
            Ok(text) => json!({"ok": text}),
            Err(_) => json!({"error": true}),
        };
        let entry = groups.entry(family(name)).or_default();
        entry.0 += 1;
        if got != case["out"] {
            wrong += 1;
            entry.1 += 1;
            if let Ok(path) = std::env::var("AIIA_DUMP_DIFFS") {
                use std::io::Write;
                let line = json!({"name": name, "in": input, "rust": got, "py": case["out"]});
                let mut file = std::fs::OpenOptions::new()
                    .create(true)
                    .append(true)
                    .open(path)
                    .expect("dump file");
                writeln!(file, "{line}").expect("write dump");
            }
            if entry.2.is_empty() {
                let note = match (got["ok"].as_str(), case["out"]["ok"].as_str()) {
                    (Some(g), Some(w)) => window(g, w),
                    _ => format!("  rust: {got}\n  python: {}", case["out"]),
                };
                entry.2 = format!("{name}\n  original: {original:?}\n{note}");
            }
        }
    }
    if wrong > 0 {
        let mut counts = String::new();
        let mut report = String::new();
        for (family, (total, bad, first)) in &groups {
            if *bad > 0 {
                counts.push_str(&format!("{family}: {bad} of {total}\n"));
                report.push_str(&format!("{family}\n{first}\n"));
            }
        }
        panic!(
            "{wrong} of {} saves differ from tomlkit.\n{counts}\n{}",
            cases.len(),
            report.chars().take(5000).collect::<String>()
        );
    }
}

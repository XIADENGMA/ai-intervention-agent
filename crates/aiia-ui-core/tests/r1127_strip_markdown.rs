//! Golden replay for R1127 `strip_markdown` against the page oracle table (154 cases).
//! Expected values are strip then collapse with JS `/\s+/g` → single space + trim.

use aiia_ui_core::js;
use aiia_ui_core::notify::strip_markdown;
use serde_json::Value;

const GOLDENS: &str = include_str!("r1127_strip_markdown.json");

fn collapse(text: &str) -> String {
    text.split(js::is_space)
        .filter(|word| !word.is_empty())
        .collect::<Vec<_>>()
        .join(" ")
}

#[test]
fn strip_markdown_matches_r1127_goldens() {
    let cases: Vec<Value> = serde_json::from_str(GOLDENS).expect("r1127 goldens are JSON");
    assert_eq!(cases.len(), 154, "expected 154 goldens");

    let mut failures: Vec<String> = Vec::new();
    for case in &cases {
        let group = case["group"].as_str().unwrap_or("?");
        let name = case["name"].as_str().unwrap_or("?");
        let input = case["input"]
            .as_str()
            .unwrap_or_else(|| panic!("{group}/{name} input"));
        let expected = case["expected"]
            .as_str()
            .unwrap_or_else(|| panic!("{group}/{name} expected"));
        let got = collapse(&strip_markdown(input));
        if got != expected {
            failures.push(format!(
                "{group}/{name}\n  got:  {got:?}\n  want: {expected:?}\n  raw strip: {:?}",
                strip_markdown(input)
            ));
        }
    }

    assert!(
        failures.is_empty(),
        "{}/{} failed:\n{}",
        failures.len(),
        cases.len(),
        failures.join("\n")
    );
}

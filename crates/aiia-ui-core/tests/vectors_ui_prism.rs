//! Checks the table and the limit of `aiia_ui_core::prism` against `code-highlight.js`.
//!
//! The recorder is `tools/golden/js/ui_prism.mjs`. It cuts the `COMPONENTS` literal and the
//! `MAX_CODE_CHARS` constant out of the real script. The loads that the table drives are replayed
//! by `crates/aiia-ui/tests/vectors_ui_prism.rs`. Here the script addresses that the plugin built
//! are checked against `script_url`.

use aiia_contract::vectors::load;
use aiia_ui_core::prism::{self, COMPONENTS, MAX_CODE_CHARS};
use serde_json::Value;

fn strings(value: &Value) -> Vec<String> {
    value
        .as_array()
        .expect("an array")
        .iter()
        .map(|item| item.as_str().expect("a string").to_owned())
        .collect()
}

#[test]
fn the_table_is_the_one_of_the_script_in_the_same_order() {
    let vectors = load("ui_prism").unwrap();
    let recorded = vectors["components"].as_array().unwrap();
    assert_eq!(recorded.len(), COMPONENTS.len());
    for (want, got) in recorded.iter().zip(COMPONENTS) {
        assert_eq!(want["name"].as_str().unwrap(), got.name);
        assert_eq!(strings(&want["requires"]), got.requires, "{}", got.name);
        assert_eq!(strings(&want["aliases"]), got.aliases, "{}", got.name);
    }
}

#[test]
fn the_limit_is_the_one_of_the_script() {
    let vectors = load("ui_prism").unwrap();
    assert_eq!(
        vectors["max_chars"].as_u64().unwrap() as usize,
        MAX_CODE_CHARS
    );
    for scenario in vectors["scenarios"].as_array().unwrap() {
        assert_eq!(
            scenario["max_chars"].as_u64().unwrap() as usize,
            MAX_CODE_CHARS
        );
    }
}

#[test]
fn every_name_and_alias_of_the_script_finds_its_component() {
    let vectors = load("ui_prism").unwrap();
    for entry in vectors["components"].as_array().unwrap() {
        let name = entry["name"].as_str().unwrap();
        assert_eq!(prism::component_of(name).map(|c| c.name), Some(name));
        for alias in strings(&entry["aliases"]) {
            assert_eq!(
                prism::component_of(&alias).map(|c| c.name),
                Some(name),
                "{alias}"
            );
        }
    }
}

#[test]
fn the_script_addresses_of_the_recording_are_the_ones_the_rule_builds() {
    let vectors = load("ui_prism").unwrap();
    let mut checked = 0;
    for scenario in vectors["scenarios"].as_array().unwrap() {
        let version = scenario["version"].as_str().unwrap_or("");
        for step in scenario["results"].as_array().unwrap() {
            for effect in step["effects"].as_array().unwrap() {
                let Some(url) = effect.as_str().and_then(|e| e.strip_prefix("script ")) else {
                    continue;
                };
                let name = url
                    .rsplit("/prism-")
                    .next()
                    .and_then(|rest| rest.split(".min.js").next())
                    .expect("a component address");
                assert_eq!(
                    prism::script_url(name, version),
                    url,
                    "{}",
                    scenario["name"]
                );
                checked += 1;
            }
        }
    }
    assert!(checked > 60, "{checked} addresses");
}

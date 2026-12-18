//! The file that ships as a new config (`config.toml.default`) and the defaults of the code say
//! the same.
//!
//! A new install gets a copy of the template, so its user reads the template. A user with a short
//! file has no value for some key, so the code gives the default. Both must be one value. The
//! two long texts of `[feedback]` are the keys that can drift: each is written in the template
//! and in the code.

use ai_intervention_agent::config::model::{
    FeedbackConfig, PROMPT_SUFFIX_DEFAULT, RESUBMIT_PROMPT_DEFAULT,
};
use ai_intervention_agent::config::paths::DEFAULT_CONFIG_TEMPLATE;
use ai_intervention_agent::config::toml_engine::parse_toml;
use serde_json::{Value, json};

fn template_section(name: &str) -> Value {
    let data = parse_toml(DEFAULT_CONFIG_TEMPLATE).expect("the template of the config file parses");
    data[name].clone()
}

#[test]
fn the_template_has_the_two_texts_of_the_code() {
    let section = template_section("feedback");

    assert_eq!(section["resubmit_prompt"], json!(RESUBMIT_PROMPT_DEFAULT));
    assert_eq!(section["prompt_suffix"], json!(PROMPT_SUFFIX_DEFAULT));
}

#[test]
fn the_suffix_starts_a_new_paragraph_and_the_prompt_does_not() {
    // The suffix is added to the end of a reply, so it has to start on a line of its own. The
    // prompt is the whole reply, so white space around it would be noise.
    assert!(PROMPT_SUFFIX_DEFAULT.starts_with("\n\n"));
    assert!(!RESUBMIT_PROMPT_DEFAULT.starts_with(char::is_whitespace));
    assert!(!RESUBMIT_PROMPT_DEFAULT.ends_with(char::is_whitespace));
}

#[test]
fn every_key_that_the_template_sets_has_the_default_of_the_code() {
    let section = template_section("feedback");
    let defaults = serde_json::to_value(FeedbackConfig::default()).expect("the default is JSON");
    let keys = section.as_object().expect("a table");
    assert!(!keys.is_empty(), "the template has a [feedback] section");

    for (key, value) in keys {
        let default = defaults
            .get(key)
            .unwrap_or_else(|| panic!("the template sets [feedback] {key}, the code has no field"));
        assert_eq!(value, default, "[feedback] {key}");
    }
}

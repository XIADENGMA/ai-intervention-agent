//! Replays `contract/vectors/config_sections.json[.gz]`, recorded from the section models of
//! `shared_types.py` and `ConfigManager._validate_section`.

use ai_intervention_agent::config::coerce;
use ai_intervention_agent::config::model::Config;
use ai_intervention_agent::config::sections::{self, SECTION_NAMES, validate_section_detailed};
use aiia_contract::vectors::{self, Replay};
use serde_json::{Map, Value, json};

fn list<'a>(value: &'a Value, what: &str) -> &'a [Value] {
    value
        .as_array()
        .unwrap_or_else(|| panic!("vector set {what} is missing"))
}

fn text<'a>(value: &'a Value, what: &str) -> &'a str {
    value
        .as_str()
        .unwrap_or_else(|| panic!("{what} is not a string"))
}

fn number(value: &Value, what: &str) -> f64 {
    value
        .as_f64()
        .unwrap_or_else(|| panic!("{what} is not a number"))
}

#[test]
fn defaults_match_python() {
    let data = vectors::load("config_sections").expect("load vectors");
    let mut replay = Replay::new();
    let want = data["defaults"].as_object().expect("defaults");
    for name in SECTION_NAMES {
        let got = Value::Object(sections::section_defaults(name).expect("a model"));
        replay.check("section_defaults", &json!(name), &got, &want[name]);
    }
    replay.check(
        "default_config",
        &json!("all"),
        &Value::Object(sections::default_config()),
        &data["defaults"],
    );
    replay.finish("config_sections defaults");
}

#[test]
fn every_field_matches_python() {
    let data = vectors::load("config_sections").expect("load vectors");
    let mut replay = Replay::new();
    for group in list(&data["fields"], "fields") {
        let section = text(&group["section"], "section");
        let field = text(&group["field"], "field");
        for case in list(&group["cases"], "cases") {
            let mut raw = Map::new();
            raw.insert(field.to_owned(), case["in"].clone());
            let checked = validate_section_detailed(section, &Value::Object(raw));
            let got = checked.values.get(field).cloned().unwrap_or(Value::Null);
            let what = format!("{section}.{field}");
            replay.check(&what, &case["in"], &got, &case["out"]);
            let bad = json!(checked.unreadable.iter().any(|name| name == field));
            replay.check(
                &format!("{what} unreadable"),
                &case["in"],
                &bad,
                &case["bad"],
            );
        }
    }
    replay.finish("config_sections fields");
}

#[test]
fn whole_sections_match_python() {
    let data = vectors::load("config_sections").expect("load vectors");
    let mut replay = Replay::new();
    for case in list(&data["sections"], "sections") {
        let section = text(&case["section"], "section");
        let checked = validate_section_detailed(section, &case["in"]);
        let got = Value::Object(checked.values.clone());
        replay.check(section, &case["in"], &got, &case["out"]);
        replay.check(
            &format!("{section} unreadable"),
            &case["in"],
            &json!(checked.unreadable),
            &case["unreadable"],
        );
        if SECTION_NAMES.contains(&section) {
            let mut all = Map::new();
            all.insert(section.to_owned(), got.clone());
            let typed = sections::typed_config(&all);
            let back = typed_section(&typed, section);
            replay.check(&format!("{section} typed"), &case["in"], &back, &got);
        }
    }
    replay.finish("config_sections sections");
}

fn typed_section(config: &Config, section: &str) -> Value {
    let value = match section {
        "notification" => serde_json::to_value(&config.notification),
        "web_ui" => serde_json::to_value(&config.web_ui),
        "mdns" => serde_json::to_value(&config.mdns),
        "network_security" => serde_json::to_value(&config.network_security),
        "feedback" => serde_json::to_value(&config.feedback),
        other => panic!("no section {other}"),
    };
    value.expect("a typed section serializes")
}

#[test]
fn before_validators_match_python() {
    let data = vectors::load("config_sections").expect("load vectors");
    let rules = &data["rules"];
    let mut replay = Replay::new();
    for case in list(&rules["coerce_bool"], "coerce_bool") {
        let got = coerce::coerce_bool(&case["in"]);
        replay.check("coerce_bool", &case["in"], &got, &case["out"]);
    }
    for case in list(&rules["coerce_str"], "coerce_str") {
        let got = coerce::coerce_str(&case["in"]);
        replay.check("coerce_str", &case["in"], &got, &case["out"]);
    }
    for set in list(&rules["clamp_int"], "clamp_int") {
        let [min, max, default] = limits(&set["limits"]);
        for case in list(&set["cases"], "clamp_int cases") {
            let got = json!(coerce::clamp_int(
                &case["in"],
                min as i64,
                max as i64,
                default as i64
            ));
            replay.check(
                "clamp_int",
                &json!([set["limits"], case["in"]]),
                &got,
                &case["out"],
            );
        }
    }
    for set in list(&rules["clamp_int_allow_zero"], "clamp_int_allow_zero") {
        let [min, max, default] = limits(&set["limits"]);
        for case in list(&set["cases"], "clamp_int_allow_zero cases") {
            let got = json!(coerce::clamp_int_allow_zero(
                &case["in"],
                min as i64,
                max as i64,
                default as i64
            ));
            replay.check(
                "clamp_int_allow_zero",
                &json!([set["limits"], case["in"]]),
                &got,
                &case["out"],
            );
        }
    }
    for set in list(&rules["clamp_float"], "clamp_float") {
        let [min, max, default] = limits(&set["limits"]);
        for case in list(&set["cases"], "clamp_float cases") {
            let got = json!(coerce::clamp_float(&case["in"], min, max, default));
            replay.check(
                "clamp_float",
                &json!([set["limits"], case["in"]]),
                &got,
                &case["out"],
            );
        }
    }
    replay.finish("config_sections rules");
}

fn limits(value: &Value) -> [f64; 3] {
    let items = list(value, "limits");
    [
        number(&items[0], "min"),
        number(&items[1], "max"),
        number(&items[2], "default"),
    ]
}

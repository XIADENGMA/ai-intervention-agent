//! Replays `contract/vectors/config_misc.json.gz`: `config_utils.py`, the redaction rules, and
//! the Python behaviours that the config layer copies.

use ai_intervention_agent::config::casefold::casefold;
use ai_intervention_agent::config::env::{
    ENV_CONFIG_FILE, ENV_WEB_UI_HOST, ENV_WEB_UI_LANGUAGE, ENV_WEB_UI_PORT, MapEnv,
    active_web_ui_overrides, coerce_env_int, coerce_env_str,
};
use ai_intervention_agent::config::pyint::parse_int;
use ai_intervention_agent::config::pyrepr::{py_repr, py_str, py_truthy, py_type_name};
use ai_intervention_agent::config::redact;
use ai_intervention_agent::config::timefmt::{compact_utc, export_stamp};
use ai_intervention_agent::config::utils;
use aiia_contract::vectors::{self, Replay};
use serde_json::{Map, Value, json};

fn list<'a>(value: &'a Value, what: &str) -> &'a [Value] {
    value
        .as_array()
        .unwrap_or_else(|| panic!("vector set {what} is missing"))
}

fn object(value: &Value) -> Map<String, Value> {
    value.as_object().cloned().unwrap_or_default()
}

fn text<'a>(value: &'a Value, what: &str) -> &'a str {
    value
        .as_str()
        .unwrap_or_else(|| panic!("{what} is not a string"))
}

#[test]
fn environment_overrides_match_python() {
    let data = vectors::load("config_misc").expect("load vectors");
    let sets = &data["env"];
    let names = list(&sets["names"], "names");
    assert_eq!(
        names,
        [ENV_WEB_UI_HOST, ENV_WEB_UI_PORT, ENV_WEB_UI_LANGUAGE].map(|name| json!(name))
    );
    assert_eq!(sets["ENV_CONFIG_FILE"], json!(ENV_CONFIG_FILE));
    let probe = text(&names[1], "name");
    let env_of = |value: &Value| {
        let mut vars = MapEnv::default();
        if let Some(value) = value.as_str() {
            vars.0.insert(probe.to_owned(), value.to_owned());
        }
        vars
    };
    let mut replay = Replay::new();
    for case in list(&sets["coerce_env_str"], "coerce_env_str") {
        let got = json!(coerce_env_str(&env_of(&case["in"]), probe));
        replay.check("coerce_env_str", &case["in"], &got, &case["out"]);
    }
    for case in list(&sets["coerce_env_int"], "coerce_env_int") {
        let args = &case["in"];
        let [lo, hi] = [1, 2].map(|i| args[i].as_i64().expect("bound"));
        let got = json!(coerce_env_int(&env_of(&args[0]), probe, lo, hi));
        replay.check("coerce_env_int", args, &got, &case["out"]);
    }
    for case in list(&sets["active_overrides"], "active_overrides") {
        let mut vars = MapEnv::default();
        for (name, value) in object(&case["in"]) {
            if let Some(value) = value.as_str() {
                vars.0.insert(name, value.to_owned());
            }
        }
        let got = Value::Object(active_web_ui_overrides(&vars));
        replay.check("active_web_ui_overrides", &case["in"], &got, &case["out"]);
    }
    replay.finish("config_misc env");
}

#[test]
fn python_text_of_json_values_matches_python() {
    let data = vectors::load("config_misc").expect("load vectors");
    let sets = &data["python_text"];
    let mut replay = Replay::new();
    for case in list(&sets["str"], "str") {
        replay.check(
            "str()",
            &case["in"],
            &json!(py_str(&case["in"])),
            &case["out"],
        );
    }
    for case in list(&sets["repr"], "repr") {
        replay.check(
            "repr()",
            &case["in"],
            &json!(py_repr(&case["in"])),
            &case["out"],
        );
    }
    for case in list(&sets["truthy"], "truthy") {
        replay.check(
            "bool()",
            &case["in"],
            &json!(py_truthy(&case["in"])),
            &case["out"],
        );
    }
    for case in list(&sets["type_name"], "type_name") {
        replay.check(
            "type().__name__",
            &case["in"],
            &json!(py_type_name(&case["in"])),
            &case["out"],
        );
    }
    replay.finish("config_misc python text");
}

#[test]
fn int_of_text_matches_python() {
    let data = vectors::load("config_misc").expect("load vectors");
    let mut replay = Replay::new();
    for case in list(&data["int_text"], "int_text") {
        let got = parse_int(text(&case["in"], "text")).map(|n| n.to_string());
        replay.check("int(str)", &case["in"], &json!(got), &case["out"]);
    }
    replay.finish("config_misc int");
}

#[test]
fn casefold_matches_python() {
    let data = vectors::load("config_misc").expect("load vectors");
    let mut replay = Replay::new();
    for case in list(&data["casefold"], "casefold") {
        let got = json!(casefold(text(&case["in"], "text")));
        replay.check("casefold", &case["in"], &got, &case["out"]);
    }
    replay.finish("config_misc casefold");
}

#[test]
fn utc_time_stamps_match_python() {
    let data = vectors::load("config_misc").expect("load vectors");
    let mut replay = Replay::new();
    for case in list(&data["utc"]["compact"], "compact") {
        let seconds = case["in"].as_f64().expect("seconds");
        replay.check(
            "compact_utc",
            &case["in"],
            &json!(compact_utc(seconds)),
            &case["out"],
        );
    }
    for case in list(&data["utc"]["export"], "export") {
        let seconds = case["in"].as_f64().expect("seconds");
        replay.check(
            "export_stamp",
            &case["in"],
            &json!(export_stamp(seconds)),
            &case["out"],
        );
    }
    replay.finish("config_misc utc");
}

#[test]
fn utils_match_python() {
    let data = vectors::load("config_misc").expect("load vectors");
    let sets = &data["utils"];
    let mut replay = Replay::new();
    for case in list(&sets["clamp_int"], "clamp_int") {
        let [x, lo, hi] = [0, 1, 2].map(|i| case["in"][i].as_i64().expect("int"));
        let got = json!(utils::clamp_value(x, lo, hi, "f", true));
        replay.check("clamp_value int", &case["in"], &got, &case["out"]);
    }
    for case in list(&sets["clamp_float"], "clamp_float") {
        let [x, lo, hi] = [0, 1, 2].map(|i| case["in"][i].as_f64().expect("float"));
        let got = json!(utils::clamp_value(x, lo, hi, "f", true));
        replay.check("clamp_value float", &case["in"], &got, &case["out"]);
    }
    for case in list(&sets["get_compat_config"], "get_compat_config") {
        let args = &case["in"];
        let got = utils::get_compat_config(
            &object(&args[0]),
            text(&args[1], "new key"),
            args[2].as_str(),
            args[3].clone(),
        );
        replay.check("get_compat_config", args, &got, &case["out"]);
    }
    for case in list(
        &sets["apply_legacy_key_aliases"],
        "apply_legacy_key_aliases",
    ) {
        let mut config = object(&case["in"]);
        let applied = utils::apply_legacy_key_aliases(&mut config);
        let applied: Vec<Value> = applied.iter().map(|item| json!(item)).collect();
        replay.check(
            "apply_legacy_key_aliases applied",
            &case["in"],
            &json!(applied),
            &case["applied"],
        );
        replay.check(
            "apply_legacy_key_aliases config",
            &case["in"],
            &Value::Object(config),
            &case["out"],
        );
    }
    for case in list(&sets["validate_enum_value"], "validate_enum_value") {
        let args = &case["in"];
        let got = utils::validate_enum_value(
            text(&args[0], "value"),
            &["none", "url", "copy"],
            "f",
            text(&args[1], "default"),
        );
        replay.check("validate_enum_value", args, &json!(got), &case["out"]);
    }
    for case in list(&sets["truncate_string"], "truncate_string") {
        let args = &case["in"];
        let max_length = args[1].as_u64().expect("limit") as usize;
        let got = utils::truncate_string(
            args[0].as_str(),
            max_length,
            "f",
            args[2].as_str(),
            args[3].as_bool().expect("flag"),
        );
        replay.check("truncate_string", args, &json!(got), &case["out"]);
    }
    assert_eq!(sets["LEGACY_KEY_ALIASES"], json!(utils::LEGACY_KEY_ALIASES));
    replay.finish("config_misc utils");
}

#[test]
fn redaction_matches_python() {
    let data = vectors::load("config_misc").expect("load vectors");
    let sets = &data["redact"];
    let mut replay = Replay::new();
    for case in list(&sets["is_sensitive_key"], "is_sensitive_key") {
        let got = json!(redact::is_sensitive_key(text(&case["in"], "key")));
        replay.check("is_sensitive_key", &case["in"], &got, &case["out"]);
    }
    for case in list(&sets["redact_sensitive"], "redact_sensitive") {
        let got = redact::redact_sensitive(&case["in"]);
        replay.check("redact_sensitive", &case["in"], &got, &case["out"]);
    }
    for case in list(&sets["is_sensitive_config_key"], "is_sensitive_config_key") {
        let got = json!(redact::is_sensitive_config_key(text(&case["in"], "key")));
        replay.check("is_sensitive_config_key", &case["in"], &got, &case["out"]);
    }
    for case in list(&sets["sanitize_for_log"], "sanitize_for_log") {
        let args = &case["in"];
        let got = json!(redact::sanitize_config_value_for_log(
            text(&args[0], "key"),
            &args[1]
        ));
        replay.check("sanitize_config_value_for_log", args, &got, &case["out"]);
    }
    assert_eq!(
        sets["SENSITIVE_KEY_SUBSTRINGS"],
        json!(redact::SENSITIVE_KEY_SUBSTRINGS)
    );
    assert_eq!(sets["REDACTED_VALUE"], json!(redact::REDACTED_VALUE));
    replay.finish("config_misc redact");
}

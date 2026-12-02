//! Replays `contract/vectors/config_prompts.json.gz`: `prompt_switching.py` and `dir_settings.py`.

use ai_intervention_agent::config::dirs;
use ai_intervention_agent::config::prompt_switching as ps;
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

fn strings(value: &Value) -> Vec<String> {
    list(value, "strings")
        .iter()
        .map(|item| text(item, "item").to_owned())
        .collect()
}

#[test]
fn setting_normalizers_match_python() {
    let data = vectors::load("config_prompts").expect("load vectors");
    let sets = &data["prompts"];
    let mut replay = Replay::new();
    for case in list(&sets["normalize_resubmit_mode"], "mode") {
        let got = json!(ps::normalize_resubmit_mode(&case["in"]));
        replay.check("normalize_resubmit_mode", &case["in"], &got, &case["out"]);
    }
    for case in list(&sets["normalize_resubmit_followups"], "followups") {
        let got = json!(ps::normalize_resubmit_followups(&case["in"]));
        replay.check(
            "normalize_resubmit_followups",
            &case["in"],
            &got,
            &case["out"],
        );
    }
    for case in list(&sets["normalize_suffix_presets"], "presets") {
        let got = json!(ps::normalize_suffix_presets(&case["in"]));
        replay.check("normalize_suffix_presets", &case["in"], &got, &case["out"]);
    }
    for case in list(&sets["unusable_fields"], "unusable_fields") {
        let values: Map<String, Value> = case["in"].as_object().cloned().unwrap_or_default();
        let got = json!(ps::unusable_fields(&values));
        replay.check("unusable_fields", &case["in"], &got, &case["out"]);
    }
    replay.finish("config_prompts normalizers");
}

#[test]
fn prompt_choice_matches_python() {
    let data = vectors::load("config_prompts").expect("load vectors");
    let sets = &data["prompts"];
    let mut replay = Replay::new();
    for case in list(&sets["pick_resubmit_prompt"], "pick_resubmit_prompt") {
        let args = &case["in"];
        let got = ps::pick_resubmit_prompt(
            args[0].as_i64().expect("attempt"),
            text(&args[1], "first"),
            &strings(&args[2]),
            text(&args[3], "mode"),
        );
        replay.check("pick_resubmit_prompt", args, &json!(got), &case["out"]);
    }
    for case in list(&sets["pick_prompt_suffix"], "pick_prompt_suffix") {
        let args = &case["in"];
        let presets: Vec<Map<String, Value>> = list(&args[1], "presets")
            .iter()
            .map(|item| item.as_object().cloned().unwrap_or_default())
            .collect();
        let got = ps::pick_prompt_suffix(
            text(&args[0], "default"),
            &presets,
            args[2].as_str(),
            args[3].as_str(),
        );
        replay.check("pick_prompt_suffix", args, &json!(got), &case["out"]);
    }
    replay.finish("config_prompts choice");
}

#[test]
fn prompt_constants_match_python() {
    let data = vectors::load("config_prompts").expect("load vectors");
    let constants = &data["prompts"]["constants"];
    assert_eq!(
        constants["RESUBMIT_MODE_ESCALATE"],
        json!(ps::RESUBMIT_MODE_ESCALATE)
    );
    assert_eq!(
        constants["RESUBMIT_MODE_ROTATE"],
        json!(ps::RESUBMIT_MODE_ROTATE)
    );
    assert_eq!(constants["RESUBMIT_MODES"], json!(ps::RESUBMIT_MODES));
    assert_eq!(
        constants["RESUBMIT_MODE_DEFAULT"],
        json!(ps::RESUBMIT_MODE_DEFAULT)
    );
    assert_eq!(
        constants["RESUBMIT_FOLLOWUPS_MAX"],
        json!(ps::RESUBMIT_FOLLOWUPS_MAX)
    );
    assert_eq!(
        constants["SUFFIX_PRESETS_MAX"],
        json!(ps::SUFFIX_PRESETS_MAX)
    );
    assert_eq!(
        constants["PROMPT_TEXT_MAX_LENGTH"],
        json!(ps::PROMPT_TEXT_MAX_LENGTH)
    );
    assert_eq!(
        constants["SUFFIX_PRESET_KEYS"],
        json!(ps::SUFFIX_PRESET_KEYS)
    );
}

#[test]
fn directory_lists_match_python() {
    let data = vectors::load("config_prompts").expect("load vectors");
    let sets = &data["dirs"];
    let mut replay = Replay::new();
    for case in list(&sets["normalize_dir_list"], "normalize_dir_list") {
        let default = strings(&case["in"][1]);
        let default: Vec<&str> = default.iter().map(String::as_str).collect();
        let got = json!(dirs::normalize_dir_list(&case["in"][0], &default));
        replay.check("normalize_dir_list", &case["in"], &got, &case["out"]);
    }
    for case in list(&sets["normalize_skill_dirs"], "normalize_skill_dirs") {
        let got = json!(dirs::normalize_skill_dirs(&case["in"]));
        replay.check("normalize_skill_dirs", &case["in"], &got, &case["out"]);
    }
    for case in list(&sets["normalize_image_dirs"], "normalize_image_dirs") {
        let got = json!(dirs::normalize_image_dirs(&case["in"]));
        replay.check("normalize_image_dirs", &case["in"], &got, &case["out"]);
    }
    let constants = &sets["constants"];
    assert_eq!(constants["AUTO_TOKEN"], json!(dirs::AUTO_TOKEN));
    assert_eq!(
        constants["MAX_CONFIGURED_DIRS"],
        json!(dirs::MAX_CONFIGURED_DIRS)
    );
    assert_eq!(constants["MAX_PATH_LENGTH"], json!(dirs::MAX_PATH_LENGTH));
    assert_eq!(
        constants["DEFAULT_IMAGE_DIRS"],
        json!(dirs::DEFAULT_IMAGE_DIRS)
    );
    assert_eq!(
        constants["DEFAULT_SKILL_DIRS"],
        json!(dirs::DEFAULT_SKILL_DIRS)
    );
    replay.finish("config_prompts dirs");
}

/// The recorded paths use POSIX separators, so the case runs on POSIX hosts only.
#[cfg(unix)]
#[test]
fn tilde_expansion_matches_python() {
    use std::path::Path;

    let data = vectors::load("config_prompts").expect("load vectors");
    let mut replay = Replay::new();
    for case in list(&data["dirs"]["expand_user"], "expand_user") {
        let args = &case["in"];
        let home = args[1].as_str().map(Path::new);
        let got = dirs::expand_user(text(&args[0], "entry"), home)
            .map(|path| path.to_string_lossy().into_owned());
        replay.check("expand_user", args, &json!(got), &case["out"]);
    }
    replay.finish("config_prompts expand_user");
}

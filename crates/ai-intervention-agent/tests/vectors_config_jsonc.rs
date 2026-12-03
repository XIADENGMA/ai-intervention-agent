//! Replays `contract/vectors/config_jsonc.json`, recorded from `parse_jsonc` of
//! `config_manager.py`, and holds the cases of `tests/test_config_manager.py` that read a
//! JSON file or a text with comments, with the answers that those tests expect.

use std::fs;
use std::sync::Arc;

use ai_intervention_agent::clock::ManualClock;
use ai_intervention_agent::config::ConfigManager;
use ai_intervention_agent::config::env::MapEnv;
use ai_intervention_agent::config::jsonc::parse_jsonc;
use ai_intervention_agent::config::paths::{PathContext, Platform};
use ai_intervention_agent::config::timers::ManualTimers;
use aiia_contract::vectors::{self, Replay};
use serde_json::{Value, json};

fn answer(text: &str) -> Value {
    match parse_jsonc(text) {
        Ok(value) => json!({ "ok": value }),
        Err(_) => json!({ "error": "decode" }),
    }
}

fn replay_set(set: &str) {
    let data = vectors::load("config_jsonc").expect("load vectors");
    let cases = data[set]
        .as_array()
        .unwrap_or_else(|| panic!("vector set {set} is missing"));
    let mut replay = Replay::new();
    for case in cases {
        let text = case["in"].as_str().expect("the text of a case");
        replay.check(set, &case["in"], &answer(text), &case["out"]);
    }
    replay.finish(&format!("config_jsonc {set}"));
}

#[test]
fn the_texts_of_the_python_suite_match_python() {
    replay_set("tests");
}

#[test]
fn picked_texts_match_python() {
    replay_set("picked");
}

#[test]
fn written_texts_with_comments_and_trailing_commas_match_python() {
    replay_set("written");
}

#[test]
fn token_soup_is_refused_where_python_refuses_it() {
    replay_set("soup");
}

fn parsed(text: &str) -> Value {
    parse_jsonc(text).expect("the text parses")
}

/// `TestJsoncParser`: the five cases.
#[test]
fn the_parser_reads_json_with_comments() {
    let simple = parsed(r#"{"key": "value", "number": 42}"#);
    assert_eq!(simple["key"], "value");
    assert_eq!(simple["number"], 42);

    let line = parsed(
        "\n        {\n            \"key\": \"value\", // 这是注释\n            \"number\": 42\n        }\n        ",
    );
    assert_eq!(
        (&line["key"], &line["number"]),
        (&json!("value"), &json!(42))
    );

    let block = parsed(
        "\n        {\n            /* 这是\n            多行注释 */\n            \"key\": \"value\"\n        }\n        ",
    );
    assert_eq!(block["key"], "value");

    let in_string = parsed(r#"{"url": "http://example.com // not a comment"}"#);
    assert_eq!(in_string["url"], "http://example.com // not a comment");

    let block_in_string = parsed(r#"{"message": "keep /* literal */ text"}"#);
    assert_eq!(block_in_string["message"], "keep /* literal */ text");
}

/// `TestParseJsonc`: the three cases.
#[test]
fn a_comment_ends_at_its_line_and_a_marker_in_a_string_stays() {
    assert_eq!(
        parsed("\n{\n    // 这是注释\n    \"key\": \"value\"\n}"),
        json!({"key": "value"})
    );
    assert_eq!(
        parsed("\n{\n    /* 这是\n       多行注释 */\n    \"key\": \"value\"\n}"),
        json!({"key": "value"})
    );
    assert_eq!(
        parsed(
            "\n{\n    \"url\": \"http://example.com/path\", // 这一行的注释会被去掉\n    \"pattern\": \"a/*b*/c\"\n}"
        ),
        json!({"url": "http://example.com/path", "pattern": "a/*b*/c"})
    );
}

/// `TestConfigManagerBoundary.test_parse_empty_jsonc` and `test_parse_only_comments`, and
/// `TestConfigManagerExceptions.test_malformed_json`.
#[test]
fn an_empty_object_and_a_text_of_comments_and_an_object_parse_and_malformed_text_is_refused() {
    assert_eq!(parsed("{}"), json!({}));
    assert_eq!(
        parsed("\n        // 这是注释\n        /* 多行注释 */\n        {}\n        "),
        json!({})
    );
    assert!(parse_jsonc("{invalid json").is_err());
}

fn manager_on(file: &std::path::Path) -> ConfigManager {
    let env = MapEnv::default();
    let ctx = PathContext {
        platform: Platform::current(),
        env: &env,
        cwd: std::env::current_dir().ok(),
        exe: std::env::current_exe().ok(),
    };
    ConfigManager::open_in(
        &file.to_string_lossy(),
        &ctx,
        Arc::new(ManualClock::new(1_800_000_000.0)),
        Arc::new(ManualTimers::new()),
    )
}

fn json_file(name: &str, text: &str) -> (tempfile::TempDir, ConfigManager) {
    let dir = tempfile::Builder::new()
        .prefix("aiia-jsonc-")
        .tempdir()
        .expect("temp dir");
    let file = dir.path().join(name);
    fs::write(&file, text).expect("write the config");
    let manager = manager_on(&file);
    (dir, manager)
}

/// `TestConfigManagerBoundary.test_deeply_nested_config`.
#[test]
fn a_key_four_levels_down_in_a_json_file_is_read_by_its_dotted_name() {
    let (_dir, manager) = json_file(
        "nested.json",
        r#"{"level1": {"level2": {"level3": {"level4": {"value": 42}}}}}"#,
    );
    assert_eq!(
        manager.get("level1.level2.level3.level4.value"),
        Some(json!(42))
    );
}

/// `TestConfigManagerBoundary.test_unicode_config_values`.
#[test]
fn unicode_values_of_a_json_file_are_kept() {
    let (_dir, manager) = json_file(
        "unicode.json",
        r#"{"chinese": "中文测试", "japanese": "日本語テスト", "emoji": "🎉🚀💻", "mixed": "Hello 世界 🌍"}"#,
    );
    assert_eq!(manager.get("chinese"), Some(json!("中文测试")));
    assert_eq!(manager.get("emoji"), Some(json!("🎉🚀💻")));
}

/// `TestConfigManagerBoundary.test_special_characters_in_value`.
#[test]
fn urls_paths_and_patterns_of_a_json_file_are_kept() {
    let (_dir, manager) = json_file(
        "special.json",
        r#"{"url": "http://example.com/path?param=value&other=123", "path": "/home/user/文件夹/file.txt", "regex": "^[a-z]+\\d+$"}"#,
    );
    assert_eq!(
        manager.get("url"),
        Some(json!("http://example.com/path?param=value&other=123"))
    );
    assert_eq!(
        manager.get("path"),
        Some(json!("/home/user/文件夹/file.txt"))
    );
    assert_eq!(manager.get("regex"), Some(json!("^[a-z]+\\d+$")));
}

/// `TestConfigManagerExceptions.test_permission_denied_simulation`: a value set without a
/// save stays in memory whatever the file does.
#[test]
fn a_value_set_without_a_save_is_kept_in_memory() {
    let (_dir, manager) = json_file("test_perm.json", r#"{"test": true}"#);
    manager.set("test", json!(false), false).expect("set");
    assert_eq!(manager.get("test"), Some(json!(false)));
}

//! The three routes of the reply settings against the route tests of the Python file
//! `test_prompt_switching_page_r1100.py`.
//!
//! The Python tests hand the routes a mock of the config manager that records `update_section`,
//! or a real manager on a temporary file. Here a section is set on the config of the app, or a
//! file is written, and each case makes the assertion of its Python test. A request that
//! persisted nothing leaves the section as it was, which is what `assert_not_called` says in
//! Python. A value that a TOML file cannot hold (`None`) is left out of the samples.
//!
//! Python lock: `TestGetFeedbackPrompts` (9 cases), `TestUpdateFeedbackConfig` (73),
//! `TestResetFeedbackConfig` (1) and `TestARealRoundTrip` (5).

mod gap_notify_support;

use gap_notify_support::Rig;
use serde_json::{Map, Value, json};

const PROMPTS: &str = "/api/get-feedback-prompts";
const FEEDBACK: &str = "/api/update-feedback-config";
const RESET: &str = "/api/reset-feedback-config";
const THREE_KEYS: [&str; 3] = [
    "resubmit_followups",
    "resubmit_mode",
    "prompt_suffix_presets",
];

/// The shipped file, which the round-trip tests of Python copy into a temporary directory.
const SHIPPED: &[u8] = include_bytes!("../../../config.toml.default");

/// The longest values that the readers keep.
const FOLLOWUPS_MAX: usize = 20;
const PRESETS_MAX: usize = 20;
const TEXT_MAX: usize = 100_000;
const PHASE_MAX: usize = 32;
const LABEL_MAX: usize = 16;

/// `SECTION` of the Python test: the three older keys.
fn section() -> Value {
    json!({"frontend_countdown": 240, "resubmit_prompt": "FIRST", "prompt_suffix": "SUFFIX"})
}

/// `PRESET`.
fn preset() -> Value {
    json!({"phase": "review", "label": "Auth", "suffix": "\nCheck the diff"})
}

/// The config of an app whose `feedback` section holds `keys`.
fn rig_with(keys: &Value) -> Rig {
    let rig = Rig::in_memory();
    rig.set_section("feedback", keys);
    rig
}

/// `section | extra`.
fn merged(extra: Value) -> Value {
    let mut keys = section();
    if let (Some(into), Some(from)) = (keys.as_object_mut(), extra.as_object()) {
        for (name, value) in from {
            into.insert(name.clone(), value.clone());
        }
    }
    keys
}

/// A config file that holds the three older keys and `more` lines of the section.
fn rig_on(more: &str) -> Rig {
    let text = format!(
        "[feedback]\nfrontend_countdown = 240\nresubmit_prompt = \"FIRST\"\nprompt_suffix = \"SUFFIX\"\n{more}"
    );
    Rig::on_file(text.as_bytes())
}

async fn prompts_of(rig: &Rig) -> Value {
    let answer = rig.get(PROMPTS).await;
    assert_eq!(answer.status, 200, "{}", answer.text);
    let body = answer.json();
    assert_eq!(body["status"], json!("success"));
    body["config"].clone()
}

fn feedback(rig: &Rig) -> Map<String, Value> {
    rig.section("feedback")
}

// ---- TestGetFeedbackPrompts ------------------------------------------------------------------

#[tokio::test]
async fn the_three_settings_are_in_the_answer() {
    let rig = rig_on(
        "resubmit_followups = [\"F2\", \"F3\"]\nresubmit_mode = \"rotate\"\n\n[[feedback.prompt_suffix_presets]]\nphase = \"review\"\nlabel = \"Auth\"\nsuffix = \"\\nCheck the diff\"\n",
    );
    let config = prompts_of(&rig).await;
    assert_eq!(config["resubmit_followups"], json!(["F2", "F3"]));
    assert_eq!(config["resubmit_mode"], json!("rotate"));
    assert_eq!(config["prompt_suffix_presets"], json!([preset()]));
    assert_eq!(config["resubmit_prompt"], json!("FIRST"));
    assert_eq!(config["prompt_suffix"], json!("SUFFIX"));
}

#[tokio::test]
async fn a_section_from_before_has_the_defaults() {
    let config = prompts_of(&rig_on("")).await;
    assert_eq!(config["resubmit_followups"], json!([]));
    assert_eq!(config["resubmit_mode"], json!("escalate"));
    assert_eq!(config["prompt_suffix_presets"], json!([]));
}

#[tokio::test]
async fn what_the_file_holds_is_read_the_way_the_loop_reads_it() {
    // `None` in the list of the Python case is not a TOML value, so the list has no such item.
    let rig = rig_on(
        "resubmit_followups = [\"a\", \"  \", 5, \"b\"]\nresubmit_mode = \" ROTATE \"\nprompt_suffix_presets = [{ phase = \" p \", label = \"\", suffix = \"s\" }, {}, 3, { phase = 4 }]\n",
    );
    let config = prompts_of(&rig).await;
    assert_eq!(config["resubmit_followups"], json!(["a", "b"]));
    assert_eq!(config["resubmit_mode"], json!("rotate"));
    assert_eq!(
        config["prompt_suffix_presets"],
        json!([{"phase": "p", "label": "", "suffix": "s"}])
    );
}

#[tokio::test]
async fn values_of_a_wrong_kind_are_the_defaults_not_an_error() {
    // `[5, True, "text", {"a": 1}, [1, [2]]]` of the Python case, written as TOML.
    for junk in ["5", "true", "\"text\"", "{ a = 1 }", "[1, [2]]"] {
        let rig = rig_on(&format!(
            "resubmit_followups = {junk}\nresubmit_mode = {junk}\nprompt_suffix_presets = {junk}\n"
        ));
        let config = prompts_of(&rig).await;
        assert_eq!(config["resubmit_mode"], json!("escalate"), "{junk}");
        assert!(config["resubmit_followups"].is_array(), "{junk}");
        assert!(config["prompt_suffix_presets"].is_array(), "{junk}");
    }
}

#[tokio::test]
async fn a_single_table_is_a_list_of_one() {
    let rig = rig_on(
        "\n[feedback.prompt_suffix_presets]\nphase = \"review\"\nlabel = \"Auth\"\nsuffix = \"\\nCheck the diff\"\n",
    );
    let config = prompts_of(&rig).await;
    assert_eq!(config["prompt_suffix_presets"], json!([preset()]));
}

// ---- TestUpdateFeedbackConfig ----------------------------------------------------------------

#[tokio::test]
async fn the_three_values_are_stored_the_way_the_file_reads_them() {
    let rig = rig_with(&section());
    let answer = rig
        .post(
            FEEDBACK,
            &json!({
                "resubmit_followups": ["F2", "   ", "\nF3"],
                "resubmit_mode": " Rotate ",
                "prompt_suffix_presets": [
                    {"phase": " review ", "label": " Auth ", "suffix": "\nS "},
                    {"phase": "", "label": "", "suffix": ""},
                ],
            }),
        )
        .await;
    assert_eq!(answer.status, 200, "{}", answer.text);
    let body = answer.json();
    assert_eq!(body["status"], json!("success"));
    assert!(body.get("persisted").is_none());
    let stored = feedback(&rig);
    assert_eq!(stored["resubmit_followups"], json!(["F2", "\nF3"]));
    assert_eq!(stored["resubmit_mode"], json!("rotate"));
    assert_eq!(
        stored["prompt_suffix_presets"],
        json!([{"phase": "review", "label": "Auth", "suffix": "\nS "}])
    );
}

#[tokio::test]
async fn what_was_not_sent_is_left_as_it_was() {
    let rig = rig_with(&merged(json!({
        "resubmit_followups": ["old"],
        "resubmit_mode": "rotate",
        "prompt_suffix_presets": [preset()],
    })));
    let answer = rig
        .post(FEEDBACK, &json!({"resubmit_mode": "escalate"}))
        .await;
    assert_eq!(answer.status, 200, "{}", answer.text);
    let stored = feedback(&rig);
    assert_eq!(stored["resubmit_mode"], json!("escalate"));
    assert_eq!(stored["resubmit_followups"], json!(["old"]));
    assert_eq!(stored["prompt_suffix_presets"], json!([preset()]));
    assert_eq!(stored["resubmit_prompt"], json!("FIRST"));
}

#[tokio::test]
async fn each_of_the_three_alone_is_a_change() {
    for key in THREE_KEYS {
        let value = match key {
            "resubmit_followups" => json!(["a"]),
            "resubmit_mode" => json!("rotate"),
            _ => json!([preset()]),
        };
        let rig = rig_with(&section());
        let answer = rig.post(FEEDBACK, &json!({ key: value })).await;
        assert_eq!(answer.status, 200, "{key}: {}", answer.text);
        assert_eq!(feedback(&rig)[key], value, "{key}");
    }
}

#[tokio::test]
async fn null_clears_each_of_them() {
    let rig = rig_with(&merged(json!({
        "resubmit_followups": ["old"],
        "resubmit_mode": "rotate",
        "prompt_suffix_presets": [preset()],
    })));
    let answer = rig
        .post(
            FEEDBACK,
            &json!({
                "resubmit_followups": null,
                "resubmit_mode": null,
                "prompt_suffix_presets": null,
            }),
        )
        .await;
    assert_eq!(answer.status, 200, "{}", answer.text);
    let stored = feedback(&rig);
    assert_eq!(stored["resubmit_followups"], json!([]));
    assert_eq!(stored["resubmit_mode"], json!("escalate"));
    assert_eq!(stored["prompt_suffix_presets"], json!([]));
}

#[tokio::test]
async fn an_empty_list_clears_it() {
    let rig = rig_with(&merged(json!({
        "resubmit_followups": ["old"],
        "prompt_suffix_presets": [preset()],
    })));
    rig.post(
        FEEDBACK,
        &json!({"resubmit_followups": [], "prompt_suffix_presets": []}),
    )
    .await;
    let stored = feedback(&rig);
    assert_eq!(stored["resubmit_followups"], json!([]));
    assert_eq!(stored["prompt_suffix_presets"], json!([]));
}

#[tokio::test]
async fn the_limits_cut_what_is_too_long() {
    let rig = rig_with(&section());
    let followups: Vec<String> = (0..FOLLOWUPS_MAX + 5).map(|n| format!("s{n}")).collect();
    let long = json!({
        "phase": "p".repeat(50),
        "label": "l".repeat(50),
        "suffix": "x".repeat(TEXT_MAX + 5),
    });
    let presets: Vec<Value> = (0..PRESETS_MAX + 5).map(|_| long.clone()).collect();
    let answer = rig
        .post(
            FEEDBACK,
            &json!({"resubmit_followups": followups, "prompt_suffix_presets": presets}),
        )
        .await;
    assert_eq!(
        answer.status,
        200,
        "{}",
        &answer.text[..answer.text.len().min(200)]
    );
    let stored = feedback(&rig);
    assert_eq!(
        stored["resubmit_followups"].as_array().map(Vec::len),
        Some(FOLLOWUPS_MAX)
    );
    let kept = stored["prompt_suffix_presets"].as_array().expect("a list");
    assert_eq!(kept.len(), PRESETS_MAX);
    assert_eq!(kept[0]["phase"], json!("p".repeat(PHASE_MAX)));
    assert_eq!(kept[0]["label"], json!("l".repeat(LABEL_MAX)));
    assert_eq!(
        kept[0]["suffix"].as_str().map(|text| text.chars().count()),
        Some(TEXT_MAX)
    );
}

/// `UNREADABLE`: the 35 pairs that the check refuses.
fn unreadable() -> Vec<(&'static str, Value)> {
    vec![
        ("resubmit_followups", json!("a sentence")),
        ("resubmit_followups", json!(5)),
        ("resubmit_followups", json!(true)),
        ("resubmit_followups", json!(false)),
        ("resubmit_followups", json!(1.5)),
        ("resubmit_followups", json!({"a": "b"})),
        ("resubmit_followups", json!([1])),
        ("resubmit_followups", json!(["a", 1])),
        ("resubmit_followups", json!(["a", null])),
        ("resubmit_followups", json!([["a"]])),
        ("resubmit_followups", json!([{"a": "b"}])),
        ("resubmit_followups", json!([true])),
        ("resubmit_mode", json!(5)),
        ("resubmit_mode", json!(true)),
        ("resubmit_mode", json!(false)),
        ("resubmit_mode", json!([])),
        ("resubmit_mode", json!(["rotate"])),
        ("resubmit_mode", json!({"mode": "rotate"})),
        ("resubmit_mode", json!("rotat")),
        ("resubmit_mode", json!("rotate!")),
        ("resubmit_mode", json!("escalate rotate")),
        ("resubmit_mode", json!("\u{feff}rotate")),
        ("prompt_suffix_presets", json!("a")),
        ("prompt_suffix_presets", json!(5)),
        ("prompt_suffix_presets", json!(true)),
        ("prompt_suffix_presets", json!({"phase": "a"})),
        ("prompt_suffix_presets", json!([1])),
        ("prompt_suffix_presets", json!(["a"])),
        ("prompt_suffix_presets", json!([null])),
        ("prompt_suffix_presets", json!([[{"phase": "a"}]])),
        ("prompt_suffix_presets", json!([{"phase": 5}])),
        ("prompt_suffix_presets", json!([{"label": true}])),
        ("prompt_suffix_presets", json!([{"suffix": ["x"]}])),
        ("prompt_suffix_presets", json!([{"suffix": {"a": "b"}}])),
        ("prompt_suffix_presets", json!([{"phase": "a"}, 5])),
    ]
}

#[tokio::test]
async fn a_value_that_cannot_be_read_is_a_400_and_persists_nothing() {
    let cases = unreadable();
    assert_eq!(cases.len(), 35);
    for (name, value) in cases {
        let rig = rig_with(&section());
        let before = feedback(&rig);
        let answer = rig
            .post(
                FEEDBACK,
                &json!({name: value, "prompt_suffix": "valid companion"}),
            )
            .await;
        assert_eq!(answer.status, 400, "{name} {value}: {}", answer.text);
        let body = answer.json();
        assert_eq!(body["status"], json!("error"), "{name} {value}");
        assert_eq!(body["error"], json!("invalid_value"), "{name} {value}");
        assert_eq!(body["fields"], json!([name]), "{name} {value}");
        assert_eq!(feedback(&rig), before, "{name} {value}: nothing is stored");
    }
}

#[tokio::test]
async fn every_bad_field_is_named_with_the_older_ones() {
    let rig = rig_with(&section());
    let before = feedback(&rig);
    let answer = rig
        .post(
            FEEDBACK,
            &json!({
                "frontend_countdown": "soon",
                "resubmit_prompt": 5,
                "resubmit_followups": "a",
                "resubmit_mode": "x",
                "prompt_suffix_presets": [1],
            }),
        )
        .await;
    assert_eq!(answer.status, 400, "{}", answer.text);
    let mut named: Vec<String> = answer.json()["fields"]
        .as_array()
        .expect("a list of names")
        .iter()
        .filter_map(|name| name.as_str().map(str::to_owned))
        .collect();
    named.sort();
    let mut expected = vec![
        "frontend_countdown",
        "resubmit_prompt",
        "resubmit_followups",
        "resubmit_mode",
        "prompt_suffix_presets",
    ];
    expected.sort_unstable();
    assert_eq!(named, expected);
    assert_eq!(feedback(&rig), before);
}

#[tokio::test]
async fn no_value_of_any_json_type_makes_it_a_500() {
    let values = [
        json!(5),
        json!(1.5),
        json!(true),
        json!(false),
        json!("x"),
        json!(["x", 1]),
        json!({"x": 1}),
        json!([[]]),
        json!([{"phase": 1}]),
    ];
    for key in THREE_KEYS {
        for value in &values {
            let rig = rig_with(&section());
            let answer = rig.post(FEEDBACK, &json!({ key: value })).await;
            assert!(
                [200, 400].contains(&answer.status),
                "{key} {value}: {} {}",
                answer.status,
                answer.text
            );
        }
    }
}

#[tokio::test]
async fn the_older_fields_still_work_next_to_the_new_ones() {
    let rig = rig_with(&section());
    let answer = rig
        .post(
            FEEDBACK,
            &json!({
                "frontend_countdown": 30,
                "resubmit_prompt": "NEW",
                "resubmit_followups": ["a"],
            }),
        )
        .await;
    assert_eq!(answer.status, 200, "{}", answer.text);
    let stored = feedback(&rig);
    assert_eq!(stored["frontend_countdown"], json!(30));
    assert_eq!(stored["resubmit_prompt"], json!("NEW"));
    assert_eq!(stored["resubmit_followups"], json!(["a"]));
}

#[tokio::test]
async fn a_body_with_no_known_field_changes_nothing() {
    let rig = rig_with(&section());
    let before = feedback(&rig);
    let answer = rig.post(FEEDBACK, &json!({"nothing": 1})).await;
    assert_eq!(answer.status, 200, "{}", answer.text);
    assert_eq!(feedback(&rig), before);
}

// ---- TestResetFeedbackConfig -----------------------------------------------------------------

#[tokio::test]
async fn the_defaults_in_the_answer_and_in_the_file_include_the_three() {
    let rig = rig_with(&merged(json!({
        "resubmit_followups": ["old"],
        "resubmit_mode": "rotate",
        "prompt_suffix_presets": [preset()],
    })));
    let answer = rig.post_empty(RESET).await;
    assert_eq!(answer.status, 200, "{}", answer.text);
    let defaults = answer.json()["defaults"].clone();
    let stored = feedback(&rig);
    for (name, expected) in [
        ("resubmit_followups", json!([])),
        ("resubmit_mode", json!("escalate")),
        ("prompt_suffix_presets", json!([])),
    ] {
        assert_eq!(defaults[name], expected, "{name}");
        assert_eq!(stored[name], expected, "{name}");
    }
}

// ---- TestARealRoundTrip ----------------------------------------------------------------------

/// A TOML item as JSON, to compare a file with what the test expects, as `tomllib` does.
fn json_of(item: &toml_edit::Item) -> Value {
    match item {
        toml_edit::Item::None => Value::Null,
        toml_edit::Item::Value(value) => json_of_value(value),
        toml_edit::Item::Table(table) => Value::Object(
            table
                .iter()
                .map(|(name, item)| (name.to_owned(), json_of(item)))
                .collect(),
        ),
        toml_edit::Item::ArrayOfTables(tables) => Value::Array(
            tables
                .iter()
                .map(|table| {
                    Value::Object(
                        table
                            .iter()
                            .map(|(name, item)| (name.to_owned(), json_of(item)))
                            .collect(),
                    )
                })
                .collect(),
        ),
    }
}

fn json_of_value(value: &toml_edit::Value) -> Value {
    match value {
        toml_edit::Value::String(text) => json!(text.value()),
        toml_edit::Value::Integer(number) => json!(number.value()),
        toml_edit::Value::Float(number) => json!(number.value()),
        toml_edit::Value::Boolean(flag) => json!(flag.value()),
        toml_edit::Value::Datetime(time) => json!(time.value().to_string()),
        toml_edit::Value::Array(items) => Value::Array(items.iter().map(json_of_value).collect()),
        toml_edit::Value::InlineTable(table) => Value::Object(
            table
                .iter()
                .map(|(name, value)| (name.to_owned(), json_of_value(value)))
                .collect(),
        ),
    }
}

/// `LINES`.
fn lines() -> Value {
    json!([
        {"phase": "review", "label": "", "suffix": "\nCheck the diff"},
        {"phase": "", "label": "Auth", "suffix": ""},
    ])
}

/// The file as text, once the manager has written what it holds.
fn saved(rig: &Rig) -> String {
    rig.manager().force_save().expect("the file is saved");
    std::fs::read_to_string(rig.file.as_ref().expect("a file")).expect("read the file")
}

/// The `feedback` table of a file, which must be TOML.
fn on_disk(text: &str) -> Value {
    let document: toml_edit::DocumentMut = text.parse().expect("the file is valid TOML");
    json_of(document.as_item())["feedback"].clone()
}

#[tokio::test]
async fn a_save_through_the_route_is_valid_toml_and_comes_back() {
    let rig = Rig::on_file(SHIPPED);
    let answer = rig
        .post(
            FEEDBACK,
            &json!({
                "resubmit_followups": ["F2", "F3"],
                "resubmit_mode": "rotate",
                "prompt_suffix_presets": lines(),
            }),
        )
        .await;
    assert_eq!(answer.status, 200, "{}", answer.text);
    let text = saved(&rig);
    let table = on_disk(&text);
    assert_eq!(table["resubmit_followups"], json!(["F2", "F3"]));
    assert_eq!(table["resubmit_mode"], json!("rotate"));
    assert_eq!(table["prompt_suffix_presets"], lines());
    assert_eq!(
        text.matches("[[feedback.prompt_suffix_presets]]").count(),
        2
    );
    let config = prompts_of(&rig).await;
    assert_eq!(config["resubmit_followups"], json!(["F2", "F3"]));
    assert_eq!(config["resubmit_mode"], json!("rotate"));
    assert_eq!(config["prompt_suffix_presets"], lines());
}

#[tokio::test]
async fn emptying_the_lists_takes_the_tables_away_again() {
    let rig = Rig::on_file(SHIPPED);
    rig.post(FEEDBACK, &json!({"prompt_suffix_presets": lines()}))
        .await;
    saved(&rig);
    let answer = rig
        .post(
            FEEDBACK,
            &json!({"prompt_suffix_presets": [], "resubmit_followups": []}),
        )
        .await;
    assert_eq!(answer.status, 200, "{}", answer.text);
    let text = saved(&rig);
    assert!(
        !text.contains("[[feedback.prompt_suffix_presets]]"),
        "{text}"
    );
    let table = on_disk(&text);
    assert_eq!(table["prompt_suffix_presets"], json!([]));
    assert_eq!(table["resubmit_followups"], json!([]));
}

#[tokio::test]
async fn a_line_removed_in_the_page_is_gone_for_good() {
    let rig = Rig::on_file(SHIPPED);
    rig.post(FEEDBACK, &json!({"prompt_suffix_presets": lines()}))
        .await;
    saved(&rig);
    let rest = json!([lines()[1].clone()]);
    rig.post(FEEDBACK, &json!({"prompt_suffix_presets": rest}))
        .await;
    let table = on_disk(&saved(&rig));
    assert_eq!(table["prompt_suffix_presets"], rest);
}

#[tokio::test]
async fn the_reset_route_empties_what_the_page_saved() {
    let rig = Rig::on_file(SHIPPED);
    rig.post(
        FEEDBACK,
        &json!({
            "resubmit_followups": ["F2"],
            "resubmit_mode": "rotate",
            "prompt_suffix_presets": lines(),
        }),
    )
    .await;
    saved(&rig);
    let answer = rig.post_empty(RESET).await;
    assert_eq!(answer.status, 200, "{}", answer.text);
    let text = saved(&rig);
    assert!(
        !text.contains("[[feedback.prompt_suffix_presets]]"),
        "{text}"
    );
    let table = on_disk(&text);
    assert_eq!(table["resubmit_followups"], json!([]));
    assert_eq!(table["resubmit_mode"], json!("escalate"));
    assert_eq!(table["prompt_suffix_presets"], json!([]));
}

#[tokio::test]
async fn the_other_keys_and_the_comments_stay() {
    let rig = Rig::on_file(SHIPPED);
    rig.post(FEEDBACK, &json!({"resubmit_followups": ["F2"]}))
        .await;
    let text = saved(&rig);
    let table = on_disk(&text);
    assert_eq!(table["backend_max_wait"], json!(600));
    assert_eq!(table["skill_dirs"], json!(["auto"]));
    assert!(text.contains("# 从第 2 次自动回复起的句子"), "{text}");
}

// ---- test_prompt_switching_r1099.py, TestARoundTripThroughTheConfigEngine -------------------------

/// `PRESETS` of that class.
fn engine_presets() -> Value {
    json!([
        {"phase": "review", "label": "", "suffix": "\n请逐条对照"},
        {"phase": "", "label": "Auth", "suffix": ""},
    ])
}

#[tokio::test]
async fn values_survive_a_save_and_a_reload() {
    let rig = Rig::on_file(SHIPPED);
    rig.set_section(
        "feedback",
        &json!({
            "resubmit_followups": ["F2", "F3"],
            "resubmit_mode": "rotate",
            "prompt_suffix_presets": engine_presets(),
        }),
    );
    let text = saved(&rig);
    let table = on_disk(&text);
    assert_eq!(table["resubmit_followups"], json!(["F2", "F3"]));
    assert_eq!(table["resubmit_mode"], json!("rotate"));
    assert_eq!(table["prompt_suffix_presets"], engine_presets());
    let reloaded = Rig::on_file(text.as_bytes());
    let section = reloaded.section("feedback");
    assert_eq!(section["resubmit_followups"], json!(["F2", "F3"]));
    assert_eq!(section["resubmit_mode"], json!("rotate"));
    assert_eq!(section["prompt_suffix_presets"], engine_presets());
}

#[tokio::test]
async fn clearing_the_list_removes_the_tables_again() {
    let rig = Rig::on_file(SHIPPED);
    rig.set_section(
        "feedback",
        &json!({"prompt_suffix_presets": engine_presets()}),
    );
    saved(&rig);
    rig.set_section(
        "feedback",
        &json!({"prompt_suffix_presets": [], "resubmit_followups": []}),
    );
    let text = saved(&rig);
    assert!(
        !text.contains("[[feedback.prompt_suffix_presets]]"),
        "{text}"
    );
    let table = on_disk(&text);
    assert_eq!(table["prompt_suffix_presets"], json!([]));
    assert_eq!(table["resubmit_followups"], json!([]));
}

#[tokio::test]
async fn one_entry_can_be_deleted_for_good() {
    let rig = Rig::on_file(SHIPPED);
    rig.set_section(
        "feedback",
        &json!({"prompt_suffix_presets": engine_presets()}),
    );
    saved(&rig);
    let first = json!([engine_presets()[0].clone()]);
    rig.set_section("feedback", &json!({"prompt_suffix_presets": first}));
    let table = on_disk(&saved(&rig));
    assert_eq!(table["prompt_suffix_presets"], first);
}

#[tokio::test]
async fn the_engine_keeps_the_other_keys_and_the_comments() {
    let rig = Rig::on_file(SHIPPED);
    rig.set_section("feedback", &json!({"resubmit_followups": ["F2"]}));
    let text = saved(&rig);
    let table = on_disk(&text);
    assert_eq!(table["backend_max_wait"], json!(600));
    assert_eq!(table["skill_dirs"], json!(["auto"]));
    assert!(text.contains("# 从第 2 次自动回复起的句子"), "{text}");
}

#[tokio::test]
async fn the_file_holds_what_the_reader_keeps_and_not_what_was_typed() {
    // The route normalizes before it stores, so the file never holds the padding and the
    // blank lines that the page sent.
    let rig = Rig::on_file(SHIPPED);
    let answer = rig
        .post(
            FEEDBACK,
            &json!({
                "resubmit_followups": ["F2", "   ", "\nF3"],
                "resubmit_mode": " Rotate ",
                "prompt_suffix_presets": [
                    {"phase": " review ", "label": " Auth ", "suffix": "\nS "},
                    {"phase": "", "label": "", "suffix": ""},
                ],
            }),
        )
        .await;
    assert_eq!(answer.status, 200, "{}", answer.text);
    let table = on_disk(&saved(&rig));
    assert_eq!(table["resubmit_followups"], json!(["F2", "\nF3"]));
    assert_eq!(table["resubmit_mode"], json!("rotate"));
    assert_eq!(
        table["prompt_suffix_presets"],
        json!([{"phase": "review", "label": "Auth", "suffix": "\nS "}])
    );
}

//! The setting `[feedback] local_image_dirs`, and the numbers and sentences about local images that
//! the docs and the tool description state.
//!
//! Python pins these in `test_local_images_config_r726.py`, in `test_image_limits_said_as_enforced_r991.py`,
//! in the docs part of `test_html_image_becomes_a_markdown_image_r1062.py` and in the last test of
//! `test_local_images_mcp_r726.py`. The numbers come from the constants of the code. A limit that
//! changes in the code and not in the docs fails here. How a setting is read is proved by the
//! vectors of the config slice. These tests state what this slice relies on.

use std::path::PathBuf;

use ai_intervention_agent::config::dirs::{
    DEFAULT_IMAGE_DIRS, MAX_CONFIGURED_DIRS, normalize_image_dirs, normalize_skill_dirs,
};
use ai_intervention_agent::config::model::FeedbackConfig;
use ai_intervention_agent::config::paths::DEFAULT_CONFIG_TEMPLATE;
use ai_intervention_agent::config::sections::validate_section;
use ai_intervention_agent::config::toml_engine::parse_toml;
use ai_intervention_agent::images::{MAX_IMAGE_BYTES, MAX_IMAGES, MAX_TOTAL_BYTES};
use ai_intervention_agent::mcp::protocol::tool_entry;
use serde_json::{Value, json};

const MB: u64 = 1024 * 1024;

#[test]
fn the_config_model_normalises_the_setting() {
    let table = [
        (json!({}), json!(["auto"])),
        (json!({"local_image_dirs": []}), json!([])),
        (json!({"local_image_dirs": "~/shots"}), json!(["~/shots"])),
        (json!({"local_image_dirs": [3]}), json!(["auto"])),
        (json!({"local_image_dirs": null}), json!(["auto"])),
        (
            json!({"local_image_dirs": ["auto", "~/shots"]}),
            json!(["auto", "~/shots"]),
        ),
        (
            json!({"local_image_dirs": [" ~/a ", "", "~/b"]}),
            json!(["~/a", "~/b"]),
        ),
    ];
    for (raw, want) in table {
        let section = validate_section("feedback", &raw);
        assert_eq!(section["local_image_dirs"], want, "{raw}");
    }
}

#[test]
fn the_default_list_is_not_shared_between_instances() {
    let mut first = FeedbackConfig::default();
    let second = FeedbackConfig::default();
    first.local_image_dirs.push("mutated".to_owned());

    assert_eq!(second.local_image_dirs, ["auto"]);
    assert_eq!(FeedbackConfig::default().local_image_dirs, ["auto"]);
    assert_eq!(DEFAULT_IMAGE_DIRS, ["auto"]);
}

#[test]
fn the_list_is_capped_like_every_directory_setting() {
    let names: Vec<Value> = (0..100).map(|n| json!(format!("d{n}"))).collect();

    let result = normalize_image_dirs(&Value::Array(names));

    assert_eq!(result.len(), MAX_CONFIGURED_DIRS);
    assert_eq!(result[0], "d0");
}

#[test]
fn images_and_skills_read_their_folder_lists_the_same_way() {
    let values = [
        json!(null),
        json!([]),
        json!("x"),
        json!(["auto"]),
        json!(["a", "", " b "]),
        json!([1, null]),
        json!(5),
        json!({"a": 1}),
        json!(["a", "b"]),
    ];
    for value in values {
        assert_eq!(
            normalize_image_dirs(&value),
            normalize_skill_dirs(&value),
            "{value}"
        );
    }
}

#[test]
fn the_shipped_default_file_declares_the_setting_with_the_default() {
    let data = parse_toml(DEFAULT_CONFIG_TEMPLATE).expect("the template of the config file parses");
    let section = &data["feedback"];

    assert_eq!(section["local_image_dirs"], json!(["auto"]));
    assert_eq!(
        validate_section("feedback", section)["local_image_dirs"],
        section["local_image_dirs"]
    );
}

/// A file of the `docs` folder of the repository.
fn doc(name: &str) -> String {
    let path = PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .join("../../docs")
        .join(name);
    std::fs::read_to_string(&path).unwrap_or_else(|error| panic!("{}: {error}", path.display()))
}

/// The words of a text with one space between them. Python does this before it looks for a
/// sentence in a doc that wraps its lines.
fn words(text: &str) -> String {
    text.split_whitespace().collect::<Vec<_>>().join(" ")
}

fn english_limits() -> String {
    format!(
        "max {MAX_IMAGES} per message, {} MB each, {} MB in all",
        MAX_IMAGE_BYTES / MB,
        MAX_TOTAL_BYTES / MB
    )
}

#[test]
fn the_configuration_guide_states_the_limits_the_code_enforces() {
    let each = MAX_IMAGE_BYTES >> 20;
    let all = MAX_TOTAL_BYTES >> 20;
    let table = [
        (
            "configuration.md",
            format!("At most {MAX_IMAGES} images per prompt, {each} MB each and {all} MB together"),
        ),
        (
            "configuration.zh-CN.md",
            format!("每条提示词最多 {MAX_IMAGES} 张，单张不超过 {each} MB，合计不超过 {all} MB"),
        ),
    ];
    for (name, limits) in table {
        let text = doc(name);
        assert!(
            text.contains("local_image_dirs"),
            "{name} does not name the setting"
        );
        assert!(text.contains(&limits), "{name} does not say: {limits}");
    }
}

#[test]
fn the_three_limits_are_whole_megabytes() {
    assert_eq!(MAX_IMAGE_BYTES % MB, 0);
    assert_eq!(MAX_TOTAL_BYTES % MB, 0);
}

#[test]
fn the_tool_description_names_all_three_limits() {
    let entry = tool_entry();
    let description = entry["inputSchema"]["properties"]["message"]["description"]
        .as_str()
        .expect("the tool entry describes the message");

    assert!(description.contains(&english_limits()), "{description}");
}

#[test]
fn the_tool_docs_name_all_three_limits() {
    let english = words(&doc("mcp_tools.md"));
    assert!(english.contains(&english_limits()), "mcp_tools.md");

    let chinese = doc("mcp_tools.zh-CN.md");
    let want = format!(
        "每条消息最多 {MAX_IMAGES} 张，单张不超过 {} MB，合计不超过 {} MB",
        MAX_IMAGE_BYTES / MB,
        MAX_TOTAL_BYTES / MB
    );
    assert!(chinese.contains(&want), "mcp_tools.zh-CN.md");
}

#[test]
fn the_docs_say_what_happens_to_an_html_tag() {
    let table = [
        (
            "configuration.md",
            "shows a Markdown image in its place that keeps only the tag's `alt` text",
        ),
        (
            "configuration.zh-CN.md",
            "标签会被一张 Markdown 图片取代，只保留标签的 `alt` 文本",
        ),
        (
            "mcp_tools.md",
            "An `<img>` tag is shown as a Markdown image that keeps only its `alt` text",
        ),
        (
            "mcp_tools.zh-CN.md",
            "`<img>` 标签会显示成一张只保留 `alt` 文本的 Markdown 图片",
        ),
        (
            "mcp_tools.md",
            "Raw HTML is shown as text; only `<br>` breaks a line",
        ),
        (
            "mcp_tools.zh-CN.md",
            "原始 HTML 按文字显示，只有 `<br>` 会换行",
        ),
    ];
    for (name, sentence) in table {
        assert!(
            words(&doc(name)).contains(sentence),
            "{name} lacks: {sentence}"
        );
    }
}

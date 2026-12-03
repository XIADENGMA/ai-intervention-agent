//! Replays `contract/vectors/local_images_tags.json.gz`: the messages of the Python tests of the
//! `<img>` tag, `test_html_image_becomes_a_markdown_image_r1062.py`.
//!
//! A tag is replaced as a whole by a Markdown image whose label cannot get out of its brackets.
//! The Python file also draws the result with the renderers of the Web UI. Those are JavaScript
//! that the port serves unchanged, so what the port owes them is the same text, and these cases
//! check the text.

#![cfg(unix)]

mod local_images_support;

use std::fs;
use std::path::PathBuf;

use ai_intervention_agent::mcp::local_images::prepare::prepare_prompt_images;
use ai_intervention_agent::mcp::local_images::read::RealDisk;
use aiia_contract::vectors::{self, Replay};
use local_images_support::{build_tree, fresh_root, result_of, set, text};
use serde_json::Value;

const TASK: &str = "task-r1062";

/// Run the cases of the named groups.
fn replay_groups(groups: &[&str], name: &str) {
    let data = vectors::load("local_images_tags").expect("load vectors");
    let (_folder, root) = fresh_root();
    build_tree(&root, &data["tree"]);
    let roots: Vec<PathBuf> = vec![fs::canonicalize(&root).expect("real folder")];
    let mut replay = Replay::new();
    for case in set(&data, "prompts") {
        if !groups.contains(&text(case, "group")) {
            continue;
        }
        let prepared = prepare_prompt_images(text(case, "prompt"), TASK, &roots, None, &RealDisk);
        replay.check(
            "prepare_prompt_images",
            &Value::String(format!("{}: {}", text(case, "name"), case["prompt"])),
            &result_of(&prepared, &root),
            &case["out"],
        );
    }
    replay.finish(name);
}

#[test]
fn a_tag_is_replaced_as_a_whole_the_way_python_replaces_it() {
    replay_groups(
        &["conversions", "around", "not_read"],
        "local_images_tags conversions",
    );
}

#[test]
fn the_label_cannot_get_out_of_its_brackets_and_is_cut_as_python_cuts_it() {
    replay_groups(&["labels", "cuts"], "local_images_tags labels");
}

#[test]
fn the_messages_that_the_renderers_draw_come_out_as_python_wrote_them() {
    replay_groups(&["renderers"], "local_images_tags renderers");
}

#[test]
fn four_thousand_tags_with_junk_in_them_come_out_as_python_wrote_them() {
    replay_groups(&["junk"], "local_images_tags junk");
}

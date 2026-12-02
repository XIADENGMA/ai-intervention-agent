//! Replays `contract/vectors/local_images_prepare.json.gz`: `prepare_prompt_images` and
//! `encode_prompt_images` of `local_images.py` on trees of files.
//!
//! A case names a tree, the folders that are allowed, the home and the prompt. The result is the
//! prompt that goes to the Web UI, the images that were read as `[mime_type, size, sha256]`, and
//! the references that were skipped with the name of the reason. The recorder ran every case
//! under two roots of different lengths. `<root>` stands for the root in a prompt and a result.

#![cfg(unix)]

mod local_images_support;

use std::fs;
use std::path::{Path, PathBuf};

use ai_intervention_agent::mcp::local_images::Reason;
use ai_intervention_agent::mcp::local_images::encode::encode_prompt_images;
use ai_intervention_agent::mcp::local_images::prepare::{Prepared, prepare_prompt_images};
use ai_intervention_agent::mcp::local_images::read::RealDisk;
use aiia_contract::vectors::{self, Replay};
use aiia_types::PromptImage;
use local_images_support::{blur, build_tree, bytes_of, fill, fresh_root, set, text};
use serde_json::{Value, json};
use sha2::{Digest, Sha256};

fn reason_name(reason: Reason) -> &'static str {
    match reason {
        Reason::Outside => "OUTSIDE",
        Reason::NotFound => "NOT_FOUND",
        Reason::NotImage => "NOT_IMAGE",
        Reason::TooLarge => "TOO_LARGE",
        Reason::TooMany => "TOO_MANY",
        Reason::Unreadable => "UNREADABLE",
    }
}

fn hex(bytes: &[u8]) -> String {
    bytes.iter().map(|byte| format!("{byte:02x}")).collect()
}

fn result_of(prepared: &Prepared, root: &Path) -> Value {
    json!({
        "prompt": blur(&prepared.prompt, root),
        "images": prepared.images.iter().map(|image| {
            json!([image.mime_type, image.data.len(), hex(&Sha256::digest(&image.data))])
        }).collect::<Vec<_>>(),
        "skipped": prepared.skipped.iter().map(|skipped| {
            json!([blur(&skipped.reference, root), reason_name(skipped.reason)])
        }).collect::<Vec<_>>(),
    })
}

/// Run the cases of one tree. A case that reads the file that nobody may open is left out when
/// this process may open it, which is the case for the superuser.
fn replay_tree(name: &str) {
    let data = vectors::load("local_images_prepare").expect("load vectors");
    let (_folder, root) = fresh_root();
    build_tree(&root, &data["trees"][name]);
    let can_open_locked = fs::File::open(root.join("work/locked.png")).is_ok();
    let home_of = |case: &Value| root.join(text(case, "home"));
    let mut replay = Replay::new();
    for case in set(&data, "prepare") {
        if text(case, "tree") != name || (can_open_locked && case["needs_unreadable"] == true) {
            continue;
        }
        let roots: Vec<PathBuf> = case["roots"]
            .as_array()
            .expect("roots")
            .iter()
            .map(|rel| {
                fs::canonicalize(root.join(rel.as_str().expect("a folder"))).expect("real folder")
            })
            .collect();
        let home = home_of(case);
        let prepared = prepare_prompt_images(
            &fill(text(case, "prompt"), &root),
            text(case, "task_id"),
            &roots,
            Some(&home),
            &RealDisk,
        );
        replay.check(
            "prepare_prompt_images",
            &json!({"roots": case["roots"], "prompt": case["prompt"]}),
            &result_of(&prepared, &root),
            &case["out"],
        );
    }
    replay.finish(&format!("local_images_prepare {name}"));
}

#[test]
fn prompts_in_the_small_tree_match_python() {
    replay_tree("small");
}

#[test]
fn prompts_in_the_big_tree_match_python() {
    replay_tree("big");
}

#[test]
fn encoded_images_match_python() {
    let data = vectors::load("local_images_prepare").expect("load vectors");
    let mut replay = Replay::new();
    for case in set(&data, "encode") {
        let images: Vec<PromptImage> = case["images"]
            .as_array()
            .expect("images")
            .iter()
            .map(|image| PromptImage {
                mime_type: text(image, "mime_type").to_owned(),
                data: bytes_of(&image["data"]),
            })
            .collect();
        let got = Value::Array(encode_prompt_images(&images));
        replay.check("encode_prompt_images", &case["images"], &got, &case["out"]);
    }
    replay.finish("local_images_prepare encode");
}

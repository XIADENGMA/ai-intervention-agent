//! Prompts that are made to be slow to scan, and what the reader does with them.
//!
//! The agent writes the prompt and may send megabytes of it. The reader must look at it once, not
//! once for every reference. These tests are the ones of `test_scanning_is_linear_on_hostile_input`,
//! `TestAHostileTagIsReadInOnePass` and `TestTheCostStaysSmall`. Python only times them. Here every
//! prompt also gets the answer that Python gave, as a digest, so that a quick scan is not a wrong
//! one (`contract/vectors/local_images_hostile.json.gz`).
//!
//! The limit is far above the cost of a single pass and far below the cost of a scan that reads the
//! rest of the text for every reference, which would need minutes. That is why it does not depend
//! on the machine.

#![cfg(unix)]

mod local_images_support;

use std::collections::BTreeMap;
use std::fs;
use std::path::PathBuf;
use std::sync::mpsc;
use std::thread;
use std::time::Duration;

use ai_intervention_agent::mcp::local_images::prepare::{Prepared, prepare_prompt_images};
use ai_intervention_agent::mcp::local_images::read::RealDisk;
use aiia_contract::vectors::{self, Replay};
use local_images_support::{build_tree, fresh_root, hex, reason_name, set};
use serde_json::{Value, json};
use sha2::{Digest, Sha256};

const LIMIT: Duration = Duration::from_secs(30);
const TASK: &str = "proj-1234";

/// Runs `work` on another thread and fails the test when it takes longer than `limit`, so that a
/// scan which does not end does not hold the test run.
fn within<T: Send + 'static>(limit: Duration, work: impl FnOnce() -> T + Send + 'static) -> T {
    let (sender, receiver) = mpsc::channel();
    thread::spawn(move || {
        let _ = sender.send(work());
    });
    receiver
        .recv_timeout(limit)
        .unwrap_or_else(|_| panic!("the prompt was not scanned within {limit:?}"))
}

/// The folder that the prompts name, with its files, and the allowed folder that holds them.
struct Tree {
    _folder: tempfile::TempDir,
    roots: Vec<PathBuf>,
}

fn tree_of(spec: &Value) -> Tree {
    let (folder, root) = fresh_root();
    build_tree(&root, spec);
    let real = fs::canonicalize(&root).expect("real folder");
    Tree {
        _folder: folder,
        roots: vec![real],
    }
}

fn prepare_within(prompt: String, roots: &[PathBuf]) -> Prepared {
    let roots = roots.to_vec();
    within(LIMIT, move || {
        prepare_prompt_images(&prompt, TASK, &roots, None, &RealDisk)
    })
}

/// The prompt of a case: every piece repeated as often as its count says.
fn prompt_of(parts: &Value) -> String {
    parts
        .as_array()
        .expect("parts")
        .iter()
        .map(|part| {
            let count = usize::try_from(part[1].as_u64().expect("a count")).expect("a count");
            part[0].as_str().expect("a piece").repeat(count)
        })
        .collect()
}

/// What the recorder wrote about the answer: the prompt as length and digest, the images, and
/// how many references were skipped for each reason.
fn answer(prepared: &Prepared) -> Value {
    let mut skipped: BTreeMap<&str, usize> = BTreeMap::new();
    for item in &prepared.skipped {
        *skipped.entry(reason_name(item.reason)).or_default() += 1;
    }
    json!({
        "prompt_chars": prepared.prompt.chars().count(),
        "prompt_sha256": hex(&Sha256::digest(prepared.prompt.as_bytes())),
        "images": prepared.images.iter().map(|image| {
            json!([image.mime_type, image.data.len(), hex(&Sha256::digest(&image.data))])
        }).collect::<Vec<_>>(),
        "skipped": skipped,
    })
}

#[test]
fn hostile_prompts_are_scanned_in_one_pass_and_answered_as_python_answers() {
    let data = vectors::load("local_images_hostile").expect("load vectors");
    let tree = tree_of(&data["tree"]);
    let mut replay = Replay::new();
    for case in set(&data, "prompts") {
        let prepared = prepare_within(prompt_of(&case["parts"]), &tree.roots);
        replay.check(
            "prepare_prompt_images",
            &case["name"],
            &answer(&prepared),
            &case["out"],
        );
    }
    replay.finish("local_images_hostile");
}

/// Runs of 1, 2, 3 ... backticks, each followed by a space, and an image behind them.
fn image_behind_runs_of_every_length(size: usize) -> String {
    let mut prompt = String::new();
    let mut length = 1;
    while prompt.len() < size {
        prompt.push_str(&"`".repeat(length));
        prompt.push(' ');
        length += 1;
    }
    prompt.push_str("![shot](shot.png)");
    prompt
}

#[test]
fn an_image_behind_eight_megabytes_of_runs_is_still_found() {
    let data = vectors::load("local_images_hostile").expect("load vectors");
    let tree = tree_of(&data["tree"]);
    let prepared = prepare_within(image_behind_runs_of_every_length(8_000_000), &tree.roots);
    assert_eq!(prepared.images.len(), 1);
    assert!(prepared.skipped.is_empty());
    assert!(
        prepared
            .prompt
            .ends_with("![shot](/api/tasks/proj-1234/images/0)"),
        "{}",
        &prepared.prompt[prepared.prompt.len() - 60..]
    );
}

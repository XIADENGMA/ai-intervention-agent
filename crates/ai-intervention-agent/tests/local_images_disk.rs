//! `DiskImages`, the reader that the server uses, through the trait that the tool calls.
//!
//! These are the checks of `_prepare_local_images` in `test_local_images_mcp_r726.py` that do not
//! need a client or a Web UI: the setting and the roots of the client decide which folders are
//! allowed, a file outside them is not read, and what comes out is the prompt and the images that
//! the task carries. The call itself, with its deadlines, is in `mcp_local_images_flow.rs`.

#![cfg(unix)]

use std::fs;
use std::os::unix::fs::PermissionsExt;
use std::path::{Path, PathBuf};
use std::sync::Arc;

use ai_intervention_agent::mcp::local_images::places::{NoTempDir, Places};
use ai_intervention_agent::mcp::local_images::{
    DiskImages, ImageFailure, LocalImages, PreparedPrompt, Reason, SkippedImage,
};
use base64::Engine as _;
use base64::engine::general_purpose::STANDARD;
use serde_json::{Value, json};

const PNG_HEX: &str = "89504e470d0a1a0a0000000d49484452000000010000000108060000001f15c489\
                       0000000d4944415478da63f8cfc0f01f0005000201a1b0d1d40000000049454e44ae426082";
const TASK: &str = "task-r726";

fn png() -> Vec<u8> {
    (0..PNG_HEX.len())
        .step_by(2)
        .map(|at| u8::from_str_radix(&PNG_HEX[at..at + 2], 16).expect("hex"))
        .collect()
}

/// The places of one test: no working directory and no home, and the one temporary folder that
/// the test names, so that `auto` adds nothing that the test did not choose.
struct Fixed {
    temp: Result<Vec<PathBuf>, NoTempDir>,
}

impl Places for Fixed {
    fn cwd(&self) -> Option<PathBuf> {
        None
    }

    fn home(&self) -> Option<PathBuf> {
        None
    }

    fn temp_dirs(&self) -> Result<Vec<PathBuf>, NoTempDir> {
        self.temp.clone()
    }
}

/// A workspace with one image in it, a file beside it, and an empty folder for `auto` to add.
struct Setup {
    _folder: tempfile::TempDir,
    workspace: PathBuf,
    secret: PathBuf,
    reader: DiskImages,
}

fn setup() -> Setup {
    let folder = tempfile::Builder::new()
        .prefix("li-")
        .tempdir_in("/tmp")
        .expect("temp dir in /tmp");
    let root = fs::canonicalize(folder.path()).expect("real path");
    let workspace = root.join("workspace");
    let elsewhere = root.join("elsewhere");
    fs::create_dir(&workspace).expect("workspace");
    fs::create_dir(&elsewhere).expect("elsewhere");
    fs::write(workspace.join("shot.png"), png()).expect("image");
    let secret = root.join("secret.png");
    fs::write(&secret, png()).expect("secret");
    let reader = DiskImages::with_places(Arc::new(Fixed {
        temp: Ok(vec![elsewhere]),
    }));
    Setup {
        _folder: folder,
        workspace,
        secret,
        reader,
    }
}

fn text(path: &Path) -> String {
    path.to_string_lossy().into_owned()
}

fn the_image() -> Value {
    json!({"mime_type": "image/png", "data": STANDARD.encode(png())})
}

fn prepare(
    set: &Setup,
    setting: &Value,
    roots: &[PathBuf],
    message: &str,
) -> Result<PreparedPrompt, ImageFailure> {
    set.reader.prepare(setting, roots, message, TASK)
}

#[test]
fn an_image_inside_a_client_root_is_attached_and_the_prompt_rewritten() {
    let set = setup();
    let setting = json!([text(&set.workspace)]);
    let prepared = prepare(
        &set,
        &setting,
        std::slice::from_ref(&set.workspace),
        "look: ![shot](shot.png)",
    )
    .expect("prepared");
    assert_eq!(prepared.images, [the_image()]);
    assert_eq!(
        prepared.prompt,
        format!("look: ![shot](/api/tasks/{TASK}/images/0)")
    );
    assert!(prepared.skipped.is_empty());
}

#[test]
fn the_default_setting_hands_the_client_roots_to_the_resolver() {
    let set = setup();
    let setting = json!(["auto"]);
    let with_roots = prepare(
        &set,
        &setting,
        std::slice::from_ref(&set.workspace),
        "![x](shot.png)",
    )
    .expect("prepared");
    assert_eq!(with_roots.images, [the_image()]);
    // The same reference with no client root names no file in any folder that `auto` adds.
    let without = prepare(&set, &setting, &[], "![x](shot.png)").expect("prepared");
    assert!(without.images.is_empty());
    assert_eq!(
        without.skipped,
        [SkippedImage {
            reference: "shot.png".to_owned(),
            reason: Reason::NotFound
        }]
    );
}

#[test]
fn a_file_outside_the_allowed_folders_is_not_read() {
    let set = setup();
    // Nobody may open it. A reader that tried would call it unreadable and not outside.
    fs::set_permissions(&set.secret, fs::Permissions::from_mode(0o000)).expect("lock the file");
    let reference = text(&set.secret);
    let prepared = prepare(
        &set,
        &json!([text(&set.workspace)]),
        std::slice::from_ref(&set.workspace),
        &format!("![s]({reference})"),
    )
    .expect("prepared");
    assert!(prepared.images.is_empty());
    assert_eq!(
        prepared.skipped,
        [SkippedImage {
            reference,
            reason: Reason::Outside
        }]
    );
    assert!(prepared.prompt.contains("image not shown"), "{prepared:?}");
}

#[test]
fn a_setting_that_names_no_folder_switches_the_feature_off() {
    let set = setup();
    assert!(!set.reader.has_directories(&json!([])));
    assert!(set.reader.has_directories(&json!(["auto"])));
    assert!(set.reader.has_directories(&json!([text(&set.workspace)])));
}

#[test]
fn a_setting_that_is_no_list_means_the_default() {
    let set = setup();
    for setting in [Value::Null, json!("auto"), json!(5), json!({"auto": true})] {
        assert!(set.reader.has_directories(&setting), "{setting}");
        let prepared = prepare(
            &set,
            &setting,
            std::slice::from_ref(&set.workspace),
            "![x](shot.png)",
        )
        .expect("prepared");
        assert_eq!(prepared.images, [the_image()], "{setting}");
    }
}

#[test]
fn a_prompt_is_looked_at_only_when_it_may_hold_an_image() {
    let set = setup();
    for message in [
        "plain text with [a link](https://example.com) and `code`",
        "",
        "an exclamation mark! and a bracket [",
    ] {
        assert!(!set.reader.has_candidates(message), "{message:?}");
    }
    for message in [
        "![x](a.png)",
        "<img src=a.png>",
        "before <IMG SRC=a.png> after",
    ] {
        assert!(set.reader.has_candidates(message), "{message:?}");
    }
}

#[test]
fn a_missing_temporary_folder_fails_the_whole_step_with_the_words_of_python() {
    let failing = DiskImages::with_places(Arc::new(Fixed {
        temp: Err(NoTempDir {
            searched: "['/gone']".to_owned(),
        }),
    }));
    let failure = failing
        .prepare(&json!(["auto"]), &[], "![x](shot.png)", TASK)
        .expect_err("a failure");
    assert_eq!(
        failure,
        ImageFailure(
            "FileNotFoundError: [Errno 2] No usable temporary directory found in ['/gone']"
                .to_owned()
        )
    );
}

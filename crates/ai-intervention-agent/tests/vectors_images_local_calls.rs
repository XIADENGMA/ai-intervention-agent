//! Replays `contract/vectors/images_local_calls.json.gz`: the calls that the tests of
//! `tests/test_local_images_r726.py` make on `local_images.py`, with the files that each test
//! had under its folder.
//!
//! The recorder ran the test file under a plugin that wraps the functions of the module and
//! keeps what each test passed in and what it got back. A case is one test, with its parameters.
//! This test makes every call of every case on the Rust code and compares the whole answer.
//!
//! A case marked `seam` patched the module or the system under the call, so its answer cannot
//! be reproduced. `images_local_seams.rs` holds the twin of each of them.
//!
//! A folder is a token in a case and in an answer: `<root>` for the folder of the test, and
//! `<temp>`, `<cwd>` and `<home>` for the places of the run, and `<slashtmp>` for the real path of
//! `/tmp`. This test builds the same places under folders of its own. A text of more than 4096
//! characters is a list of `[piece, count]` runs, and an answer of that size is its length and
//! SHA-256.

#![cfg(unix)]

mod local_images_support;

use std::fs;
use std::path::{Path, PathBuf};
use std::sync::mpsc;
use std::thread;
use std::time::Duration;

use ai_intervention_agent::config::dirs::normalize_image_dirs;
use ai_intervention_agent::images::sniff_image_mime;
use ai_intervention_agent::mcp::local_images::encode::{encode_prompt_images, image_url};
use ai_intervention_agent::mcp::local_images::paths::{
    file_uri_to_path, is_inside, resolve_allowed_dirs,
};
use ai_intervention_agent::mcp::local_images::places::{NoTempDir, Places};
use ai_intervention_agent::mcp::local_images::prepare::prepare_prompt_images;
use ai_intervention_agent::mcp::local_images::read::{RealDisk, read_image};
use ai_intervention_agent::mcp::local_images::scan::{code_ranges, has_image_candidates};
use ai_intervention_agent::web::uploads::prompt_images::parse_prompt_images;
use aiia_contract::vectors::{self, Replay};
use aiia_types::PromptImage;
use base64::Engine as _;
use base64::engine::general_purpose::STANDARD;
use local_images_support::{build_tree, fresh_root, hex, reason_name, text};
use serde_json::{Value, json};
use sha2::{Digest, Sha256};

/// A text of more than this many characters is a list of runs in the vector, and a prompt of
/// more than this is its length and SHA-256.
const LONG: usize = 4096;

/// The places of the run that the recorder made: the temporary folder, the working directory and
/// the home, each a folder of its own.
struct Env {
    temp: PathBuf,
    cwd: PathBuf,
    home: PathBuf,
    slash_tmp: PathBuf,
    // Keeps the folders until the replay is over.
    _folder: tempfile::TempDir,
}

impl Env {
    fn new() -> Self {
        let (folder, base) = fresh_root();
        let temp = base.join("T");
        let cwd = base.join("cwd");
        let home = base.join("home");
        for place in [&temp, &cwd, &home] {
            fs::create_dir(place).expect("a place of the run");
        }
        Self {
            temp,
            cwd,
            home,
            slash_tmp: fs::canonicalize("/tmp").expect("the real path of /tmp"),
            _folder: folder,
        }
    }

    /// The folders that have a token, the longest first, as the recorder replaced them.
    fn tokens(&self, root: Option<&Path>, with_slash_tmp: bool) -> Vec<(String, &'static str)> {
        let mut found: Vec<(String, &'static str)> = vec![
            (self.temp.to_string_lossy().into_owned(), "<temp>"),
            (self.cwd.to_string_lossy().into_owned(), "<cwd>"),
            (self.home.to_string_lossy().into_owned(), "<home>"),
        ];
        if with_slash_tmp {
            found.push((self.slash_tmp.to_string_lossy().into_owned(), "<slashtmp>"));
        }
        if let Some(root) = root {
            found.push((root.to_string_lossy().into_owned(), "<root>"));
        }
        found.sort_by_key(|(real, _)| std::cmp::Reverse(real.len()));
        found
    }

    /// The text of a case with each token replaced by the folder that it stands for.
    fn fill(&self, text: &str, root: Option<&Path>) -> String {
        self.tokens(root, true)
            .into_iter()
            .fold(text.to_owned(), |text, (real, token)| {
                text.replace(token, &real)
            })
    }

    /// A JSON value of a case with a token filled in every text of it.
    fn fill_value(&self, value: &Value, root: Option<&Path>) -> Value {
        match value {
            Value::String(text) => Value::String(self.fill(text, root)),
            Value::Array(items) => Value::Array(
                items
                    .iter()
                    .map(|item| self.fill_value(item, root))
                    .collect(),
            ),
            other => other.clone(),
        }
    }

    /// The text of an answer with each folder replaced by its token. The real path of `/tmp` is
    /// only written for the folders that a call returns. The recorder ran on a machine where it
    /// is not `/tmp`, and a prompt that names `/tmp` is not one of those folders.
    fn blur(&self, text: &str, root: Option<&Path>, with_slash_tmp: bool) -> String {
        self.tokens(root, with_slash_tmp)
            .into_iter()
            .fold(text.to_owned(), |text, (real, token)| {
                text.replace(&real, token)
            })
    }
}

/// The places that one call of `resolve_allowed_dirs` was given: the recorded ones, or the places
/// of the run when the call gave none.
struct Fixed {
    cwd: PathBuf,
    home: PathBuf,
    temp: Vec<PathBuf>,
}

impl Places for Fixed {
    fn cwd(&self) -> Option<PathBuf> {
        Some(self.cwd.clone())
    }

    fn home(&self) -> Option<PathBuf> {
        Some(self.home.clone())
    }

    fn temp_dirs(&self) -> Result<Vec<PathBuf>, NoTempDir> {
        Ok(self.temp.clone())
    }
}

/// The text that a call holds: itself, or the runs that it stands for.
fn text_of(value: &Value) -> String {
    match value {
        Value::String(text) => text.clone(),
        Value::Object(map) => map["runs"]
            .as_array()
            .expect("runs")
            .iter()
            .map(|run| {
                let count = usize::try_from(run[1].as_u64().expect("count")).expect("count");
                run[0].as_str().expect("piece").repeat(count)
            })
            .collect(),
        other => panic!("not a text: {other}"),
    }
}

fn digest(text: &str) -> Value {
    json!({
        "chars": text.chars().count(),
        "sha256": hex(&Sha256::digest(text.as_bytes())),
    })
}

fn prepared_form(prompt: &str, images: &[PromptImage], skipped: Vec<Value>) -> Value {
    json!({
        "prompt": if prompt.chars().count() <= LONG { json!(prompt) } else { digest(prompt) },
        "images": images.iter().map(|image| {
            json!([image.mime_type, image.data.len(), hex(&Sha256::digest(&image.data))])
        }).collect::<Vec<_>>(),
        "skipped": skipped,
    })
}

/// An image of a recorded list: `[mime_type, base64]`.
fn pair_image(pair: &Value) -> PromptImage {
    PromptImage {
        mime_type: pair[0].as_str().expect("mime type").to_owned(),
        data: STANDARD
            .decode(pair[1].as_str().expect("base64"))
            .expect("base64 data"),
    }
}

fn path_form(path: Option<PathBuf>, env: &Env, root: Option<&Path>) -> Value {
    json!(path.map(|path| env.blur(&path.to_string_lossy(), root, false)))
}

/// What one call answers, in the form that the recorder wrote.
fn answer(call: &Value, env: &Env, root: Option<&Path>) -> Value {
    let args = &call["args"];
    let fill = |value: &Value| env.fill(value.as_str().expect("a text"), root);
    match text(call, "fn") {
        "sniff_image_mime" => {
            let head = STANDARD
                .decode(args[0].as_str().expect("base64"))
                .expect("base64 head");
            json!(sniff_image_mime(&head))
        }
        "image_url" => json!(image_url(
            args[0].as_str().expect("task"),
            usize::try_from(args[1].as_u64().expect("index")).expect("index"),
        )),
        "normalize_image_dirs" => json!(normalize_image_dirs(&args[0])),
        "resolve_allowed_dirs" => {
            let place = |key: &str, default: &Path| match &args[key] {
                Value::Null => default.to_path_buf(),
                value => PathBuf::from(fill(value)),
            };
            let places = Fixed {
                cwd: place("cwd", &env.cwd),
                home: place("home", &env.home),
                temp: vec![env.temp.clone(), env.slash_tmp.clone()],
            };
            let roots: Vec<PathBuf> = args["roots"]
                .as_array()
                .expect("roots")
                .iter()
                .map(|root| PathBuf::from(fill(root)))
                .collect();
            let setting = env.fill_value(&args["setting"], root);
            let got = resolve_allowed_dirs(&setting, &roots, &places).expect("a temporary folder");
            json!(
                got.iter()
                    .map(|path| env.blur(&path.to_string_lossy(), root, true))
                    .collect::<Vec<_>>()
            )
        }
        "file_uri_to_path" => path_form(file_uri_to_path(&fill(&args[0])), env, root),
        "prepare_prompt_images" => {
            let roots: Vec<PathBuf> = args["roots"]
                .as_array()
                .expect("roots")
                .iter()
                .map(|root| PathBuf::from(fill(root)))
                .collect();
            let prompt = env.fill(&text_of(&args["prompt"]), root);
            let prepared = prepare_prompt_images(
                &prompt,
                text(args, "task"),
                &roots,
                Some(&env.home),
                &RealDisk,
            );
            let skipped = prepared
                .skipped
                .iter()
                .map(|skipped| {
                    json!([
                        env.blur(&skipped.reference, root, false),
                        reason_name(skipped.reason)
                    ])
                })
                .collect();
            prepared_form(
                &env.blur(&prepared.prompt, root, false),
                &prepared.images,
                skipped,
            )
        }
        "encode_prompt_images" => {
            let images: Vec<PromptImage> = args
                .as_array()
                .expect("images")
                .iter()
                .map(pair_image)
                .collect();
            Value::Array(encode_prompt_images(&images))
        }
        "parse_prompt_images" => Value::Array(
            parse_prompt_images(&args[0])
                .iter()
                .map(|image| match image {
                    Some(image) => json!([image.mime_type, STANDARD.encode(&image.data)]),
                    None => Value::Null,
                })
                .collect(),
        ),
        "has_image_candidates" => json!(has_image_candidates(&text_of(&args[0]))),
        "_is_inside" => json!(is_inside(
            Path::new(&fill(&args[0])),
            Path::new(&fill(&args[1]))
        )),
        "_read_image" => {
            let path = PathBuf::from(fill(&args[0]));
            let budget = args[1].as_u64().expect("budget");
            match read_image(&path, budget, &RealDisk) {
                Ok(image) => json!([
                    image.mime_type,
                    image.data.len(),
                    hex(&Sha256::digest(&image.data))
                ]),
                Err(reason) => json!({"skip": reason_name(reason)}),
            }
        }
        "_code_ranges" => {
            let chars: Vec<char> = text_of(&args[0]).chars().collect();
            json!(
                code_ranges(&chars)
                    .iter()
                    .map(|(start, end)| json!([start, end]))
                    .collect::<Vec<_>>()
            )
        }
        other => panic!("no replay for the call {other}"),
    }
}

/// The answer that the recorder saw: the value, or the reason that `_read_image` refused.
fn recorded(call: &Value) -> Value {
    assert!(
        call.get("error").is_none(),
        "a call that raised has no replay: {call}"
    );
    match call.get("skip") {
        Some(reason) => json!({"skip": reason}),
        None => call["out"].clone(),
    }
}

/// Whether this process can open a file that the recorder made unreadable, as the superuser can.
fn can_open_locked(root: &Path, tree: &Value) -> bool {
    tree["locked"]
        .as_array()
        .into_iter()
        .flatten()
        .any(|rel| fs::File::open(root.join(rel.as_str().expect("a path"))).is_ok())
}

fn replay_file(name: &str) {
    let data = vectors::load("images_local_calls").expect("load vectors");
    let cases = data["files"][name].as_array().expect("cases of the file");
    let env = Env::new();
    let mut replay = Replay::new();
    for case in cases {
        if case["seam"] == true {
            assert!(case.get("calls").is_none(), "a seam case keeps no calls");
            continue;
        }
        let (_folder, root) = fresh_root();
        let tree = case["trees"].as_array().and_then(|trees| trees.first());
        if let Some(spec) = tree {
            build_tree(&root, spec);
            if can_open_locked(&root, spec) {
                continue;
            }
        }
        let root = Some(root.as_path());
        for call in case["calls"].as_array().expect("calls") {
            let what = format!("{} {}", text(case, "id"), text(call, "fn"));
            replay.check(
                &what,
                &call["args"],
                &answer(call, &env, root),
                &recorded(call),
            );
        }
    }
    replay.finish(&format!("images_local_calls {name}"));
}

/// A call that blocks for good would stall the whole run, and a pipe in a tree does that when the
/// open waits for a writer. The replay runs in a worker, and the test gives it a time to finish.
/// A panic of the worker is the panic of the test.
fn replay_within(name: &'static str, limit: Duration) {
    let (done, finished) = mpsc::channel();
    let worker = thread::spawn(move || {
        replay_file(name);
        let _ = done.send(());
    });
    match finished.recv_timeout(limit) {
        Ok(()) => worker.join().expect("the replay finished"),
        Err(mpsc::RecvTimeoutError::Disconnected) => {
            if let Err(panic) = worker.join() {
                std::panic::resume_unwind(panic);
            }
        }
        Err(mpsc::RecvTimeoutError::Timeout) => {
            panic!("the replay of {name} is stuck: a call blocks for more than {limit:?}")
        }
    }
}

#[test]
fn the_calls_of_test_local_images_r726_match_python() {
    replay_within("test_local_images_r726.py", Duration::from_secs(60));
}

#[test]
fn every_case_of_the_file_is_kept_and_the_seam_cases_are_the_known_ones() {
    let data = vectors::load("images_local_calls").expect("load vectors");
    let cases = data["files"]["test_local_images_r726.py"]
        .as_array()
        .expect("cases");
    assert_eq!(cases.len(), 159, "the file has 159 cases");
    let seams: Vec<&str> = cases
        .iter()
        .filter(|case| case["seam"] == true)
        .map(|case| text(case, "id"))
        .collect();
    assert_eq!(
        seams.len(),
        21,
        "the cases that patch the module: {seams:?}"
    );
}

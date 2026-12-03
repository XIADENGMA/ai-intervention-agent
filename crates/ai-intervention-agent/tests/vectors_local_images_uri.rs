//! Replays `contract/vectors/local_images_uri.json.gz`: `file_uri_to_path` and the text of a path
//! on two platforms.
//!
//! The recorder ran on a POSIX host. For `nt` it ran the same function with `os.name` set to
//! `nt` and `PureWindowsPath` in place of `Path`, so the table says what a Windows build must
//! print. These tests run on every host, because the Rust functions take the platform as an
//! argument.

mod local_images_support;

use ai_intervention_agent::config::paths::Platform;
use ai_intervention_agent::mcp::local_images::paths::{file_uri_text, path_text};
use aiia_contract::vectors::{self, Replay};
use local_images_support::{set, text};
use serde_json::{Value, json};

fn platform(case: &Value) -> Platform {
    match text(case, "platform") {
        "posix" => Platform::Linux,
        "nt" => Platform::Windows,
        other => panic!("unknown platform {other}"),
    }
}

#[test]
fn file_uris_match_python_on_both_platforms() {
    let data = vectors::load("local_images_uri").expect("load vectors");
    let mut replay = Replay::new();
    for case in set(&data, "file_uri") {
        let got = file_uri_text(text(case, "uri"), platform(case));
        replay.check("file_uri_to_path", case, &json!(got), &case["out"]);
    }
    replay.finish("local_images_uri file_uri");
}

#[test]
fn the_text_of_a_path_matches_python_on_both_platforms() {
    let data = vectors::load("local_images_uri").expect("load vectors");
    let mut replay = Replay::new();
    for case in set(&data, "path_text") {
        let got = path_text(text(case, "text"), platform(case));
        replay.check("str(Path(text))", case, &json!(got), &case["out"]);
    }
    replay.finish("local_images_uri path_text");
}

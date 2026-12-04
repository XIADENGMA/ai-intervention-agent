//! Replays `contract/vectors/local_images_scan.json.gz`: what the scanner of `local_images.py`
//! finds in a prompt, and the text that it builds from a tag, a reference or a destination.
//!
//! Python counts code points, and so do the positions in the vectors. The Rust scanner works on
//! `char`s, so a position means the same thing in both.

mod local_images_support;

use ai_intervention_agent::mcp::local_images::Reason;
#[cfg(unix)]
use ai_intervention_agent::mcp::local_images::paths::local_spellings;
use ai_intervention_agent::mcp::local_images::paths::spellings;
use ai_intervention_agent::mcp::local_images::scan::{
    Ref, code_ranges, find_refs, html_attribute, markdown_image, placeholder,
};
use aiia_contract::vectors::{self, Replay};
use local_images_support::{chars, row, set, text};
use serde_json::{Value, json};

#[test]
fn code_ranges_match_python() {
    let data = vectors::load("local_images_scan").expect("load vectors");
    let mut replay = Replay::new();
    for case in set(&data, "code_ranges") {
        let got: Vec<Value> = code_ranges(&chars(text(case, "text")))
            .into_iter()
            .map(|(start, end)| json!([start, end]))
            .collect();
        replay.check(
            "code_ranges",
            &case["text"],
            &Value::Array(got),
            &case["out"],
        );
    }
    replay.finish("local_images_scan code_ranges");
}

#[test]
fn references_match_python() {
    let data = vectors::load("local_images_scan").expect("load vectors");
    let mut replay = Replay::new();
    for case in set(&data, "find_refs") {
        let got: Vec<Value> = find_refs(text(case, "prompt")).iter().map(row).collect();
        replay.check(
            "find_refs",
            &case["prompt"],
            &Value::Array(got),
            &case["out"],
        );
    }
    replay.finish("local_images_scan find_refs");
}

#[test]
fn attributes_of_a_tag_match_python() {
    let data = vectors::load("local_images_scan").expect("load vectors");
    let mut replay = Replay::new();
    for case in set(&data, "html_attribute") {
        let got = html_attribute(&chars(text(case, "tag")), text(case, "wanted"));
        replay.check("html_attribute", case, &json!(got), &case["out"]);
    }
    replay.finish("local_images_scan html_attribute");
}

#[test]
fn the_image_that_stands_for_a_tag_matches_python() {
    let data = vectors::load("local_images_scan").expect("load vectors");
    let mut replay = Replay::new();
    for case in set(&data, "markdown_image") {
        let got = markdown_image(&chars(text(case, "tag")), text(case, "url"));
        replay.check("markdown_image", case, &json!(got), &case["out"]);
    }
    replay.finish("local_images_scan markdown_image");
}

fn reason_named(name: &str) -> Reason {
    match name {
        "OUTSIDE" => Reason::Outside,
        "NOT_FOUND" => Reason::NotFound,
        "NOT_IMAGE" => Reason::NotImage,
        "TOO_LARGE" => Reason::TooLarge,
        "TOO_MANY" => Reason::TooMany,
        "UNREADABLE" => Reason::Unreadable,
        other => panic!("unknown reason {other}"),
    }
}

#[test]
fn placeholders_match_python() {
    let data = vectors::load("local_images_scan").expect("load vectors");
    let mut replay = Replay::new();
    for case in set(&data, "placeholder") {
        let reference = Ref {
            full_start: 0,
            full_end: 0,
            dest_start: 0,
            dest_end: 0,
            dest: text(case, "dest").to_owned(),
            markdown: case["markdown"].as_bool().expect("markdown"),
        };
        let got = placeholder(&reference, reason_named(text(case, "reason")));
        replay.check("placeholder", case, &json!(got), &case["out"]);
    }
    replay.finish("local_images_scan placeholder");
}

#[test]
fn spellings_of_a_destination_match_python() {
    let data = vectors::load("local_images_scan").expect("load vectors");
    let mut replay = Replay::new();
    for case in set(&data, "spellings") {
        let got = spellings(text(case, "text"));
        replay.check("spellings", &case["text"], &json!(got), &case["out"]);
    }
    replay.finish("local_images_scan spellings");
}

/// The vectors were recorded on a POSIX host, where a `file:` URI becomes a POSIX path.
#[cfg(unix)]
#[test]
fn local_spellings_match_python() {
    let data = vectors::load("local_images_scan").expect("load vectors");
    let mut replay = Replay::new();
    for case in set(&data, "local_spellings") {
        let got = local_spellings(text(case, "dest"));
        replay.check("local_spellings", &case["dest"], &json!(got), &case["out"]);
    }
    replay.finish("local_images_scan local_spellings");
}

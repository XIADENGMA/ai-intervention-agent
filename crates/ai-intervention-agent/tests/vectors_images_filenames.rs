//! Replays `contract/vectors/images_filenames.json.gz`, recorded by
//! `tools/golden/vectors/images_filenames.py` from `tests/test_filename_with_dots_is_not_a_path_r880.py`.
//!
//! A name with `..` inside it is no path, because only `/` and `\` leave a folder. Four places read
//! a name: the validator, the upload helper, the page rules and the submit route. The first three
//! are replayed here against the recorded answers of the Python baseline and of the page script
//! (`validation-utils.js`, the plain file and the minified one, which agree). The submit route is in
//! the scenario `images_filename_dots`.
//!
//! The vector holds the 22 names of the Python test and 2810 more, built from a small alphabet of
//! dots, separators, spaces and NUL. Besides the replay, each test states the assertions of the
//! Python tests that it locks, over the 22 names, so that the rule reads from the test as it did
//! from the Python file.
//!
//! The page and the validator agree on the 22 names, as `test_the_page_and_the_validator_agree`
//! says. They do not agree on every name: the page does not read `U+0085` as white space, and the
//! validator does. The recorded answers show it.

mod uploads_support;

use ai_intervention_agent::web::uploads::extract::extract_uploaded_images_with;
use ai_intervention_agent::web::uploads::form::{FilePart, MultiDict};
use ai_intervention_agent::web::uploads::limits::UploadCaps;
use ai_intervention_agent::web::uploads::validator::FileValidator;
use aiia_contract::vectors::{self, Replay};
use aiia_ui_core::image_rules::{self, FileMeta, Issue};
use serde_json::{Value, json};
use uploads_support::{bytes_of, cases};

fn data() -> Value {
    vectors::load("images_filenames").expect("load vectors")
}

fn text<'a>(data: &'a Value, key: &str) -> &'a str {
    data["texts"][key].as_str().expect("a text")
}

fn names_of(data: &Value, group: &str) -> Vec<String> {
    data["literal"][group]
        .as_array()
        .expect("a group")
        .iter()
        .map(|name| name.as_str().expect("a name").to_owned())
        .collect()
}

/// `[valid, errors, warnings]` of the validator for the PNG of the test.
fn verdict(png: &[u8], name: &str) -> (bool, Vec<String>, Vec<String>) {
    let result = FileValidator::default().validate_file(Some(png), name, None);
    (result.valid, result.errors, result.warnings)
}

/// The names of the images that the helper takes for one file called `name`.
fn kept(png: &[u8], name: &str) -> Vec<String> {
    let part = FilePart::new(
        name.to_owned(),
        Some("image/png".to_owned()),
        png.len() as u64,
        Some(png.to_vec()),
    );
    let files = MultiDict::from_pairs([(Some("image_0".to_owned()), part)]);
    extract_uploaded_images_with(&files, false, UploadCaps::WEB_UI, &mut String::new)
        .expect("a field with a name")
        .into_iter()
        .map(|image| image.filename)
        .collect()
}

/// The text of an issue when the translator of the page hands back the key.
fn keys(issues: &[Issue]) -> Vec<String> {
    issues
        .iter()
        .map(|issue| issue.text(&mut |key, _| key.to_owned()))
        .collect()
}

fn page_filename(name: &str) -> Vec<String> {
    keys(&image_rules::validate_filename(name))
}

fn page_image(name: &str) -> Value {
    let file = FileMeta::new(name, "image/png", 5000.0);
    let issues = image_rules::validate_image_file(Some(&file));
    json!({"valid": issues.is_empty(), "errors": keys(&issues)})
}

// --- the validator

#[test]
fn the_validator_gives_the_verdict_of_python_for_every_name() {
    let data = data();
    let png = bytes_of(&data["png"]);
    let mut replay = Replay::new();
    for row in cases(&data, "names") {
        let (valid, errors, warnings) = verdict(&png, row["name"].as_str().expect("name"));
        replay.check(
            "validate_file",
            &row["name"],
            &json!([valid, errors, warnings]),
            &row["validator"],
        );
    }
    replay.finish("images_filenames validator");
}

#[test]
fn the_validator_keeps_the_rules_of_the_dots_tests() {
    let data = data();
    let png = bytes_of(&data["png"]);
    let illegal = text(&data, "illegal_character");
    let only_dots = text(&data, "only_dots");

    // test_dots_inside_a_name_are_not_a_reason_to_refuse_it
    for name in names_of(&data, "dots_inside") {
        let (valid, errors, _) = verdict(&png, &name);
        assert!(errors.is_empty(), "{name:?}: {errors:?}");
        assert!(valid, "{name:?}");
    }
    // test_a_name_of_nothing_but_dots_is_refused_and_says_so
    for name in names_of(&data, "only_dots") {
        let (valid, errors, _) = verdict(&png, &name);
        assert!(!valid, "{name:?}");
        assert!(
            errors.iter().any(|e| e == only_dots),
            "{name:?}: {errors:?}"
        );
    }
    // test_a_long_run_of_dots_is_not_called_an_illegal_character
    for name in ["...", "...."] {
        let (_, errors, _) = verdict(&png, name);
        assert!(!errors.iter().any(|e| e == illegal), "{name:?}: {errors:?}");
    }
    // test_a_separator_is_refused_as_an_illegal_character
    for name in names_of(&data, "separators") {
        let (valid, errors, _) = verdict(&png, &name);
        assert!(!valid, "{name:?}");
        assert!(errors.iter().any(|e| e == illegal), "{name:?}: {errors:?}");
    }
    // test_a_forward_slash_alone_is_enough, test_a_backslash_alone_is_enough
    for name in ["a/b.png", "a\\b.png"] {
        assert_eq!(verdict(&png, name).1, [illegal], "{name:?}");
    }
    // test_a_name_that_starts_with_dots_is_still_called_hidden
    let hidden = "隐藏文件";
    assert!(verdict(&png, "..png").2.iter().any(|w| w == hidden));
    assert!(!verdict(&png, "a..b.png").2.iter().any(|w| w == hidden));
    // test_a_nul_byte_is_still_refused
    let (valid, errors, _) = verdict(&png, "a..b\0.png");
    assert!(!valid);
    assert!(errors.iter().any(|e| e.contains("NUL")), "{errors:?}");
    // test_an_accepted_name_carries_no_warning
    assert!(verdict(&png, "a..b.png").2.is_empty());
}

// --- the upload helper

#[test]
fn the_helper_keeps_or_drops_every_name_as_python_does() {
    let data = data();
    let png = bytes_of(&data["png"]);
    let mut replay = Replay::new();
    for row in cases(&data, "names") {
        let got = kept(&png, row["name"].as_str().expect("name"));
        replay.check(
            "extract_uploaded_images",
            &row["name"],
            &json!(got),
            &row["helper"],
        );
    }
    replay.finish("images_filenames helper");
}

#[test]
fn the_helper_keeps_the_rules_of_the_dots_tests() {
    let data = data();
    let png = bytes_of(&data["png"]);
    // test_a_name_with_dots_in_it_is_kept_as_it_is
    assert_eq!(kept(&png, "a..b.png"), ["a..b.png"]);
    // test_a_path_or_a_name_of_dots_is_dropped
    let mut dropped = names_of(&data, "separators");
    dropped.extend(["...".to_owned(), ".. ".to_owned()]);
    for name in dropped {
        assert!(kept(&png, &name).is_empty(), "{name:?}");
    }
}

// --- the page rules

#[test]
fn the_page_rules_give_the_answers_of_the_page_script_for_every_name() {
    let data = data();
    let mut replay = Replay::new();
    for row in cases(&data, "names") {
        let name = row["name"].as_str().expect("name");
        replay.check(
            "validateFilename",
            &row["name"],
            &json!(page_filename(name)),
            &row["page"]["filename"],
        );
        replay.check(
            "validateImageFile",
            &row["name"],
            &page_image(name),
            &row["page"]["image"],
        );
    }
    replay.finish("images_filenames page");
}

#[test]
fn the_page_rules_keep_the_rules_of_the_dots_tests() {
    let data = data();
    let traversal = text(&data, "page_traversal");

    // test_dots_inside_a_name_are_not_a_reason_to_refuse_it, test_an_image_with_such_a_name_is_accepted
    for name in names_of(&data, "dots_inside") {
        assert!(page_filename(&name).is_empty(), "{name:?}");
        assert_eq!(
            page_image(&name),
            json!({"valid": true, "errors": []}),
            "{name:?}"
        );
    }
    // test_a_name_of_nothing_but_dots_is_refused, test_a_separator_is_refused_as_path_traversal,
    // test_an_image_with_such_a_name_is_refused
    for group in ["only_dots", "separators"] {
        for name in names_of(&data, group) {
            assert!(
                page_filename(&name).iter().any(|e| e == traversal),
                "{name:?}"
            );
            assert_eq!(page_image(&name)["valid"], json!(false), "{name:?}");
        }
    }
}

#[test]
fn the_page_and_the_validator_agree_on_the_names_of_the_test() {
    let data = data();
    let png = bytes_of(&data["png"]);
    let mut count = 0;
    for group in ["dots_inside", "only_dots", "separators"] {
        for name in names_of(&data, group) {
            assert_eq!(
                page_filename(&name).is_empty(),
                verdict(&png, &name).0,
                "{name:?}"
            );
            count += 1;
        }
    }
    assert_eq!(count, 22);
}

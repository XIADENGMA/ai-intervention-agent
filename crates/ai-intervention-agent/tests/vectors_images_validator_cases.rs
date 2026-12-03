//! Replays `contract/vectors/images_validator_cases.json`, recorded by
//! `tools/golden/vectors/images_validator_cases.py` from the inputs of `tests/test_file_validator.py`.
//!
//! Each case of the vector names the Python test it locks, as `Class.test_name`. A replay compares
//! the whole answer, so it is stricter than the assertions of the Python tests. The sets
//! `characters` and `lengths` go beyond the test file: they pin the characters that warn and the
//! limit of 255 characters, which the file checks only with a name of 304. Two tests of that
//! file have no case: `TestValidateFileException.test_internal_exception_returns_error` and
//! `TestAdditionalCheckException.test_additional_check_raises`. They check the catch-all of the
//! Python method, which the Rust validator does not have.

mod uploads_support;

use std::collections::BTreeSet;

use ai_intervention_agent::web::uploads::validator::{
    FileValidationResult, FileValidator, is_safe_image_file, validate_uploaded_file,
};
use aiia_contract::vectors::{self, Replay};
use serde_json::{Value, json};
use uploads_support::{bytes_of, cases};

const PNG_MAGIC: &[u8] = b"\x89PNG\r\n\x1a\n";

fn result_json(result: &FileValidationResult) -> Value {
    json!({
        "valid": result.valid,
        "file_type": result.file_type,
        "mime_type": result.mime_type,
        "extension": result.extension,
        "size": result.size,
        "warnings": result.warnings,
        "errors": result.errors,
    })
}

fn data() -> Value {
    vectors::load("images_validator_cases").expect("load vectors")
}

#[test]
fn every_case_of_the_validator_test_file_gets_the_python_answer() {
    let data = data();
    let mut replay = Replay::new();
    for case in cases(&data, "cases") {
        let bytes = (!case["data"].is_null()).then(|| bytes_of(&case["data"]));
        let name = case["filename"].as_str().expect("filename");
        let mime = case["mime"].as_str();
        let result = match case["max_file_size"].as_i64() {
            None => FileValidator::default().validate_file(bytes.as_deref(), name, mime),
            Some(limit) => FileValidator::new(limit)
                .expect("a positive limit")
                .validate_file(bytes.as_deref(), name, mime),
        };
        replay.check(
            "validate_file",
            &json!({"test": case["test"], "filename": name}),
            &result_json(&result),
            &case["out"],
        );
    }
    replay.finish("images_validator_cases cases");
}

#[test]
fn the_convenience_functions_agree_with_the_python_ones() {
    let data = data();
    let mut replay = Replay::new();
    for case in cases(&data, "convenience") {
        let bytes = bytes_of(&case["data"]);
        let name = case["filename"].as_str().expect("filename");
        replay.check(
            "validate_uploaded_file",
            &case["test"],
            &result_json(&validate_uploaded_file(Some(&bytes), name, None)),
            &case["out"],
        );
        replay.check(
            "is_safe_image_file",
            &case["test"],
            &json!(is_safe_image_file(&bytes, name)),
            &case["safe"],
        );
    }
    replay.finish("images_validator_cases convenience");
}

#[test]
fn a_size_that_is_not_positive_is_refused_with_the_python_message() {
    let data = data();
    let mut replay = Replay::new();
    for case in cases(&data, "construct") {
        let got = match FileValidator::new(case["size"].as_i64().expect("size")) {
            Ok(_) => Value::Null,
            Err(error) => json!(error.to_string()),
        };
        replay.check("FileValidator", &case["test"], &got, &case["error"]);
    }
    replay.finish("images_validator_cases construct");
}

#[test]
fn the_characters_that_warn_are_the_seven_of_python_and_not_nul() {
    let data = data();
    let mut body = PNG_MAGIC.to_vec();
    body.resize(PNG_MAGIC.len() + 100, 0);
    let mut replay = Replay::new();
    let mut warned = BTreeSet::new();
    for case in cases(&data, "characters") {
        let name = case["name"].as_str().expect("name");
        let result = validate_uploaded_file(Some(&body), name, None);
        replay.check(
            "validate_uploaded_file",
            &case["name"],
            &result_json(&result),
            &case["out"],
        );
        if result.warnings.iter().any(|w| w == "文件名包含特殊字符") {
            warned.extend(name.chars().filter(|c| !c.is_alphanumeric() && *c != '.'));
        }
    }
    replay.finish("images_validator_cases characters");

    let table: BTreeSet<char> = data["tables"]["dangerous_chars"]
        .as_array()
        .expect("the table")
        .iter()
        .map(|c| c.as_str().and_then(|s| s.chars().next()).expect("a char"))
        .collect();
    assert_eq!(warned, table, "the characters that make the warning");
    assert!(!table.contains(&'\0'), "NUL is an error, not a warning");
}

#[test]
fn a_name_is_too_long_from_256_characters_and_the_count_is_of_characters_not_bytes() {
    let data = data();
    let mut body = PNG_MAGIC.to_vec();
    body.resize(PNG_MAGIC.len() + 100, 0);
    let mut replay = Replay::new();
    for case in cases(&data, "lengths") {
        let name = case["name"].as_str().expect("name");
        let chars = case["chars"].as_u64().expect("chars");
        assert_eq!(name.chars().count() as u64, chars, "the length of the case");
        let result = validate_uploaded_file(Some(&body), name, None);
        replay.check(
            "validate_uploaded_file",
            &json!({"chars": chars, "bytes": name.len()}),
            &result_json(&result),
            &case["out"],
        );
        assert_eq!(
            result.errors.iter().any(|e| e == "文件名过长"),
            chars > 255,
            "{chars} characters, {} bytes",
            name.len()
        );
    }
    replay.finish("images_validator_cases lengths");
}

//! Replays `contract/vectors/uploads_validator.json`, recorded from `file_validator.py`.

mod uploads_support;

use ai_intervention_agent::web::uploads::validator::{
    DANGEROUS_EXTENSIONS, DEFAULT_MAX_FILE_SIZE, FileValidationResult, FileValidator,
    IMAGE_MAGIC_NUMBERS, MALICIOUS_PATTERNS, is_safe_image_file, validate_uploaded_file,
};
use aiia_contract::vectors::{self, Replay};
use base64::Engine as _;
use base64::engine::general_purpose::STANDARD;
use serde_json::{Value, json};
use uploads_support::{bytes_of, cases};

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

fn replay_set(data: &Value, set: &str, replay: &mut Replay) {
    for case in cases(data, set) {
        let bytes = (!case["data"].is_null()).then(|| bytes_of(&case["data"]));
        let name = case["filename"].as_str().expect("filename");
        let mime = case["mime"].as_str();
        let result = match case["max_file_size"].as_i64() {
            None => validate_uploaded_file(bytes.as_deref(), name, mime),
            Some(limit) => FileValidator::new(limit)
                .expect("a positive limit")
                .validate_file(bytes.as_deref(), name, mime),
        };
        let input = json!({
            "note": case["note"],
            "filename": case["filename"],
            "mime": case["mime"],
            "max_file_size": case["max_file_size"],
        });
        replay.check(set, &input, &result_json(&result), &case["out"]);
    }
}

#[test]
fn generated_and_damaged_images_get_the_verdict_python_gave() {
    let data = vectors::load("uploads_validator").expect("load vectors");
    let mut replay = Replay::new();
    for set in ["files", "bombs", "limits"] {
        replay_set(&data, set, &mut replay);
    }
    replay.finish("uploads_validator files");
}

#[test]
fn the_content_scan_finds_what_python_found_in_every_window() {
    let data = vectors::load("uploads_validator").expect("load vectors");
    let mut replay = Replay::new();
    replay_set(&data, "scan", &mut replay);
    replay.finish("uploads_validator scan");
}

#[test]
fn is_safe_image_file_agrees_with_the_verdict() {
    let data = vectors::load("uploads_validator").expect("load vectors");
    let mut replay = Replay::new();
    for case in cases(&data, "safe") {
        let bytes = STANDARD
            .decode(case["data"].as_str().expect("data"))
            .expect("base64");
        let got = is_safe_image_file(&bytes, case["filename"].as_str().expect("filename"));
        replay.check(
            "is_safe_image_file",
            &case["note"],
            &json!(got),
            &case["out"],
        );
    }
    replay.finish("uploads_validator safe");
}

#[test]
fn a_limit_that_is_not_positive_is_refused_with_the_python_message() {
    let data = vectors::load("uploads_validator").expect("load vectors");
    let mut replay = Replay::new();
    for case in cases(&data, "construct") {
        let got = match FileValidator::new(case["value"].as_i64().expect("value")) {
            Ok(validator) => json!({ "max_file_size": validator.max_file_size() }),
            Err(error) => json!({ "error": error.to_string() }),
        };
        replay.check("FileValidator", &case["value"], &got, &case["out"]);
    }
    replay.finish("uploads_validator construct");
}

#[test]
fn the_tables_are_those_of_python() {
    let data = vectors::load("uploads_validator").expect("load vectors");
    let tables = &data["tables"];
    let magic: Vec<Value> = IMAGE_MAGIC_NUMBERS
        .iter()
        .map(|entry| {
            json!({
                "magic": STANDARD.encode(entry.magic),
                "extension": entry.extension,
                "mime_type": entry.mime_type,
                "description": entry.description,
                "checked": entry.has_additional_check(),
            })
        })
        .collect();
    assert_eq!(json!(magic), tables["magic"]);
    let mut dangerous = DANGEROUS_EXTENSIONS.to_vec();
    dangerous.sort_unstable();
    assert_eq!(json!(dangerous), tables["dangerous"]);
    assert_eq!(json!(MALICIOUS_PATTERNS), tables["patterns"]);
    assert_eq!(
        json!(DEFAULT_MAX_FILE_SIZE),
        tables["default_max_file_size"]
    );
    assert_eq!(
        FileValidator::default().max_file_size(),
        DEFAULT_MAX_FILE_SIZE
    );
}

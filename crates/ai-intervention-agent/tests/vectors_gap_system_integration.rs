//! Replays `contract/vectors/gap_system_integration.json`: the fixed values that
//! `tests/test_integration.py` hands to three functions that need no server.
//!
//! - `test_parse_dict_response`, `test_parse_response_with_images`: the two answers.
//! - `test_validate_normal_input`, `test_validate_empty_input`: a message with no options.
//! - `test_file_validator_with_real_file`, and the file of each of `test_submit_png_image`,
//!   `test_submit_jpeg_image` and `test_submit_webp_image`: the verdict on the bytes.
//!
//! The Python tests only check the type of the result. Here the whole result is compared, so a
//! change in any block, text or verdict shows.

use ai_intervention_agent::config::prompt_switching::normalize_suffix_presets;
use ai_intervention_agent::mcp::options::validate_input_with_defaults;
use ai_intervention_agent::mcp::response::{
    ContentBlock, SuffixSettings, parse_structured_response,
};
use ai_intervention_agent::web::uploads::validator::validate_uploaded_file;
use aiia_contract::vectors::{self, Replay};
use base64::Engine as _;
use base64::engine::general_purpose::STANDARD;
use serde_json::json;

#[test]
fn the_two_answers_of_the_test_become_the_blocks_python_made() {
    let data = vectors::load("gap_system_integration").expect("load vectors");
    let mut replay = Replay::new();
    for case in data["answers"].as_array().expect("answers") {
        let suffix = &case["suffix"];
        let settings = SuffixSettings {
            default: suffix["prompt_suffix"].as_str().expect("suffix").to_owned(),
            presets: normalize_suffix_presets(&suffix["presets"]),
        };
        let got = match parse_structured_response(&case["answer"], &settings, None, None) {
            Ok(blocks) => {
                json!({"ok": blocks.iter().map(ContentBlock::to_value).collect::<Vec<_>>()})
            }
            Err(error) => json!({"error": error.message, "type": error.kind}),
        };
        replay.check("answer", &case["answer"], &got, &case["out"]);
    }
    replay.finish("gap_system_integration answers");
}

#[test]
fn a_normal_and_an_empty_message_are_cleaned_as_python_cleaned_them() {
    let data = vectors::load("gap_system_integration").expect("load vectors");
    let mut replay = Replay::new();
    for case in data["inputs"].as_array().expect("inputs") {
        let options = case["options"].as_array().map(Vec::as_slice);
        let got = match validate_input_with_defaults(&case["prompt"], options) {
            // `validate_input` of Python is this call without the defaults.
            Ok(cleaned) => json!({"ok": [cleaned.message, cleaned.options]}),
            Err(error) => json!({"error": error.to_string()}),
        };
        replay.check("input", &case["prompt"], &got, &case["out"]);
    }
    replay.finish("gap_system_integration inputs");
}

#[test]
fn the_smallest_files_of_the_tests_get_the_verdict_python_gave() {
    let data = vectors::load("gap_system_integration").expect("load vectors");
    let mut replay = Replay::new();
    for case in data["files"].as_array().expect("files") {
        let bytes = STANDARD
            .decode(case["data"].as_str().expect("data"))
            .expect("base64");
        let name = case["filename"].as_str().expect("filename");
        let result = validate_uploaded_file(Some(&bytes), name, case["mime"].as_str());
        let got = json!({
            "valid": result.valid,
            "file_type": result.file_type,
            "mime_type": result.mime_type,
            "extension": result.extension,
            "size": result.size,
            "warnings": result.warnings,
            "errors": result.errors,
        });
        replay.check("file", &json!([case["note"], name]), &got, &case["out"]);
    }
    replay.finish("gap_system_integration files");
}

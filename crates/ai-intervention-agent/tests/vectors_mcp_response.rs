//! Replays `contract/vectors/mcp_response.json.gz`: file sizes, image types, one image, the
//! option list and the whole answer of the Web UI.

use ai_intervention_agent::config::prompt_switching::normalize_suffix_presets;
use ai_intervention_agent::mcp::response::{
    ContentBlock, PyException, SuffixSettings, format_file_size, guess_mime_type_from_data,
    options_one_per_line, parse_structured_response, process_image,
};
use aiia_contract::vectors::{self, Replay};
use serde_json::{Value, json};

fn outcome<T>(result: Result<T, PyException>, ok: impl FnOnce(T) -> Value) -> Value {
    match result {
        Ok(value) => json!({"ok": ok(value)}),
        Err(error) => json!({"error": error.message, "type": error.kind}),
    }
}

#[test]
fn file_sizes_match_python() {
    let data = vectors::load("mcp_response").expect("load vectors");
    let mut replay = Replay::new();
    for case in data["sizes"].as_array().expect("sizes") {
        let got = outcome(format_file_size(&case["in"]), Value::String);
        replay.check("size", &case["in"], &got, &case["out"]);
    }
    replay.finish("mcp_response sizes");
}

#[test]
fn image_types_match_python() {
    let data = vectors::load("mcp_response").expect("load vectors");
    let mut replay = Replay::new();
    for case in data["mimes"].as_array().expect("mimes") {
        let text = case["in"].as_str().expect("text");
        let got = guess_mime_type_from_data(text).map_or(Value::Null, |mime| json!(mime));
        replay.check("mime", &case["in"], &got, &case["out"]);
    }
    replay.finish("mcp_response mimes");
}

#[test]
fn single_images_match_python() {
    let data = vectors::load("mcp_response").expect("load vectors");
    let mut replay = Replay::new();
    for case in data["images"].as_array().expect("images") {
        let index = case["index"].as_u64().unwrap_or(0) as usize;
        let got = match case["in"].as_object() {
            Some(image) => outcome(process_image(image, index), |(block, text)| {
                json!([block.map(|b| b.to_value()), text])
            }),
            None => Value::Null,
        };
        replay.check("image", &case["in"], &got, &case["out"]);
    }
    replay.finish("mcp_response images");
}

#[test]
fn option_lists_match_python() {
    let data = vectors::load("mcp_response").expect("load vectors");
    let mut replay = Replay::new();
    for case in data["options"].as_array().expect("options") {
        let options: Vec<String> = case["in"]
            .as_array()
            .expect("list")
            .iter()
            .map(|item| item.as_str().expect("string").to_string())
            .collect();
        replay.check(
            "options",
            &case["in"],
            &json!(options_one_per_line(&options)),
            &case["out"],
        );
    }
    replay.finish("mcp_response options");
}

#[test]
fn whole_answers_match_python() {
    let data = vectors::load("mcp_response").expect("load vectors");
    let mut replay = Replay::new();
    for case in data["parsed"].as_array().expect("parsed") {
        let suffix = &case["suffix"];
        let settings = SuffixSettings {
            default: suffix["prompt_suffix"]
                .as_str()
                .expect("suffix")
                .to_string(),
            presets: normalize_suffix_presets(&suffix["presets"]),
        };
        let got = outcome(
            parse_structured_response(
                &case["answer"],
                &settings,
                case["loop_phase"].as_str(),
                case["header_label"].as_str(),
            ),
            |blocks| Value::Array(blocks.iter().map(ContentBlock::to_value).collect()),
        );
        replay.check(
            "answer",
            &json!([
                case["answer"],
                case["loop_phase"],
                case["header_label"],
                suffix
            ]),
            &got,
            &case["out"],
        );
    }
    replay.finish("mcp_response answers");
}

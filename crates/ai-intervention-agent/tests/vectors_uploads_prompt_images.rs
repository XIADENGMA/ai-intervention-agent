//! Replays `contract/vectors/uploads_prompt_images.json.gz`, recorded from `parse_prompt_images`
//! and `sniff_image_mime` of `local_images.py` on Python 3.13.
//!
//! A case of `parse` is a JSON value, the limits, and what Python returned: `null` for an entry
//! that was refused and the type, size and SHA-256 of an image for one that was taken. A long text
//! is a descriptor, which the recorder and this test expand before they call.

mod uploads_support;

use ai_intervention_agent::web::uploads::prompt_images::{
    MAX_IMAGE_BYTES, MAX_IMAGES, MAX_TOTAL_BYTES, PromptLimits, parse_prompt_images,
    parse_prompt_images_with, sniff_image_mime,
};
use aiia_contract::vectors::{self, Replay};
use aiia_types::PromptImage;
use base64::Engine as _;
use base64::engine::general_purpose::STANDARD;
use serde_json::{Map, Value, json};
use sha2::{Digest, Sha256};
use uploads_support::{bytes_of, cases};

/// Replaces the descriptors of a case by the texts that they stand for.
fn expand(value: &Value) -> Value {
    match value {
        Value::Object(map) if map.len() == 1 && map.contains_key("$bytes") => {
            json!(STANDARD.encode(bytes_of(&map["$bytes"])))
        }
        Value::Object(map) if map.len() == 1 && map.contains_key("$repeat") => {
            let spec = &map["$repeat"];
            let text = spec[0].as_str().expect("the text to repeat");
            let count = usize::try_from(spec[1].as_u64().expect("a count")).expect("a count");
            json!(text.repeat(count))
        }
        Value::Object(map) => Value::Object(
            map.iter()
                .map(|(key, item)| (key.clone(), expand(item)))
                .collect::<Map<String, Value>>(),
        ),
        Value::Array(items) => Value::Array(items.iter().map(expand).collect()),
        other => other.clone(),
    }
}

fn limits_of(case: &Value) -> PromptLimits {
    let limits = &case["limits"];
    let number = |key: &str| {
        limits[key]
            .as_u64()
            .unwrap_or_else(|| panic!("limit {key}"))
    };
    PromptLimits {
        max_images: usize::try_from(number("max_images")).expect("a count"),
        max_image_bytes: number("max_image_bytes"),
        max_total_bytes: number("max_total_bytes"),
    }
}

fn result_json(images: &[Option<PromptImage>]) -> Value {
    Value::Array(
        images
            .iter()
            .map(|image| match image {
                None => Value::Null,
                Some(image) => json!({
                    "mime_type": image.mime_type,
                    "size": image.data.len(),
                    "sha256": Sha256::digest(&image.data)
                        .iter()
                        .map(|byte| format!("{byte:02x}"))
                        .collect::<String>(),
                }),
            })
            .collect(),
    )
}

#[test]
fn entries_are_taken_as_python_takes_them() {
    let data = vectors::load("uploads_prompt_images").expect("load vectors");
    let mut replay = Replay::new();
    let mut under_the_limits_of_a_task = 0;
    for case in cases(&data, "parse") {
        let raw = expand(&case["raw"]);
        let note = case["note"].to_string();
        let limits = limits_of(case);
        replay.check(
            &note,
            &case["raw"],
            &result_json(&parse_prompt_images_with(&raw, limits)),
            &case["out"],
        );
        // The function that the routes call has the limits of a task.
        if limits == PromptLimits::TASK {
            under_the_limits_of_a_task += 1;
            replay.check(
                &note,
                &case["raw"],
                &result_json(&parse_prompt_images(&raw)),
                &case["out"],
            );
        }
    }
    assert!(
        under_the_limits_of_a_task > 1000,
        "{under_the_limits_of_a_task} cases under the limits of a task"
    );
    replay.finish("uploads_prompt_images parse");
}

#[test]
fn the_format_is_named_from_the_first_bytes_as_python_names_it() {
    let data = vectors::load("uploads_prompt_images").expect("load vectors");
    let mut replay = Replay::new();
    for case in cases(&data, "sniff") {
        replay.check(
            &case["note"].to_string(),
            &case["head"],
            &json!(sniff_image_mime(&bytes_of(&case["head"]))),
            &case["out"],
        );
    }
    replay.finish("uploads_prompt_images sniff");
}

#[test]
fn the_constants_are_those_of_python() {
    let data = vectors::load("uploads_prompt_images").expect("load vectors");
    let constants = &data["limits"];
    assert_eq!(json!(MAX_IMAGES), constants["MAX_IMAGES"]);
    assert_eq!(json!(MAX_IMAGE_BYTES), constants["MAX_IMAGE_BYTES"]);
    assert_eq!(json!(MAX_TOTAL_BYTES), constants["MAX_TOTAL_BYTES"]);
    let task = PromptLimits::TASK;
    assert_eq!(
        json!([task.max_images, task.max_image_bytes, task.max_total_bytes]),
        json!([
            constants["MAX_IMAGES"],
            constants["MAX_IMAGE_BYTES"],
            constants["MAX_TOTAL_BYTES"]
        ])
    );
}

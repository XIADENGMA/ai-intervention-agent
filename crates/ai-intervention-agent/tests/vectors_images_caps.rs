//! Replays `contract/vectors/images_caps.json`, recorded by `tools/golden/vectors/images_caps.py`
//! from the calls of `tests/test_upload_helpers_caps.py`.
//!
//! Each case of the vector names the Python test it locks. The files of a case are in the form
//! that the test used: the bytes of each file, in field order. The replay builds the files of the
//! form directly, so that it needs no body to parse. It compares what was taken, the events that
//! the reader logged, and the files that reached the validator. The last is how the replay sees
//! what the test saw with a spy on `validate_uploaded_file`: the validator logs one event for each
//! file it checks, with the name of the file.
//!
//! The limits are checked as the constants tests check them: against the recorded values of Python,
//! and against the relations that the Python tests assert. The page script keeps its own copy of the
//! count, so the test also compares it with the constant of the page crate.

use std::sync::{Arc, Mutex};

use ai_intervention_agent::web::body::MAX_CONTENT_LENGTH;
use ai_intervention_agent::web::uploads::extract::extract_uploaded_images_with;
use ai_intervention_agent::web::uploads::form::{FilePart, Files, MultiDict};
use ai_intervention_agent::web::uploads::limits::{
    MAX_FILE_SIZE_BYTES, MAX_IMAGES_PER_REQUEST, MAX_TOTAL_UPLOAD_BYTES, UploadCaps,
};
use ai_intervention_agent::web::uploads::validator::FileValidator;
use aiia_contract::vectors::{self, Replay};
use serde_json::{Value, json};
use tracing::field::{Field, Visit};
use tracing::{Event, Level, Subscriber};
use tracing_subscriber::Layer;
use tracing_subscriber::layer::{Context, SubscriberExt};

mod uploads_support;
use uploads_support::{bytes_of, cases};

const EXTRACT_TARGET: &str = "ai_intervention_agent::web::uploads::extract";
const VALIDATOR_TARGET: &str = "ai_intervention_agent::web::uploads::validator";

/// What the capture saw: the events of the reader that carry a `reason`, as `[level, reason,
/// number]`, and the file name of each event of the validator.
#[derive(Clone, Default)]
struct Seen(Arc<Mutex<(Vec<Value>, Vec<String>)>>);

struct Capture(Seen);

#[derive(Default)]
struct Fields {
    reason: Option<String>,
    filename: Option<String>,
    number: Option<u64>,
}

impl Visit for Fields {
    fn record_str(&mut self, field: &Field, value: &str) {
        match field.name() {
            "reason" => self.reason = Some(value.to_owned()),
            "filename" => self.filename = Some(value.to_owned()),
            _ => {}
        }
    }

    fn record_u64(&mut self, field: &Field, value: u64) {
        if matches!(field.name(), "count" | "read" | "size") {
            self.number = Some(value);
        }
    }

    fn record_debug(&mut self, _field: &Field, _value: &dyn std::fmt::Debug) {}
}

fn level_name(level: Level) -> &'static str {
    match level {
        Level::ERROR => "error",
        Level::WARN => "warning",
        Level::INFO => "info",
        _ => "debug",
    }
}

impl<S: Subscriber> Layer<S> for Capture {
    fn on_event(&self, event: &Event<'_>, _context: Context<'_, S>) {
        let mut fields = Fields::default();
        event.record(&mut fields);
        let mut seen = self.0.0.lock().expect("log lock");
        match event.metadata().target() {
            EXTRACT_TARGET => {
                if let Some(reason) = fields.reason {
                    seen.0.push(json!([
                        level_name(*event.metadata().level()),
                        reason,
                        fields.number
                    ]));
                }
            }
            VALIDATOR_TARGET => {
                if let Some(filename) = fields.filename {
                    seen.1.push(filename);
                }
            }
            _ => {}
        }
    }
}

fn caps_of(case: &Value) -> UploadCaps {
    let caps = &case["caps"];
    let number = |key: &str| caps[key].as_u64().unwrap_or_else(|| panic!("cap {key}"));
    UploadCaps {
        max_images: usize::try_from(number("max_images")).expect("a count"),
        max_total_bytes: number("max_total_bytes"),
        max_file_bytes: number("max_file_bytes"),
    }
}

fn files_of(case: &Value) -> Files {
    MultiDict::from_pairs(case["files"].as_array().expect("files").iter().map(|file| {
        let data = bytes_of(&file["data"]);
        let part = FilePart::new(
            file["filename"].as_str().expect("filename").to_owned(),
            file["content_type"].as_str().map(str::to_owned),
            data.len() as u64,
            Some(data),
        );
        (
            Some(file["field"].as_str().expect("field").to_owned()),
            part,
        )
    }))
}

#[test]
fn every_call_of_the_caps_test_file_gets_the_python_outcome() {
    let data = vectors::load("images_caps").expect("load vectors");
    let seen = Seen::default();
    let mut replay = Replay::new();
    for case in cases(&data, "cases") {
        let files = files_of(case);
        let taken = {
            let subscriber = tracing_subscriber::registry().with(Capture(seen.clone()));
            let _guard = tracing::subscriber::set_default(subscriber);
            extract_uploaded_images_with(&files, false, caps_of(case), &mut String::new)
        }
        .expect("every field has a name");
        let (logs, validated) = std::mem::take(&mut *seen.0.lock().expect("log lock"));
        let got = json!({
            "filenames": taken.iter().map(|image| image.filename.clone()).collect::<Vec<_>>(),
            "sizes": taken.iter().map(|image| image.size).collect::<Vec<_>>(),
            "validate_calls": validated,
            "logs": logs,
        });
        replay.check(
            &case["test"].to_string(),
            &json!({"caps": case["caps"], "files": case["files"].as_array().map(Vec::len)}),
            &got,
            &case["out"],
        );
    }
    replay.finish("images_caps cases");
}

#[test]
fn the_limits_are_those_of_python_and_keep_their_relations() {
    let data = vectors::load("images_caps").expect("load vectors");
    let constants = &data["constants"];
    assert_eq!(
        json!([
            MAX_IMAGES_PER_REQUEST,
            MAX_TOTAL_UPLOAD_BYTES,
            MAX_FILE_SIZE_BYTES
        ]),
        json!([
            constants["MAX_IMAGES_PER_REQUEST"],
            constants["MAX_TOTAL_UPLOAD_BYTES"],
            constants["MAX_FILE_SIZE_BYTES"]
        ])
    );
    assert_eq!(json!(MAX_CONTENT_LENGTH), constants["max_content_length"]);

    // The count agrees with the script of the page, read by the recorder, and with the page crate.
    assert_eq!(
        json!(MAX_IMAGES_PER_REQUEST),
        constants["client_max_image_count"]
    );
    assert_eq!(
        aiia_ui_core::image_rules::MAX_IMAGE_COUNT,
        MAX_IMAGES_PER_REQUEST
    );

    // The relations that the Python tests assert. Every operand is a constant, so the compiler
    // checks them and a limit that breaks one stops the build of this test.
    const {
        assert!(MAX_TOTAL_UPLOAD_BYTES >= MAX_IMAGES_PER_REQUEST as u64 * 10 * 1024 * 1024);
        assert!(MAX_TOTAL_UPLOAD_BYTES <= 500 * 1024 * 1024);
        assert!(MAX_FILE_SIZE_BYTES <= MAX_TOTAL_UPLOAD_BYTES);
        assert!(MAX_CONTENT_LENGTH > 0);
        assert!(MAX_CONTENT_LENGTH >= MAX_TOTAL_UPLOAD_BYTES);
        assert!(MAX_CONTENT_LENGTH <= MAX_TOTAL_UPLOAD_BYTES + 100 * 1024 * 1024);
    }
    assert_eq!(
        MAX_FILE_SIZE_BYTES,
        FileValidator::default().max_file_size(),
        "the two caps on one file must not drift apart"
    );
    assert_eq!(
        json!(FileValidator::default().max_file_size()),
        constants["validator_default"]
    );
    assert_eq!(UploadCaps::WEB_UI.max_images, MAX_IMAGES_PER_REQUEST);
}

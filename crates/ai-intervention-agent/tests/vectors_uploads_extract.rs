//! Replays `contract/vectors/uploads_extract.json.gz`, recorded from `extract_uploaded_images` and
//! `request_holds_an_answer` of the Web UI running on Flask 3.1 and Werkzeug 3.1.9.
//!
//! A case is a request and the limits of the image reader. The recorder reads the form, asks if the
//! request holds an answer, and takes the images out, as the submit routes do. Its `out` has the
//! text fields, the files per field name, the answer, the images and the events of the log. Or it
//! has the HTTP error that Werkzeug raised while it read the form.

mod uploads_forms;
mod uploads_support;

use std::collections::HashSet;
use std::sync::{Arc, Mutex};

use ai_intervention_agent::tasks::answer::{self, IMAGE_FIELD_PREFIX};
use ai_intervention_agent::web::body::{
    MAX_CONTENT_LENGTH, MAX_FORM_MEMORY_SIZE, MAX_FORM_PARTS, MAX_TOTAL_UPLOAD_BYTES,
};
use ai_intervention_agent::web::uploads::extract::{
    UploadedImage, extract_uploaded_images, extract_uploaded_images_with, posix_file_name,
};
use ai_intervention_agent::web::uploads::form::{FormConfig, NamelessField, ParsedForm, Retention};
use ai_intervention_agent::web::uploads::limits::{
    self, MAX_FILE_SIZE_BYTES, MAX_IMAGES_PER_REQUEST, UploadCaps, is_image_field,
};
use ai_intervention_agent::web::uploads::reader::parse_form;
use ai_intervention_agent::web::uploads::validator::DEFAULT_MAX_FILE_SIZE;
use aiia_contract::vectors::{self, Replay};
use serde_json::{Value, json};
use tracing::field::{Field, Visit};
use tracing::{Event, Level, Subscriber};
use tracing_subscriber::Layer;
use tracing_subscriber::layer::{Context, SubscriberExt};
use uploads_forms::{compact, error_json};
use uploads_support::{bytes_of, cases};

/// The module that logs for `extract_uploaded_images`. The validator logs under its own.
const LOG_TARGET: &str = "ai_intervention_agent::web::uploads::extract";

/// The events of the log that carry a `reason`, as `[level, reason, number]`.
#[derive(Clone, Default)]
struct Logs(Arc<Mutex<Vec<Value>>>);

struct Capture(Logs);

#[derive(Default)]
struct Fields {
    reason: Option<String>,
    number: Option<u64>,
}

impl Visit for Fields {
    fn record_str(&mut self, field: &Field, value: &str) {
        if field.name() == "reason" {
            self.reason = Some(value.to_owned());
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
        if event.metadata().target() != LOG_TARGET {
            return;
        }
        let mut fields = Fields::default();
        event.record(&mut fields);
        let Some(reason) = fields.reason else {
            return;
        };
        self.0.0.lock().expect("log lock").push(json!([
            level_name(*event.metadata().level()),
            reason,
            fields.number
        ]));
    }
}

impl Logs {
    /// Captures the events of this thread until the guard goes out of scope.
    fn capture(&self) -> tracing::subscriber::DefaultGuard {
        let subscriber = tracing_subscriber::registry().with(Capture(self.clone()));
        tracing::subscriber::set_default(subscriber)
    }

    fn take(&self) -> Vec<Value> {
        std::mem::take(&mut *self.0.lock().expect("log lock"))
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

/// An image in the shape of the recorder: its long base64 is a length and a hash.
fn image_json(image: &UploadedImage) -> Value {
    let mut value = image.to_json();
    value["data"] = compact(&image.data);
    value
}

fn exception() -> Value {
    json!({"exception": "AttributeError"})
}

/// The form of a case, or the JSON of the HTTP error that reading it raised.
fn parsed(case: &Value) -> Result<ParsedForm, Value> {
    let body = bytes_of(&case["body"]);
    parse_form(
        case["content_type"].as_str(),
        case["content_length"].as_u64(),
        &body,
        &FormConfig::WEB_UI,
    )
    .map(Option::unwrap_or_default)
    .map_err(error_json)
}

fn read(case: &Value, logs: &Logs) -> Value {
    let parsed = match parsed(case) {
        Ok(parsed) => parsed,
        Err(error) => return error,
    };
    let form: Vec<Value> = parsed
        .form
        .iter()
        .map(|(name, values)| {
            let values: Vec<Value> = values.iter().map(|value| compact(value)).collect();
            json!([name, values])
        })
        .collect();
    let files: Vec<Value> = parsed
        .files
        .iter()
        .map(|(name, parts)| json!([name, parts.len()]))
        .collect();
    let answer = parsed
        .holds_an_answer()
        .map_or_else(|_| exception(), |holds| json!(holds));

    let mut count: u128 = 0;
    let mut new_id = || {
        count += 1;
        format!("{count:032x}")
    };
    let images = {
        let _capture = logs.capture();
        extract_uploaded_images_with(
            &parsed.files,
            case["metadata"].as_bool().expect("metadata"),
            caps_of(case),
            &mut new_id,
        )
    };
    json!({
        "form": form,
        "files": files,
        "answer": answer,
        "images": images_json(images),
        "logs": logs.take(),
    })
}

fn images_json(taken: Result<Vec<UploadedImage>, NamelessField>) -> Value {
    taken.map_or_else(
        |_| exception(),
        |list| json!(list.iter().map(image_json).collect::<Vec<_>>()),
    )
}

/// Cuts the identifier of 32 characters off each `safe_filename` and returns the identifiers.
fn take_the_identifiers(images: &mut Value) -> Vec<String> {
    let mut identifiers = Vec::new();
    let Some(list) = images.as_array_mut() else {
        return identifiers;
    };
    for image in list {
        let Some(name) = image["safe_filename"].as_str().map(str::to_owned) else {
            continue;
        };
        let (Some(id), Some(extension)) = (name.get(..32), name.get(32..)) else {
            panic!("a safe filename has an identifier of 32 digits and an extension: {name}");
        };
        identifiers.push(id.to_owned());
        image["safe_filename"] = json!(extension);
    }
    identifiers
}

/// What `uuid.uuid4().hex` gives: 32 lower-case hex digits, the version 4 in the thirteenth and
/// a variant of 8, 9, a or b in the seventeenth.
fn is_uuid4_hex(id: &str) -> bool {
    let bytes = id.as_bytes();
    bytes.len() == 32
        && bytes.iter().all(|b| matches!(b, b'0'..=b'9' | b'a'..=b'f'))
        && bytes[12] == b'4'
        && matches!(bytes[16], b'8' | b'9' | b'a' | b'b')
}

#[test]
fn what_a_submit_route_takes_from_a_request_is_what_python_takes() {
    let data = vectors::load("uploads_extract").expect("load vectors");
    let logs = Logs::default();
    let mut replay = Replay::new();
    for case in cases(&data, "requests") {
        replay.check(
            &case["note"].to_string(),
            &case["content_type"],
            &read(case, &logs),
            &case["out"],
        );
    }
    replay.finish("uploads_extract requests");
}

#[test]
fn the_function_the_routes_call_takes_what_python_takes_under_the_real_limits() {
    let data = vectors::load("uploads_extract").expect("load vectors");
    let logs = Logs::default();
    let mut replay = Replay::new();
    let mut with_identifiers = 0;
    for case in cases(&data, "requests") {
        if caps_of(case) != UploadCaps::WEB_UI {
            continue;
        }
        let Ok(parsed) = parsed(case) else {
            continue;
        };
        let metadata = case["metadata"].as_bool().expect("metadata");
        let taken = {
            let _capture = logs.capture();
            extract_uploaded_images(&parsed.files, metadata)
        };
        let mut got = json!({"images": images_json(taken), "logs": logs.take()});
        let mut want = json!({"images": case["out"]["images"], "logs": case["out"]["logs"]});

        // The recorder numbers the identifiers. The function draws them at random.
        let drawn = take_the_identifiers(&mut got["images"]);
        let numbered = take_the_identifiers(&mut want["images"]);
        assert_eq!(drawn.len(), numbered.len(), "{}", case["note"]);
        let distinct: HashSet<&String> = drawn.iter().collect();
        assert_eq!(distinct.len(), drawn.len(), "{}", case["note"]);
        assert!(drawn.iter().all(|id| is_uuid4_hex(id)), "{}", case["note"]);
        with_identifiers += usize::from(!drawn.is_empty());

        replay.check(
            &case["note"].to_string(),
            &case["content_type"],
            &got,
            &want,
        );
    }
    assert!(
        with_identifiers > 20,
        "{with_identifiers} requests with identifiers"
    );
    replay.finish("uploads_extract public function");
}

#[test]
fn the_constants_are_those_of_python() {
    let data = vectors::load("uploads_extract").expect("load vectors");
    let constants = &data["limits"]["constants"];
    assert_eq!(
        json!(limits::IMAGE_FIELD_PREFIX),
        constants["IMAGE_FIELD_PREFIX"]
    );
    assert_eq!(
        json!(MAX_IMAGES_PER_REQUEST),
        constants["MAX_IMAGES_PER_REQUEST"]
    );
    assert_eq!(
        json!(limits::MAX_TOTAL_UPLOAD_BYTES),
        constants["MAX_TOTAL_UPLOAD_BYTES"]
    );
    assert_eq!(json!(MAX_FILE_SIZE_BYTES), constants["MAX_FILE_SIZE_BYTES"]);
    let web_ui = UploadCaps::WEB_UI;
    assert_eq!(
        json!([
            web_ui.max_images,
            web_ui.max_total_bytes,
            web_ui.max_file_bytes
        ]),
        json!([
            constants["MAX_IMAGES_PER_REQUEST"],
            constants["MAX_TOTAL_UPLOAD_BYTES"],
            constants["MAX_FILE_SIZE_BYTES"]
        ])
    );
}

#[test]
fn the_constants_agree_with_the_modules_that_repeat_them() {
    assert_eq!(limits::MAX_TOTAL_UPLOAD_BYTES, MAX_TOTAL_UPLOAD_BYTES);
    assert_eq!(limits::IMAGE_FIELD_PREFIX, IMAGE_FIELD_PREFIX);
    assert_eq!(MAX_FILE_SIZE_BYTES, DEFAULT_MAX_FILE_SIZE);
    // The request may hold one megabyte beyond the files, for the text and the framing.
    assert_eq!(
        MAX_CONTENT_LENGTH,
        limits::MAX_TOTAL_UPLOAD_BYTES + 1024 * 1024
    );
    let config = FormConfig::WEB_UI;
    assert_eq!(config.max_content_length, MAX_CONTENT_LENGTH);
    assert_eq!(config.max_form_memory_size as u64, MAX_FORM_MEMORY_SIZE);
    assert_eq!(config.max_form_parts, MAX_FORM_PARTS);
    // A file is kept up to one byte past its limit, which is how a file that is too large shows.
    assert_eq!(
        config.retention,
        Retention::ImageFields {
            limit: MAX_FILE_SIZE_BYTES as usize + 1
        }
    );
}

#[test]
fn image_fields_are_those_python_takes() {
    let data = vectors::load("uploads_extract").expect("load vectors");
    let mut replay = Replay::new();
    for case in cases(&data["limits"], "is_image_field") {
        let name = case["in"].as_str().expect("name");
        replay.check(
            "is_image_field",
            &case["in"],
            &json!(is_image_field(name)),
            &case["out"],
        );
    }
    replay.finish("uploads_extract is_image_field");
}

#[test]
fn the_answer_of_the_task_module_is_the_answer_of_the_form() {
    let data = vectors::load("uploads_extract").expect("load vectors");
    let mut replay = Replay::new();
    for case in cases(&data, "requests") {
        let out = &case["out"];
        // Python fails on a file without a name when it reaches it. Those cases have no answer.
        // When there is one, the files without a name came after an image field, so the names
        // that are text are enough.
        let (Some(answer), Some(files), Some(form)) = (
            out["answer"].as_bool(),
            out["files"].as_array(),
            out["form"].as_array(),
        ) else {
            continue;
        };
        let names_of = |entries: &[Value]| -> Vec<String> {
            entries
                .iter()
                .filter_map(|entry| entry[0].as_str().map(str::to_owned))
                .collect()
        };
        let file_names = names_of(files);
        let form_names = names_of(form);
        let got = answer::request_holds_an_answer(
            file_names.iter().map(String::as_str),
            form_names.iter().map(String::as_str),
        );
        replay.check(
            &case["note"].to_string(),
            &case["content_type"],
            &json!(got),
            &json!(answer),
        );
    }
    replay.finish("uploads_extract answers");
}

#[test]
fn a_file_name_is_cut_from_a_path_as_pathlib_cuts_it() {
    let data = vectors::load("uploads_extract").expect("load vectors");
    let mut replay = Replay::new();
    for case in cases(&data["limits"], "path_names") {
        let path = case["in"].as_str().expect("path");
        replay.check(
            "path_names",
            &case["in"],
            &json!(posix_file_name(path)),
            &case["out"],
        );
    }
    replay.finish("uploads_extract path_names");
}

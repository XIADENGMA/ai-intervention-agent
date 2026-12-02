//! Replays `contract/vectors/uploads_multipart.json.gz` and
//! `contract/vectors/uploads_multipart_sweeps.json.gz`, recorded from `request.form` and
//! `request.files` of Flask 3.1 over Werkzeug 3.1.9.
//!
//! A case is a request: a content type, a body, the length that was declared, and the three limits
//! of the app. Its `out` is the form and the files, or the HTTP error that Werkzeug raised.

mod uploads_support;

use ai_intervention_agent::web::uploads::form::{FormConfig, ParsedForm, Retention};
use ai_intervention_agent::web::uploads::reader::{
    FormBody, FormError, FormStream, parse_form, read_form,
};
use aiia_contract::vectors::{self, Replay};
use axum::body::{Body, Bytes};
use serde_json::{Value, json};
use sha2::{Digest, Sha256};
use uploads_support::{bytes_of, cases};

/// How much of the first file of each name the recorder hashed for `heads`.
const HEAD: usize = 1000;

fn sha256_hex(data: &[u8]) -> String {
    Sha256::digest(data)
        .iter()
        .map(|byte| format!("{byte:02x}"))
        .collect()
}

fn config(case: &Value, retention: Retention) -> FormConfig {
    let limits = &case["limits"];
    let number = |key: &str| {
        limits[key]
            .as_u64()
            .unwrap_or_else(|| panic!("limit {key}"))
    };
    FormConfig {
        max_content_length: number("max_content_length"),
        max_form_memory_size: usize::try_from(number("max_form_memory_size")).expect("a size"),
        max_form_parts: u32::try_from(number("max_form_parts")).expect("a count"),
        retention,
    }
}

/// A text value as the recorder wrote it: as it is, or its length and hash when it is long.
fn text(value: &str) -> Value {
    let length = value.chars().count();
    if length <= 1000 {
        json!(value)
    } else {
        json!(["long", length, sha256_hex(value.as_bytes())])
    }
}

/// What a form holds, in the shape of the recorder. A file has its hash when the reader kept all
/// of it. When the reader keeps only some files, each file says whether it kept its bytes.
fn dump(parsed: &ParsedForm, keeps_everything: bool) -> Value {
    let form: Vec<Value> = parsed
        .form
        .iter()
        .map(|(name, values)| {
            let values: Vec<Value> = values.iter().map(|value| text(value)).collect();
            json!([name, values])
        })
        .collect();
    let mut files = Vec::new();
    let mut heads = Vec::new();
    for (name, parts) in parsed.files.iter() {
        let entries: Vec<Value> = parts
            .iter()
            .map(|part| {
                let mut entry = json!({
                    "filename": part.filename(),
                    "content_type": part.content_type(),
                    "size": part.size(),
                });
                if keeps_everything {
                    let data = part.read(usize::MAX).expect("every file is kept");
                    entry["sha256"] = json!(sha256_hex(data));
                } else {
                    entry["kept"] = json!(part.read(usize::MAX).is_some());
                }
                entry
            })
            .collect();
        files.push(json!([name, entries]));
        if let Some(head) = parts.first().and_then(|part| part.read(HEAD)) {
            heads.push(json!([name, sha256_hex(head)]));
        }
    }
    json!({"form": form, "files": files, "heads": heads})
}

fn outcome(result: Result<Option<ParsedForm>, FormError>, keeps_everything: bool) -> Value {
    match result {
        Ok(parsed) => dump(&parsed.unwrap_or_default(), keeps_everything),
        Err(FormError::TooLarge) => {
            json!({"error": {"status": 413, "name": "RequestEntityTooLarge"}})
        }
        Err(FormError::Disconnected) => {
            json!({"error": {"status": 400, "name": "ClientDisconnected"}})
        }
    }
}

/// What the Web UI reader has to give for a recorded outcome: the bytes of a file only for the
/// first file of an `image_` field, and not for the others. The rest is the same.
fn as_the_web_ui_keeps_it(want: &Value) -> Value {
    if want.get("error").is_some() {
        return want.clone();
    }
    let files: Vec<Value> = want["files"]
        .as_array()
        .expect("files")
        .iter()
        .map(|entry| {
            let is_image = entry[0]
                .as_str()
                .is_some_and(|name| name.starts_with("image_"));
            let items: Vec<Value> = entry[1]
                .as_array()
                .expect("file entries")
                .iter()
                .enumerate()
                .map(|(index, file)| {
                    json!({
                        "filename": file["filename"],
                        "content_type": file["content_type"],
                        "size": file["size"],
                        "kept": is_image && index == 0,
                    })
                })
                .collect();
            json!([entry[0], items])
        })
        .collect();
    let heads: Vec<Value> = want["heads"]
        .as_array()
        .expect("heads")
        .iter()
        .filter(|entry| {
            entry[0]
                .as_str()
                .is_some_and(|name| name.starts_with("image_"))
        })
        .cloned()
        .collect();
    json!({"form": want["form"], "files": files, "heads": heads})
}

fn all_cases(data: &[(&str, &Value)]) -> Vec<Value> {
    data.iter()
        .flat_map(|(set, data)| cases(data, set).to_vec())
        .collect()
}

fn load(file: &str) -> Value {
    vectors::load(file).expect("load vectors")
}

/// A piece size for a case: it cycles through sizes that cut the body in odd places, and it is
/// raised so that a body of megabytes does not turn into millions of pieces.
fn piece_size(index: usize, length: usize) -> usize {
    const SIZES: [usize; 9] = [1, 3, 17, 255, 4096, 65_535, 65_536, 65_537, 1 << 20];
    SIZES[index % SIZES.len()].max(length / 400 + 1)
}

fn replay_whole(file: &str, set: &str, retention: Retention, name: &str) {
    let data = load(file);
    let keeps_everything = retention == Retention::All;
    let mut replay = Replay::new();
    for case in cases(&data, set) {
        if !case["resets_after"].is_null() {
            continue;
        }
        let body = bytes_of(&case["body"]);
        let result = parse_form(
            case["content_type"].as_str(),
            case["content_length"].as_u64(),
            &body,
            &config(case, retention),
        );
        let want = if keeps_everything {
            case["out"].clone()
        } else {
            as_the_web_ui_keeps_it(&case["out"])
        };
        replay.check(
            &case["note"].to_string(),
            &case["content_type"],
            &outcome(result, keeps_everything),
            &want,
        );
    }
    replay.finish(name);
}

#[test]
fn forms_are_read_as_flask_reads_them() {
    replay_whole(
        "uploads_multipart",
        "forms",
        Retention::All,
        "uploads_multipart forms",
    );
}

#[test]
fn damaged_and_odd_bodies_are_read_as_flask_reads_them() {
    replay_whole(
        "uploads_multipart_sweeps",
        "sweeps",
        Retention::All,
        "uploads_multipart sweeps",
    );
}

#[test]
fn the_web_ui_keeps_the_bytes_of_the_first_file_of_each_image_field() {
    let retention = Retention::ImageFields { limit: HEAD };
    replay_whole(
        "uploads_multipart",
        "forms",
        retention,
        "uploads_multipart forms, web ui",
    );
    replay_whole(
        "uploads_multipart_sweeps",
        "sweeps",
        retention,
        "uploads_multipart sweeps, web ui",
    );
}

#[test]
fn the_size_of_the_pieces_that_a_body_arrives_in_changes_nothing() {
    let forms = load("uploads_multipart");
    let sweeps = load("uploads_multipart_sweeps");
    let mut replay = Replay::new();
    for (index, case) in all_cases(&[("forms", &forms), ("sweeps", &sweeps)])
        .iter()
        .enumerate()
    {
        if !case["resets_after"].is_null() {
            continue;
        }
        let body = bytes_of(&case["body"]);
        let result = (|| {
            let Some(mut stream) = FormStream::begin(
                case["content_type"].as_str(),
                case["content_length"].as_u64(),
                &config(case, Retention::All),
            )?
            else {
                return Ok(None);
            };
            for piece in body.chunks(piece_size(index, body.len())) {
                if !stream.wants_more() {
                    break;
                }
                stream.push(piece)?;
            }
            stream.finish().map(Some)
        })();
        replay.check(
            &case["note"].to_string(),
            &case["content_type"],
            &outcome(result, true),
            &case["out"],
        );
    }
    replay.finish("uploads_multipart pieces");
}

/// The body as a stream of frames, ended by the reset of the connection when there is one.
fn body_of(data: &[u8], frame: usize, resets: bool) -> Body {
    let mut frames: Vec<Result<Bytes, std::io::Error>> = data
        .chunks(frame)
        .map(|piece| Ok(Bytes::copy_from_slice(piece)))
        .collect();
    if resets {
        frames.push(Err(std::io::Error::other("connection reset")));
    }
    Body::from_stream(futures_util::stream::iter(frames))
}

#[tokio::test]
async fn a_body_that_arrives_as_a_stream_is_read_the_same_and_a_reset_is_a_disconnect() {
    let forms = load("uploads_multipart");
    let sweeps = load("uploads_multipart_sweeps");
    let mut replay = Replay::new();
    for (index, case) in all_cases(&[("forms", &forms), ("sweeps", &sweeps)])
        .iter()
        .enumerate()
    {
        let mut body = bytes_of(&case["body"]);
        let resets = case["resets_after"].as_u64();
        if let Some(after) = resets {
            body.truncate(usize::try_from(after).expect("a position"));
        }
        let frame = piece_size(index, body.len());
        let result = match read_form(
            body_of(&body, frame, resets.is_some()),
            case["content_type"].as_str(),
            case["content_length"].as_u64(),
            &config(case, Retention::All),
        )
        .await
        {
            Ok(FormBody::Form(parsed)) => Ok(Some(parsed)),
            Ok(FormBody::Other(_)) => Ok(None),
            Err(error) => Err(error),
        };
        replay.check(
            &case["note"].to_string(),
            &case["content_type"],
            &outcome(result, true),
            &case["out"],
        );
    }
    replay.finish("uploads_multipart streams");
}

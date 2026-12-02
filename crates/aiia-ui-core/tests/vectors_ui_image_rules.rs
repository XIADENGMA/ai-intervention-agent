//! Replays `contract/vectors/ui_image_rules.json.gz`, recorded from `validation-utils.js` and
//! `image-upload.js` by `tools/golden/js/ui_image_rules.mjs`.
//!
//! The messages are compared as text that a `t` of the recorder shapes: `key{name=value,...}`. A
//! test that gets the key, an argument or the suffix wrong gets another text.
//!
//! The scripts over the object URLs are played against a stand-in for the page that records every
//! call the registry makes, in order, so the order is part of what the file proves. The batch is
//! played by a small model of `handleFileUpload` that asks the module for every line it says.

mod common;

use std::collections::BTreeSet;
use std::sync::OnceLock;

use aiia_contract::vectors::{self, Replay};
use aiia_ui_core::i18n::Params;
use aiia_ui_core::image_rules::{
    self, Begin, Blob, Compressor, FileMeta, ListedImage, Outcome, PickedFile, Status, Step,
    UrlHost, UrlRegistry,
};
use aiia_ui_core::jscompat::JsValue;
use common::{canon, canon_f64, cases, num, text};
use serde_json::{Map, Value, json};

fn data() -> &'static Value {
    static DATA: OnceLock<Value> = OnceLock::new();
    DATA.get_or_init(|| vectors::load("ui_image_rules").expect("load vectors"))
}

fn str_of(value: &Value) -> &str {
    value.as_str().expect("a string")
}

fn is_undefined(value: &Value) -> bool {
    matches!(value, Value::Object(map) if map.len() == 1 && map.contains_key("$undefined"))
}

fn is_text(value: &Value) -> bool {
    match value {
        Value::String(_) => true,
        Value::Object(map) => map.len() == 1 && map.contains_key("$utf16"),
        _ => false,
    }
}

fn is_number(value: &Value) -> bool {
    match value {
        Value::Number(_) => true,
        Value::Object(map) => map.len() == 1 && map.contains_key("$num"),
        _ => false,
    }
}

/// A recorded text, or the empty text for what the old code reads as one (a missing value).
fn text_or_empty(value: &Value) -> String {
    if is_text(value) {
        text(value)
    } else {
        String::new()
    }
}

/// A recorded number, or NaN for a missing one, which passes both size checks as `undefined` does.
fn number_or_nan(value: &Value) -> f64 {
    if is_number(value) {
        num(value)
    } else {
        f64::NAN
    }
}

fn number_option(value: &Value) -> Option<f64> {
    is_number(value).then(|| num(value))
}

/// The file that a case holds, or none for `null` and `undefined`.
fn file_of(value: &Value) -> Option<FileMeta> {
    match value {
        Value::Null => None,
        other if is_undefined(other) => None,
        Value::Object(_) => Some(FileMeta {
            name: text_or_empty(&value["name"]),
            mime: text_or_empty(&value["type"]),
            size: number_or_nan(&value["size"]),
        }),
        other => panic!("not a recorded file: {other}"),
    }
}

/// The `t` of the recorder: the key, and the arguments in the order of their names.
fn say(key: &str, params: Option<&Params>) -> String {
    let Some(params) = params else {
        return key.to_owned();
    };
    let inner: Vec<String> = params
        .iter()
        .map(|(name, value)| format!("{name}={}", value.to_js_string()))
        .collect();
    format!("{key}{{{}}}", inner.join(","))
}

fn status_text(status: &Status) -> String {
    say(status.key, Some(&status.params))
}

fn issue_texts(issues: &[image_rules::Issue]) -> Value {
    Value::Array(
        issues
            .iter()
            .map(|issue| Value::String(issue.text(&mut say)))
            .collect(),
    )
}

// --- the checks

#[test]
fn a_file_is_checked_as_the_page_checks_it() {
    let mut replay = Replay::new();
    for case in cases(data(), "validate") {
        let file = file_of(&case["file"]);
        let got = issue_texts(&image_rules::validate_image_file(file.as_ref()));
        replay.check("validate_image_file", case, &got, &canon(&case["errors"]));
    }
    replay.finish("ui_image_rules validate");
}

#[test]
fn a_name_is_checked_as_the_page_checks_it() {
    let mut replay = Replay::new();
    for case in cases(data(), "filename") {
        let got = issue_texts(&image_rules::validate_filename(&text_or_empty(
            &case["name"],
        )));
        replay.check("validate_filename", case, &got, &canon(&case["errors"]));
    }
    for case in cases(data(), "security") {
        let file = FileMeta {
            name: text_or_empty(&case["name"]),
            mime: String::new(),
            size: 0.0,
        };
        let got = issue_texts(&image_rules::check_file_security(&file));
        replay.check("check_file_security", case, &got, &canon(&case["errors"]));
    }
    replay.finish("ui_image_rules names");
}

#[test]
fn a_name_is_cleaned_as_the_page_cleans_it() {
    let mut replay = Replay::new();
    for case in cases(data(), "sanitize") {
        let name = text_or_empty(&case["name"]);
        let got = match &case["max"] {
            max if is_undefined(max) => image_rules::sanitize_filename(&name, 100),
            Value::String(page) if page == "page" => image_rules::sanitize_file_name(&name),
            max => image_rules::sanitize_filename(
                &name,
                usize::try_from(max.as_u64().expect("a length")).expect("fits"),
            ),
        };
        replay.check(
            "sanitize_filename",
            case,
            &canon(&Value::String(got)),
            &canon(&case["out"]),
        );
    }
    replay.finish("ui_image_rules sanitize");
}

#[test]
fn the_limits_are_the_ones_of_the_page() {
    assert_eq!(image_rules::MAX_IMAGE_COUNT, 10);
    assert_eq!(image_rules::MAX_FILE_SIZE, 10.0 * 1024.0 * 1024.0);
    assert_eq!(image_rules::MIN_FILE_SIZE, 100.0);
    assert_eq!(image_rules::MAX_FILENAME_LENGTH, 255);
    assert_eq!(image_rules::MAX_IMAGE_DIMENSION, 1920);
    assert_eq!(image_rules::COMPRESS_QUALITY, 0.8);
    assert_eq!(image_rules::SANITIZED_NAME_LENGTH, 100);
    assert_eq!(image_rules::MAX_RETURN_BYTES, 2.0 * 1024.0 * 1024.0);
    assert_eq!(image_rules::LARGE_FILE_BYTES, 5.0 * 1024.0 * 1024.0);
    assert_eq!(image_rules::MAX_ATTEMPTS, 8);
    assert_eq!(image_rules::OBJECT_URL_MAX_AGE_MS, 1_200_000.0);
    assert_eq!(image_rules::OBJECT_URL_CLEANUP_INTERVAL_MS, 300_000);
    assert_eq!(image_rules::MAX_CONCURRENT_UPLOADS, 3);
    assert_eq!(image_rules::BATCH_PAUSE_MS, 50);
    assert_eq!(image_rules::MAX_BATCH_FAILURE_REASONS, 3);
    assert_eq!(image_rules::UNDECODABLE_KEY, "status.imageUndecodable");
}

// --- the shrinking

fn request_json(request: &image_rules::EncodeRequest) -> Value {
    json!({
        "type": request.mime,
        "quality": canon_f64(request.quality),
        "width": request.width,
        "height": request.height,
        "draw": request.draw,
    })
}

#[test]
fn a_picture_is_shrunk_as_the_page_shrinks_it() {
    let mut replay = Replay::new();
    for case in cases(data(), "compress") {
        let file = file_of(&case["file"]).expect("a file");
        let decoded = (str_of(&case["decode"]) != "fail").then(|| {
            let side =
                |name: &str| u32::try_from(case[name].as_u64().expect("a side")).expect("fits");
            (side("width"), side("height"))
        });
        let alpha =
            image_rules::compresses(&file.mime).then(|| image_rules::canvas_has_alpha(&file.mime));

        let mut requests = Vec::new();
        let out = match Compressor::begin(&file, decoded) {
            Begin::Keep => json!({ "kind": "original" }),
            Begin::Undecodable => json!({ "threw": image_rules::UNDECODABLE_KEY }),
            Begin::Encode(mut compressor) => {
                let mut answers = cases(case, "answers").iter();
                let mut request = compressor.first_request();
                loop {
                    requests.push(request_json(&request));
                    // The canvas of the recorder answers with a blob of one byte when its script ends.
                    let answer = answers.next();
                    let (blob, size) = match answer {
                        Some(Value::Null) => (None, 0.0),
                        Some(answer) => {
                            let size = num(&answer["size"]);
                            let kind = &answer["type"];
                            let mime = if is_undefined(kind) {
                                request.mime.to_owned()
                            } else {
                                text(kind)
                            };
                            (Some((size, mime)), size)
                        }
                        None => (Some((1.0, request.mime.to_owned())), 1.0),
                    };
                    let step = compressor
                        .on_blob(blob.as_ref().map(|(size, mime)| Blob { size: *size, mime }));
                    match step {
                        Step::Encode(next) => request = next,
                        Step::Done(Outcome::Original) => break json!({ "kind": "original" }),
                        Step::Done(Outcome::Compressed { name, mime }) => {
                            break json!({ "kind": "file", "name": name, "type": mime, "size": size });
                        }
                    }
                }
            }
        };
        let got = json!({ "alpha": alpha, "requests": requests, "out": out });
        let mut want_out = canon(&case["out"]);
        if let Some(map) = want_out.as_object_mut() {
            // The page hands `lastModified` of the original on. It is not a rule.
            map.remove("last_modified");
        }
        let want = json!({ "alpha": case["alpha"], "requests": canon(&case["requests"]), "out": want_out });
        replay.check("compress", case, &canon(&got), &want);
    }
    replay.finish("ui_image_rules compress");
}

// --- the object URLs

struct Page {
    log: Vec<Value>,
    live: Vec<u64>,
    next_interval: u64,
    can_set_interval: bool,
    hidden: bool,
    poison: BTreeSet<String>,
    in_use: BTreeSet<String>,
}

impl UrlHost for Page {
    fn revoke_object_url(&mut self, url: &str) -> Result<(), String> {
        self.log.push(json!(["revokeObjectURL", url]));
        if self.poison.contains(url) {
            Err("revoke failed".to_owned())
        } else {
            Ok(())
        }
    }
    fn can_set_interval(&self) -> bool {
        self.can_set_interval
    }
    fn document_hidden(&self) -> bool {
        self.hidden
    }
    fn set_interval(&mut self, every_ms: u64) -> u64 {
        let id = self.next_interval;
        self.next_interval += 1;
        self.live.push(id);
        self.log.push(json!(["setInterval", every_ms, id]));
        id
    }
    fn clear_interval(&mut self, id: u64) {
        self.live.retain(|live| *live != id);
        self.log.push(json!(["clearInterval", id]));
    }
    fn urls_in_use(&mut self) -> BTreeSet<String> {
        self.log.push(json!(["urlsInUse"]));
        self.in_use.clone()
    }
}

/// `_previewUrlsInUse` over a recorded list of items: a string `previewUrl` of each item.
fn preview_urls(list: &Value, into: &mut BTreeSet<String>) {
    let Value::Array(items) = list else { return };
    for item in items {
        if let Some(url) = item["previewUrl"].as_str() {
            into.insert(url.to_owned());
        }
    }
}

fn snapshot(registry: &UrlRegistry) -> Value {
    let times: Vec<Value> = registry
        .creation_times()
        .iter()
        .map(|(url, time)| json!([url, canon_f64(*time)]))
        .collect();
    json!({ "tracked": registry.tracked(), "times": times, "interval": registry.interval() })
}

#[test]
fn object_urls_are_kept_and_expire_as_the_page_keeps_them() {
    let mut replay = Replay::new();
    for script in cases(data(), "urls") {
        let config = &script["config"];
        let mut page = Page {
            log: Vec::new(),
            live: Vec::new(),
            next_interval: 1,
            can_set_interval: config["no_set_interval"] != json!(true),
            hidden: config["hidden"] == json!(true),
            poison: BTreeSet::new(),
            in_use: BTreeSet::new(),
        };
        let mut registry = UrlRegistry::new();
        let mut clock = 1_000_000.0_f64;
        let mut next_url = 1;
        for (index, step) in cases(script, "steps").iter().enumerate() {
            let op = &step["op"];
            page.log.clear();
            let mut got = Map::new();
            got.insert("op".to_owned(), op.clone());
            match str_of(&op["op"]) {
                "create" => {
                    let url = if op["fail"] == json!(true) {
                        None
                    } else if let Some(forced) = op["url"].as_str() {
                        Some(forced.to_owned())
                    } else {
                        next_url += 1;
                        Some(format!("blob:u{}", next_url - 1))
                    };
                    if let Some(url) = &url {
                        page.log.push(json!(["createObjectURL", url]));
                        registry.track(url, clock, &mut page);
                    }
                    got.insert("ret".to_owned(), json!(url));
                }
                "revoke" => {
                    registry.revoke(op["url"].as_str().unwrap_or(""), &mut page);
                    got.insert("ret".to_owned(), Value::Null);
                }
                "cleanup_all" => {
                    registry.cleanup_all(&mut page);
                    got.insert("ret".to_owned(), Value::Null);
                }
                "cleanup_expired" => {
                    let now = number_option(&op["now"]).unwrap_or(clock);
                    let count = registry.cleanup_expired(now, &mut page);
                    got.insert("ret".to_owned(), json!(count));
                }
                "start" => {
                    got.insert("ret".to_owned(), json!(registry.start_periodic(&mut page)));
                }
                "stop" => {
                    got.insert("ret".to_owned(), json!(registry.stop_periodic(&mut page)));
                }
                "visibility" => {
                    page.hidden = op["hidden"] == json!(true);
                    registry.sync_visibility(clock, &mut page);
                }
                "tick" => {
                    if page.live.is_empty() {
                        got.insert("skipped".to_owned(), json!(true));
                    } else {
                        registry.cleanup_expired(clock, &mut page);
                    }
                }
                "clock" => clock = num(&op["to"]),
                "in_use" => {
                    page.in_use.clear();
                    preview_urls(&op["selected"], &mut page.in_use);
                    // `Object.keys` of the task list: the lists of an object, or the items of an array.
                    match &op["tasks"] {
                        Value::Object(tasks) => {
                            for list in tasks.values() {
                                preview_urls(list, &mut page.in_use);
                            }
                        }
                        Value::Array(tasks) => {
                            for list in tasks {
                                preview_urls(list, &mut page.in_use);
                            }
                        }
                        _ => {}
                    }
                }
                "poison" => {
                    page.poison = cases(op, "urls")
                        .iter()
                        .map(|url| str_of(url).to_owned())
                        .collect();
                }
                other => panic!("unknown op {other}"),
            }
            got.insert("effects".to_owned(), Value::Array(page.log.clone()));
            got.insert("after".to_owned(), snapshot(&registry));
            replay.check(
                &format!("{} step {index}", str_of(&script["name"])),
                step,
                &canon(&Value::Object(got)),
                &canon(step),
            );
        }
    }
    replay.finish("ui_image_rules urls");
}

// --- what the upload says

fn listed_of(item: &Value) -> ListedImage {
    ListedImage {
        name: text_or_empty(&item["name"]),
        size: num(&item["size"]),
        original_size: number_option(&item["originalSize"]),
        last_modified: number_option(&item["lastModified"]),
    }
}

#[test]
fn a_file_is_taken_in_or_refused_as_the_page_decides() {
    let mut replay = Replay::new();
    for case in cases(data(), "admit") {
        let listed: Vec<ListedImage> = cases(case, "selected").iter().map(listed_of).collect();
        let picked = file_of(&case["file"]).map(|meta| PickedFile {
            meta,
            last_modified: number_option(&case["file"]["lastModified"]),
        });
        let (ok, statuses) = match image_rules::admit(&listed, picked.as_ref()) {
            Ok(()) => (true, Vec::new()),
            Err(refusal) => (false, vec![json!([refusal.text(&mut say), "error"])]),
        };
        let got = json!({ "ok": ok, "added": u8::from(ok), "statuses": statuses });
        let want = json!({ "ok": case["ok"], "added": case["added"], "statuses": canon(&case["statuses"]) });
        replay.check("admit", case, &canon(&got), &canon(&want));
    }
    replay.finish("ui_image_rules admit");
}

/// A file of a batch, as the recorder scripted it.
struct Scripted {
    ok: bool,
    throws: bool,
    /// The message and the reason that the file reports to `_reportImageFailure`.
    report: Option<(String, Option<String>)>,
}

fn scripted_of(entry: &Value) -> Scripted {
    let report = match &entry["report"] {
        Value::Object(_) => {
            let report = &entry["report"];
            Some((
                text_or_empty(&report["message"]),
                is_text(&report["reason"]).then(|| text(&report["reason"])),
            ))
        }
        _ => None,
    };
    Scripted {
        ok: entry["ok"] == json!(true),
        throws: entry["throws"] == json!(true),
        report,
    }
}

fn line(text: String, level: &str) -> Value {
    json!([text, level])
}

#[test]
fn a_batch_says_what_the_page_says() {
    let mut replay = Replay::new();
    for case in cases(data(), "batch") {
        let files = cases(case, "files");
        let count = if case["none"] == json!(true) {
            0
        } else {
            files.len()
        };
        // A file that is the same object as an earlier one behaves as that one.
        let base = |index: usize| {
            files[index]["same_as"]
                .as_u64()
                .map_or(index, |at| at as usize)
        };
        let scripted = |index: usize| scripted_of(&files[base(index)]);

        let mut lines = Vec::new();
        if let Some(start) = image_rules::batch_start_status(count) {
            lines.push(line(status_text(&start), start.level.as_str()));
        }
        let (mut processed, mut successful) = (0usize, 0usize);
        let chunks = image_rules::batch_chunks(count);
        for chunk in &chunks {
            // Every file of a group starts before one of them goes on, and a failure is shown by
            // the file that reports it, so the failures of a group come before its progress.
            for index in chunk.clone() {
                if let Some((message, _)) = scripted(index).report {
                    lines.push(line(message, "error"));
                }
            }
            for index in chunk.clone() {
                let file = scripted(index);
                if file.throws {
                    processed += 1;
                    continue;
                }
                if file.ok {
                    successful += 1;
                }
                processed += 1;
                if count > 1 {
                    let progress = image_rules::progress_status(processed, count);
                    lines.push(line(status_text(&progress), progress.level.as_str()));
                }
            }
        }
        let kept: Vec<Option<String>> = (0..count)
            .map(|index| {
                scripted(index).report.map(|(message, reason)| {
                    image_rules::failure_reason(&message, reason.as_deref())
                })
            })
            .collect();
        let name = if count == 1 {
            text_or_empty(&files[0]["name"])
        } else {
            String::new()
        };
        if let Some(summary) = image_rules::summary_status(count, successful, &kept, &name) {
            lines.push(line(status_text(&summary), summary.level.as_str()));
        }
        let calls: Vec<usize> = (0..count).map(base).collect();
        let pauses = vec![image_rules::BATCH_PAUSE_MS; chunks.len().saturating_sub(1)];
        let got = json!({ "calls": calls, "timeouts": pauses, "statuses": lines });
        let want = json!({ "calls": case["calls"], "timeouts": case["timeouts"], "statuses": canon(&case["statuses"]) });
        replay.check("batch", case, &canon(&got), &canon(&want));
    }
    replay.finish("ui_image_rules batch");
}

#[test]
fn the_reasons_of_a_batch_are_kept_and_listed_as_the_page_lists_them() {
    let mut replay = Replay::new();
    for case in cases(data(), "reasons") {
        let entries = cases(case, "entries");
        let count = entries.len();
        let shares_first = case["same_last_as_first"] == json!(true);
        let object = |index: usize| {
            if shares_first && index + 1 == count {
                0
            } else {
                index
            }
        };
        let mut store: Vec<Option<String>> = vec![None; count];
        for (index, entry) in entries.iter().enumerate() {
            if entry.is_null() {
                continue;
            }
            let message = text_or_empty(&entry["message"]);
            let reason = is_text(&entry["reason"]).then(|| text(&entry["reason"]));
            store[object(index)] = Some(image_rules::failure_reason(&message, reason.as_deref()));
        }
        let kept: Vec<Option<String>> = (0..count)
            .map(|index| store[object(index)].clone())
            .collect();
        let kept_json: Vec<Value> = kept
            .iter()
            .map(|reason| match reason {
                Some(reason) => Value::String(reason.clone()),
                None => json!({ "$undefined": true }),
            })
            .collect();
        let got = json!({ "kept": kept_json, "out": image_rules::failure_reasons(&kept) });
        let want = json!({ "kept": case["kept"], "out": case["out"] });
        replay.check("failure_reasons", case, &canon(&got), &canon(&want));
    }
    replay.finish("ui_image_rules reasons");
}

#[test]
fn an_argument_shows_as_javascript_prints_it() {
    // A negative zero is `0` in a message, and the replay depends on it for `size`.
    let params: Params = [("size".to_owned(), JsValue::Number(-0.0))]
        .into_iter()
        .collect();
    assert_eq!(say("k", Some(&params)), "k{size=0}");
}

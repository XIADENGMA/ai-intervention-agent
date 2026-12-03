//! Replays the rules of `notification-manager.js` against `aiia_ui_core::{notify, sound,
//! fallback_log}`.
//!
//! The recorder is `tools/golden/js/ui_notify_rules.mjs`. It runs the real script in a Node vm,
//! calls each rule on structured inputs, and writes the answers to
//! `contract/vectors/ui_notify_rules.json.gz`. A number that JSON cannot carry is written there as
//! the text `NaN`, `Infinity` or `-Infinity`.

use aiia_contract::vectors::{Replay, load};
use aiia_ui_core::notify::{self, Channel, ChannelResult, json_number};
use aiia_ui_core::{fallback_log, js, sound};
use serde_json::{Value, json};

const USER_AGENT: &str = "Rules/1.0";
const HREF: &str = "http://localhost/";

fn text<'a>(value: &'a Value, key: &str) -> &'a str {
    value[key]
        .as_str()
        .unwrap_or_else(|| panic!("{key} in {value}"))
}

fn optional_text<'a>(value: &'a Value, key: &str) -> Option<&'a str> {
    value[key].as_str()
}

/// A number as the recorder wrote it. A missing field reads as `undefined`, which is NaN.
fn revive(value: &Value) -> f64 {
    match value {
        Value::String(text) => match text.as_str() {
            "Infinity" => f64::INFINITY,
            "-Infinity" => f64::NEG_INFINITY,
            _ => f64::NAN,
        },
        Value::Number(number) => number.as_f64().unwrap_or(f64::NAN),
        _ => f64::NAN,
    }
}

/// The recorder's `wire`: a number, or its text when JSON cannot carry it.
fn wire(x: f64) -> Value {
    if x.is_nan() || x.is_infinite() || x.abs() >= 9_007_199_254_740_992.0 {
        json!(js::number_to_string(x))
    } else {
        json_number(x)
    }
}

fn strings(value: &Value) -> Vec<String> {
    value
        .as_array()
        .unwrap_or_else(|| panic!("a list in {value}"))
        .iter()
        .map(|item| item.as_str().unwrap_or_default().to_owned())
        .collect()
}

fn hex(bytes: &[u8]) -> String {
    bytes.iter().map(|byte| format!("{byte:02x}")).collect()
}

fn cases<'a>(vectors: &'a Value, name: &str) -> &'a [Value] {
    let list = vectors[name]
        .as_array()
        .unwrap_or_else(|| panic!("{name} in the recording"));
    assert!(!list.is_empty(), "{name} is empty");
    list
}

#[test]
fn a_summary_is_cut_and_marked_like_the_old_page_does() {
    let vectors = load("ui_notify_rules").unwrap();
    let mut replay = Replay::new();
    for case in cases(&vectors, "summarize") {
        let got = notify::summarize_new_task(text(case, "raw"));
        replay.check("summary", &case["raw"], &json!(got), &case["want"]);
    }
    replay.finish("ui_notify_rules summarize");
}

#[test]
fn an_event_says_what_the_old_page_says_in_english() {
    let vectors = load("ui_notify_rules").unwrap();
    let mut replay = Replay::new();
    for case in cases(&vectors, "new_tasks") {
        let input = &case["input"];
        // The seam carries no title, so only the events with no title or an empty one apply.
        if input["title"]
            .as_str()
            .is_some_and(|title| !title.is_empty())
        {
            continue;
        }
        let ids = strings(&input["ids"]);
        let got = match notify::new_tasks(revive(&input["count"]), &ids) {
            None => Value::Null,
            Some(tasks) => json!({
                "title": notify::DEFAULT_TITLE,
                "message": tasks.wording(text(input, "summary")).english(),
                "count": wire(tasks.count),
                "task_ids": tasks.ids,
            }),
        };
        replay.check("new tasks", input, &got, &case["want"]);
        let played = u32::from(!got.is_null());
        replay.check("sound after", input, &json!(played), &case["played"]);
    }
    replay.finish("ui_notify_rules new_tasks");
}

fn channel_results(list: &Value) -> Vec<ChannelResult> {
    list.as_array()
        .unwrap()
        .iter()
        .map(|entry| {
            let channel = match text(entry, "type") {
                "web" => Channel::Web,
                _ => Channel::Sound,
            };
            let mut result = ChannelResult::new(channel, entry["success"].as_bool().unwrap());
            result.hint = optional_text(entry, "hint").map(str::to_owned);
            result
        })
        .collect()
}

#[test]
fn a_test_result_reads_like_the_old_page_reads_it() {
    let vectors = load("ui_notify_rules").unwrap();
    let mut replay = Replay::new();
    for case in cases(&vectors, "describe") {
        let outcome = notify::describe_test_result(&channel_results(&case["results"]));
        let got = json!({"ok": outcome.ok, "hint": outcome.hint});
        replay.check("test result", &case["results"], &got, &case["want"]);
    }
    replay.finish("ui_notify_rules describe");
}

#[test]
fn a_fallback_toast_has_the_words_and_the_stops_of_the_old_page() {
    let vectors = load("ui_notify_rules").unwrap();
    let mut replay = Replay::new();
    for case in cases(&vectors, "fallback") {
        let hint = optional_text(case, "hint").unwrap_or_default();
        let said = notify::fallback_text(text(case, "title"), text(case, "message"), hint);
        let got = json!({"toast": said.toast, "reason_hint": said.hint});
        let want = json!({"toast": case["toast"], "reason_hint": case["reason_hint"]});
        assert_eq!(case["kind"], json!("warning"));
        replay.check("fallback toast", case, &got, &want);
    }
    replay.finish("ui_notify_rules fallback");
}

#[test]
fn the_timeout_and_the_host_checks_match_the_old_page() {
    let vectors = load("ui_notify_rules").unwrap();
    let mut replay = Replay::new();
    for case in cases(&vectors, "timeout") {
        let got = wire(notify::in_page_timeout_ms(revive(&case["timeout"])));
        replay.check("timeout", case, &got, &case["want"]);
    }
    for case in cases(&vectors, "electron") {
        let got = json!(notify::is_electron_host(text(case, "agent")));
        replay.check("electron", case, &got, &case["want"]);
    }
    replay.finish("ui_notify_rules timeout and electron");
}

#[test]
fn the_files_that_a_person_may_keep_are_chosen_like_the_old_page_chooses() {
    let vectors = load("ui_notify_rules").unwrap();
    let mut replay = Replay::new();
    for case in cases(&vectors, "extension") {
        let got = json!(sound::extension(text(case, "name")));
        replay.check("extension", case, &got, &case["want"]);
    }
    for case in cases(&vectors, "files") {
        let file = &case["file"];
        let size = revive(&file["size"]);
        // The recorder's reader always fails, so a file that passes the rules ends as `read_failed`.
        let got = match sound::check_file(text(file, "name"), text(file, "type"), size) {
            Err(sound::Refusal::InvalidMime { mime }) => {
                json!({"success": false, "error": "invalid_mime", "mime": mime})
            }
            Err(sound::Refusal::TooLarge { size }) => json!({
                "success": false,
                "error": "too_large",
                "size": json_number(size),
                "maxBytes": json_number(sound::MAX_BYTES),
            }),
            Ok(_) => json!({"success": false, "error": "read_failed"}),
        };
        replay.check("file", file, &got, &case["want"]);
    }
    replay.finish("ui_notify_rules files");
}

#[test]
fn a_data_uri_decodes_the_way_atob_decodes_it() {
    let vectors = load("ui_notify_rules").unwrap();
    let mut replay = Replay::new();
    for case in cases(&vectors, "base64") {
        let got = sound::data_uri_bytes(text(case, "uri"))
            .map_or(Value::Null, |bytes| json!(hex(&bytes)));
        replay.check("data uri", &case["uri"], &got, &case["want"]);
    }
    replay.finish("ui_notify_rules base64");
}

#[test]
fn a_kept_sound_is_read_back_like_the_old_page_reads_it() {
    let vectors = load("ui_notify_rules").unwrap();
    let mut replay = Replay::new();
    for case in cases(&vectors, "meta") {
        let raw = optional_text(case, "raw");
        let got = sound::stored_meta(raw).map_or(
            Value::Null,
            |meta| json!({"name": meta.name, "mime": meta.mime, "size": wire(meta.size)}),
        );
        replay.check("meta", case, &got, &case["want"]);
        let has = json!(raw.is_some_and(|text| !text.is_empty()));
        replay.check("has", case, &has, &case["has"]);
    }
    for case in cases(&vectors, "stored") {
        let (removed, warned, decoded) = match sound::read_stored(optional_text(case, "raw")) {
            sound::Stored::Missing => (false, vec![], vec![]),
            sound::Stored::NotJson => (
                true,
                vec!["Custom sound localStorage entry not valid JSON; clearing".to_owned()],
                vec![],
            ),
            sound::Stored::NoData => (true, vec![], vec![]),
            sound::Stored::Data { uri } => match sound::data_uri_bytes(&uri) {
                Some(bytes) => (false, vec![], vec![hex(&bytes)]),
                None => (
                    false,
                    vec!["Custom sound decode failed:".to_owned()],
                    vec![],
                ),
            },
        };
        let loaded = !decoded.is_empty();
        let got =
            json!({"loaded": loaded, "removed": removed, "warned": warned, "decoded": decoded});
        replay.check("stored", case, &got, &case["want"]);
    }
    replay.finish("ui_notify_rules meta and stored");
}

#[test]
fn a_saved_sound_is_written_like_the_old_page_writes_it() {
    let vectors = load("ui_notify_rules").unwrap();
    let now = vectors["now"].as_f64().unwrap();
    let mut replay = Replay::new();
    for case in cases(&vectors, "stored_text") {
        let file = &case["file"];
        let mime = sound::check_file(
            text(file, "name"),
            text(file, "type"),
            revive(&file["size"]),
        )
        .expect("the recorded files pass");
        let meta = sound::Meta {
            name: sound::upload_name(text(file, "name")),
            mime,
            size: sound::upload_size(revive(&file["size"])),
        };
        let stored = sound::stored_text(&meta, now, text(file, "dataUri"));
        let got = json!({
            "result": {
                "success": true,
                "meta": {
                    "name": meta.name,
                    "mime": meta.mime,
                    "size": wire(meta.size),
                    "uploadedAt": json_number(now),
                },
            },
            "stored": stored,
            "writes": 1,
        });
        replay.check("saved sound", case, &got, &case["want"]);
    }
    for case in cases(&vectors, "volume") {
        let got = json!([wire(sound::clamp_volume(revive(&case["volume"])))]);
        replay.check("volume", case, &got, &case["want"]);
    }
    replay.finish("ui_notify_rules saved sound and volume");
}

#[test]
fn the_record_of_events_is_kept_like_the_old_page_keeps_it() {
    let vectors = load("ui_notify_rules").unwrap();
    let now = vectors["now"].as_f64().unwrap();
    let key = fallback_log::KEY;
    let mut replay = Replay::new();
    for case in cases(&vectors, "events") {
        let stored = optional_text(case, "stored");
        // What the old page does after a failed prune: log, then drop the list.
        let prune = |warns: &mut Vec<String>| match fallback_log::prune(stored, now) {
            Ok(text) => json!([["set", key, text]]),
            Err(_) => {
                warns.push("error: localStorage pruning failed:".to_owned());
                json!([["remove", key]])
            }
        };
        let mut warns = Vec::new();
        let writes = if text(case, "op") == "record" {
            let event = fallback_log::event(
                text(case, "kind"),
                case["data"].clone(),
                now,
                USER_AGENT,
                HREF,
            );
            match fallback_log::record(stored, &event, now) {
                Ok(written) => {
                    warns.extend(
                        fallback_log::size_warning(Some(&written))
                            .map(|warning| format!("warn: {warning}")),
                    );
                    json!([["set", key, written]])
                }
                Err(_) => {
                    warns.push("warn: Cannot record fallback event:".to_owned());
                    prune(&mut warns)
                }
            }
        } else {
            prune(&mut warns)
        };
        let got = json!({"writes": writes, "warns": warns});
        replay.check("events", case, &got, &case["want"]);
    }
    for case in cases(&vectors, "size") {
        let bytes = usize::try_from(case["bytes"].as_u64().unwrap()).unwrap();
        let stored = if case["ascii"].as_bool().unwrap() {
            "x".repeat(bytes)
        } else {
            "中".repeat(bytes / 3)
        };
        let got = json!(
            fallback_log::size_warning(Some(&stored))
                .into_iter()
                .collect::<Vec<_>>()
        );
        replay.check("size", case, &got, &case["want"]);
    }
    replay.finish("ui_notify_rules events and size");
}

#[test]
fn the_chime_has_the_samples_of_the_old_page() {
    let vectors = load("ui_notify_rules").unwrap();
    let mut replay = Replay::new();
    for case in cases(&vectors, "chime") {
        let samples = sound::chime_samples(case["sample_rate"].as_f64().unwrap());
        let mut fnv: u32 = 0x811c_9dc5;
        for sample in &samples {
            for byte in sample.to_bits().to_le_bytes() {
                fnv ^= u32::from(byte);
                fnv = fnv.wrapping_mul(0x0100_0193);
            }
        }
        let number = |sample: &f32| json_number(f64::from(*sample));
        let got = json!({
            "sample_rate": case["sample_rate"],
            "length": samples.len(),
            "head": samples.iter().take(6).map(number).collect::<Vec<_>>(),
            "tail": samples[samples.len() - 3..].iter().map(number).collect::<Vec<_>>(),
            "fnv": fnv,
        });
        replay.check("chime", &case["sample_rate"], &got, case);
    }
    replay.finish("ui_notify_rules chime");
}

#[test]
fn the_recording_reaches_every_branch_of_the_rules() {
    // A recording that holds only the easy cases would pass any implementation.
    let vectors = load("ui_notify_rules").unwrap();
    let any = |name: &str, test: &dyn Fn(&Value) -> bool| cases(&vectors, name).iter().any(test);
    assert!(any("summarize", &|c| text(c, "want").ends_with('…')));
    assert!(any("summarize", &|c| text(c, "want").is_empty()));
    assert!(any("new_tasks", &|c| c["want"].is_null()));
    let says = |c: &Value, start: &str| {
        c["want"]["message"]
            .as_str()
            .is_some_and(|m| m.starts_with(start))
    };
    assert!(any("new_tasks", &|c| says(c, "New question: ")));
    assert!(any("new_tasks", &|c| says(c, "Received 1 new question")));
    assert!(any("new_tasks", &|c| says(c, "Received 2 new questions")));
    assert!(any("fallback", &|c| text(c, "toast").contains('。')));
    assert!(any("fallback", &|c| c["reason_hint"] == json!("")));
    assert!(any("files", &|c| c["want"]["error"] == json!("invalid_mime")));
    assert!(any("files", &|c| c["want"]["error"] == json!("too_large")));
    assert!(any("files", &|c| c["want"]["error"] == json!("read_failed")));
    assert!(any("base64", &|c| c["want"].is_null()));
    assert!(any("base64", &|c| c["want"]
        .as_str()
        .is_some_and(|bytes| !bytes.is_empty())));
    assert!(any("meta", &|c| c["want"].is_null()));
    assert!(any("events", &|c| c["want"]["writes"][0][0] == json!("remove")));
    assert!(any("events", &|c| c["want"]["writes"][0][0] == json!("set")));
    assert!(any("size", &|c| !c["want"].as_array().unwrap().is_empty()));
}

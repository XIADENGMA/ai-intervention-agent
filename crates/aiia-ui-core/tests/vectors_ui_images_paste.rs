//! Replays `contract/vectors/ui_images_paste.json.gz`, recorded from `image-upload.js` by
//! `tools/golden/js/ui_images_paste.mjs`.
//!
//! A case is a clipboard, a time, and the answers that `addImageToList` gave. The recording holds
//! what the real paste handler did with them, in order: whether the event was cancelled, each file
//! it handed to `addImageToList`, the refresh of the strip and the line of the status bar. The
//! replay builds the same clipboard, asks `plan` what to do, and plays the same steps. A file from
//! the clipboard is named by its tag. A file made from a data URI is described by its name, type,
//! size, time and a checksum of its bytes.
//!
//! The second test replays `atob` on its own, because the paste stands on its rules.

mod common;

use std::sync::OnceLock;

use aiia_contract::vectors::{self, Replay};
use aiia_ui_core::i18n::Params;
use aiia_ui_core::image_rules::{
    ClipFile, ClipItem, Clipboard, MAX_DATA_URI_CHARS, Pasted, atob, clipboard_status, plan,
};
use common::{canon, cases, num, text};
use serde_json::{Value, json};

fn data() -> &'static Value {
    static DATA: OnceLock<Value> = OnceLock::new();
    DATA.get_or_init(|| vectors::load("ui_images_paste").expect("load vectors"))
}

/// The `t` of the recorder: the key, and the arguments in the order of their names.
fn say(key: &str, params: &Params) -> String {
    if params.is_empty() {
        return key.to_owned();
    }
    let inner: Vec<String> = params
        .iter()
        .map(|(name, value)| format!("{name}={}", value.to_js_string()))
        .collect();
    format!("{key}{{{}}}", inner.join(","))
}

/// A recorded text that is kept in pieces: a text, or a list of texts and of
/// `{"$repeat": [unit, n]}`.
fn expand(value: &Value) -> String {
    match value {
        Value::Array(parts) => parts.iter().map(expand).collect(),
        Value::Object(map) if map.contains_key("$repeat") => {
            let pair = &map["$repeat"];
            let times = pair[1].as_u64().expect("a count");
            text(&pair[0]).repeat(usize::try_from(times).expect("a count that fits"))
        }
        other => text(other),
    }
}

fn clipboard(value: &Value) -> Clipboard<String> {
    let items = cases(value, "items")
        .iter()
        .map(|item| {
            (!item.is_null()).then(|| ClipItem {
                kind: text(&item["kind"]),
                mime: text(&item["type"]),
                file: (!item["file"].is_null()).then(|| text(&item["file"]["tag"])),
            })
        })
        .collect();
    let files = cases(value, "files")
        .iter()
        .map(|file| {
            (!file.is_null()).then(|| ClipFile {
                mime: text(&file["type"]),
                file: text(&file["tag"]),
            })
        })
        .collect();
    Clipboard {
        items,
        files,
        html: expand(&value["html"]),
        plain: expand(&value["plain"]),
    }
}

/// FNV-1a over the bytes, as 16 hex digits. The recorder computes the same sum.
fn fnv1a(bytes: &[u8]) -> String {
    let mut hash: u64 = 0xcbf2_9ce4_8422_2325;
    for byte in bytes {
        hash ^= u64::from(*byte);
        hash = hash.wrapping_mul(0x0100_0000_01b3);
    }
    format!("{hash:016x}")
}

fn describe(file: &Pasted<String>) -> Value {
    match file {
        Pasted::File(tag) => json!({ "generated": false, "tag": tag }),
        Pasted::Decoded(made) => json!({
            "generated": true,
            "name": made.name,
            "type": made.mime,
            "size": made.bytes.len(),
            "lastModified": made.last_modified,
            "sum": fnv1a(&made.bytes),
        }),
    }
}

/// What the page does with a paste, in the order that it does it.
fn play(case: &Value) -> Value {
    let now = num(&case["now"]);
    let Some(plan) = plan(clipboard(&case["clip"]), now) else {
        return json!([]);
    };
    let answers: Vec<bool> = cases(case, "answers")
        .iter()
        .map(|answer| answer.as_bool().expect("a bool"))
        .collect();
    let mut effects = Vec::new();
    if plan.prevent_default {
        effects.push(json!(["preventDefault"]));
    }
    let mut added = 0;
    for (index, file) in plan.files.iter().enumerate() {
        let ok = answers.get(index).copied().unwrap_or(true);
        effects.push(json!(["add", describe(file), ok]));
        added += usize::from(ok);
    }
    effects.push(json!(["visibility"]));
    if let Some(status) = clipboard_status(added) {
        effects.push(json!([
            "status",
            say(status.key, &status.params),
            status.level.as_str()
        ]));
    }
    Value::Array(effects)
}

#[test]
fn a_paste_does_what_the_page_does_for_every_recorded_clipboard() {
    assert_eq!(
        data()["limit_units"].as_u64(),
        Some(MAX_DATA_URI_CHARS as u64),
        "the recorded limit is the one of the port"
    );
    let mut replay = Replay::new();
    for case in cases(data(), "cases") {
        replay.check(
            &text(&case["name"]),
            &case["clip"],
            &canon(&play(case)),
            &canon(&case["effects"]),
        );
    }
    assert!(cases(data(), "cases").len() > 400);
    replay.finish("ui_images_paste");
}

#[test]
fn atob_decodes_and_fails_where_the_browser_does() {
    let mut replay = Replay::new();
    for case in cases(data(), "atob") {
        let got = match atob(&text(&case["in"])) {
            Some(bytes) => {
                let hex: String = bytes.iter().map(|byte| format!("{byte:02x}")).collect();
                json!(hex)
            }
            None => Value::Null,
        };
        replay.check("atob", &case["in"], &got, &case["out"]);
    }
    assert!(cases(data(), "atob").len() > 400);
    replay.finish("ui_images_paste atob");
}

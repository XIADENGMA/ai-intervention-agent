//! Replays `contract/vectors/ui_settings_rules.json.gz`, recorded from `settings-manager.js` by
//! `tools/golden/js/ui_settings_rules.mjs`.
//!
//! The messages are compared as text that a `t` of the recorder shapes: `key{name=value,...}`. A
//! test that gets the key, an argument or the level wrong gets another text.
//!
//! The old object keeps keys that this port does not know (a hand-written copy in the browser may
//! hold any), so a recorded settings object is cut down to the 25 known keys before it is compared.
//! The other documented difference is the typed policy: the corpus holds no value of the wrong type,
//! so the replay does not meet it.
//!
//! The scripts over the two lists of rows are played against a small model of the page that asks
//! the module for every rule: which rows exist, what a button does, what is saved, where the focus
//! goes and what the view says.

mod common;

use std::sync::OnceLock;

use aiia_contract::vectors::{self, Replay};
use aiia_ui_core::jscompat;
use aiia_ui_core::settings_rules::{self as rules, Notice, Say, Settings, Spelling};
use common::{canon, cases, js_value};
use serde_json::{Map, Value, json};

fn data() -> &'static Value {
    static DATA: OnceLock<Value> = OnceLock::new();
    DATA.get_or_init(|| vectors::load("ui_settings_rules").expect("load vectors"))
}

fn str_of(value: &Value) -> &str {
    value.as_str().expect("a string")
}

fn is_undefined(value: &Value) -> bool {
    matches!(value, Value::Object(map) if map.len() == 1 && map.contains_key("$undefined"))
}

/// The `t` of the recorder: the key, and the arguments in the order of their names.
fn say_text(say: &Say) -> String {
    match say {
        Say::Text(text) => text.clone(),
        Say::Key { key, params } if params.is_empty() => (*key).to_owned(),
        Say::Key { key, params } => {
            let inner: Vec<String> = params
                .iter()
                .map(|(name, value)| format!("{name}={}", value.to_js_string()))
                .collect();
            format!("{key}{{{}}}", inner.join(","))
        }
    }
}

fn pair(notice: &Notice) -> Value {
    json!([say_text(&notice.say), notice.level.as_str()])
}

fn pairs(notices: &[Notice]) -> Value {
    Value::Array(notices.iter().map(pair).collect())
}

/// What the element shows for a message that `showStatus` was given: `textContent` takes `null` and
/// `undefined` as the empty text and anything else as its `String(value)`.
fn shown(message: &Value) -> Value {
    match message {
        Value::Null => json!(""),
        other if is_undefined(other) => json!(""),
        Value::Number(n) => json!(jscompat::number_to_string(n.as_f64().expect("f64"))),
        Value::Bool(flag) => json!(flag.to_string()),
        other => other.clone(),
    }
}

/// The recorded statuses as the page shows them.
fn recorded_statuses(statuses: &Value) -> Value {
    Value::Array(
        statuses
            .as_array()
            .expect("statuses")
            .iter()
            .map(|status| json!([shown(&status[0]), status[1]]))
            .collect(),
    )
}

/// A double as the recorder writes it.
fn enc_number(x: f64) -> Value {
    if x.is_nan() {
        json!({"$num": "NaN"})
    } else if x == f64::INFINITY {
        json!({"$num": "Infinity"})
    } else if x == f64::NEG_INFINITY {
        json!({"$num": "-Infinity"})
    } else if x == 0.0 && x.is_sign_negative() {
        json!({"$num": "-0"})
    } else {
        jscompat::json_number(x)
    }
}

/// The settings as the recorder writes them, which tags a volume that JSON cannot carry.
fn settings_enc(settings: &Settings) -> Value {
    let mut map = settings.to_json();
    map.insert("soundVolume".to_owned(), enc_number(settings.sound_volume));
    Value::Object(map)
}

fn known_keys() -> Vec<&'static str> {
    data()["known_keys"]
        .as_array()
        .expect("known keys")
        .iter()
        .map(str_of)
        .collect()
}

/// A recorded settings object cut down to the keys of this port, in their order.
fn known_only(settings: &Value) -> Value {
    let known = known_keys();
    match settings {
        Value::Object(map) => Value::Object(
            map.iter()
                .filter(|(key, _)| known.contains(&key.as_str()))
                .map(|(key, value)| (key.clone(), value.clone()))
                .collect(),
        ),
        other => other.clone(),
    }
}

/// The settings that the page held after `loadSettings` found only this text in the browser. The
/// server answered, but with no `config`.
fn settings_from_stored(stored: &str) -> Settings {
    Settings::load(Some(&json!({"status": "success"})), Some(stored))
}

/// What a fake `fetch` of the recorder gave.
struct Answer {
    response_ok: bool,
    /// The JSON of the answer. `None` for a call that threw and for an answer that had no JSON.
    body: Option<Value>,
    /// The message of the error that the call threw, if it threw.
    error: Option<String>,
}

fn answer(plan: &Value) -> Answer {
    let body = plan.get("body").cloned();
    match str_of(&plan["kind"]) {
        "ok" => Answer {
            response_ok: true,
            body,
            error: None,
        },
        "not_ok" => Answer {
            response_ok: false,
            body,
            error: None,
        },
        "throws" => Answer {
            response_ok: false,
            body: None,
            error: Some(
                plan.get("message")
                    .map_or("network down", str_of)
                    .to_owned(),
            ),
        },
        "bad_json" => Answer {
            response_ok: true,
            body: None,
            error: Some("bad json".to_owned()),
        },
        other => panic!("unknown plan {other}"),
    }
}

// --- the table, the limits, the defaults

#[test]
fn the_table_the_limits_and_the_defaults_are_those_of_the_page() {
    let mut replay = Replay::new();
    let options: Vec<Value> = rules::BARK_OPTIONS
        .iter()
        .map(|option| {
            json!({
                "key": option.key,
                "server": option.server,
                "id": option.id,
                "flag": option.flag,
                "send_on_test": option.send_on_test,
                "invalid": option.invalid,
            })
        })
        .collect();
    replay.check(
        "options",
        &json!("table"),
        &canon(&Value::Array(options)),
        &canon(&data()["options"]),
    );

    let lists: Map<String, Value> = rules::PromptKind::ALL
        .iter()
        .map(|kind| {
            let ids = kind.ids();
            (
                kind.name().to_owned(),
                json!({
                    "key": kind.key(),
                    "max": kind.max(),
                    "first": kind.first(),
                    "ids": {
                        "list": ids.list,
                        "empty": ids.empty,
                        "add": ids.add,
                        "count": ids.count,
                        "badge": ids.badge,
                    },
                }),
            )
        })
        .collect();
    let constants = json!({
        "levels": rules::LEVELS,
        "archive_modes": rules::ARCHIVE_MODES,
        "volume_min": rules::VOLUME_MIN,
        "volume_max": rules::VOLUME_MAX,
        "volume_default": rules::VOLUME_DEFAULT,
        "ttl_max": rules::TTL_MAX,
        "line_max": rules::LINE_MAX,
        "image_max": rules::IMAGE_MAX,
        "resubmit_modes": rules::RESUBMIT_MODES,
        "followups_max": rules::RESUBMIT_FOLLOWUPS_MAX,
        "presets_max": rules::SUFFIX_PRESETS_MAX,
        "text_max": rules::PROMPT_TEXT_MAX,
        "phase_max": rules::PRESET_PHASE_MAX,
        "label_max": rules::PRESET_LABEL_MAX,
        "lists": lists,
        "storage_key": rules::STORAGE_KEY,
    });
    replay.check(
        "constants",
        &json!("constants"),
        &canon(&constants),
        &canon(&data()["constants"]),
    );

    let defaults = Value::Object(Settings::default().to_json());
    replay.check(
        "defaults",
        &json!("defaults"),
        &canon(&defaults),
        &canon(&data()["defaults"]),
    );
    replay.finish("ui_settings_rules table");
}

// --- the readers

#[test]
fn every_bark_reader_reads_every_value_as_the_page_does() {
    let mut replay = Replay::new();
    for case in cases(data(), "readers") {
        let input = js_value(&case["input"]);
        let mut got = Map::new();
        for option in &rules::BARK_OPTIONS {
            let value = match option.read(&input) {
                Some(read) => read.to_json(),
                None => json!({"$undefined": true}),
            };
            got.insert(option.key.to_owned(), value);
        }
        replay.check(
            "bark readers",
            &case["input"],
            &canon(&Value::Object(got)),
            &canon(&case["outs"]),
        );
    }
    replay.finish("ui_settings_rules readers");
}

#[test]
fn a_blank_url_or_template_is_the_default_one() {
    let mut replay = Replay::new();
    for case in cases(data(), "urls") {
        let input = js_value(&case["input"]);
        let got = json!({
            "url": rules::url_or_default(&input),
            "template": rules::url_template_or_default(&input),
        });
        let want = json!({"url": case["url"], "template": case["template"]});
        replay.check("urls", &case["input"], &canon(&got), &canon(&want));
    }
    replay.finish("ui_settings_rules urls");
}

#[test]
fn the_options_are_read_from_either_spelling() {
    let mut replay = Replay::new();
    for case in cases(data(), "options_from") {
        let spelling = match str_of(&case["name"]) {
            "key" => Spelling::Page,
            "server" => Spelling::Server,
            other => panic!("unknown spelling {other}"),
        };
        let mut got = Map::new();
        rules::BarkOptions::from_json(&case["source"], spelling).write_json(&mut got);
        replay.check(
            "options from",
            &case["source"],
            &canon(&Value::Object(got)),
            &canon(&case["out"]),
        );
    }
    replay.finish("ui_settings_rules options_from");
}

// --- the settings object

#[test]
fn the_settings_come_from_the_server_then_the_saved_copy_then_the_defaults() {
    let mut replay = Replay::new();
    for case in cases(data(), "load") {
        let plan = &case["server"];
        let server = match str_of(&plan["kind"]) {
            "ok" => plan.get("body").cloned(),
            _ => None,
        };
        let stored = match &case["stored"] {
            Value::String(text) if case["get_throws"] != json!(true) => Some(text.as_str()),
            _ => None,
        };
        let settings = Settings::load(server.as_ref(), stored);
        replay.check(
            "load settings",
            &json!({"server": plan, "stored": case["stored"]}),
            &canon(&Value::Object(settings.to_json())),
            &canon(&known_only(&case["settings"])),
        );
    }
    replay.finish("ui_settings_rules load");
}

#[test]
fn the_notification_manager_gets_the_settings_with_the_volume_as_a_fraction() {
    let mut replay = Replay::new();
    for case in cases(data(), "apply") {
        let settings = settings_from_stored(str_of(&case["stored"]));
        let got = Value::Object(settings.notification_config().to_json());
        replay.check(
            "apply",
            &case["stored"],
            &canon(&got),
            &canon(&case["config"]),
        );
    }
    replay.finish("ui_settings_rules apply");
}

/// A box that was cleared or padded leaves its raw text in the settings.
fn with_raw_edit(settings: &mut Settings, edit: &Value) {
    let Value::Object(map) = edit else {
        return;
    };
    for (key, value) in map {
        let text = str_of(value).to_owned();
        settings.apply_edit(&match key.as_str() {
            "barkUrl" => rules::Edit::BarkUrl(text),
            "barkUrlTemplate" => rules::Edit::BarkUrlTemplate(text),
            "barkDeviceKey" => rules::Edit::BarkDeviceKey(text),
            "barkIcon" => rules::Edit::BarkIcon(text),
            "barkAction" => rules::Edit::BarkAction(text),
            other => panic!("unknown edit {other}"),
        });
    }
}

#[test]
fn the_body_of_a_save_has_the_blank_urls_and_the_options_read_again() {
    let mut replay = Replay::new();
    let known = known_keys();
    let loaded = cases(data(), "body")
        .iter()
        .map(|case| (case, &Value::Null));
    let edited = cases(data(), "body_raw")
        .iter()
        .map(|case| (case, &case["edit"]));
    for (case, edit) in loaded.chain(edited) {
        let mut settings = settings_from_stored(str_of(&case["stored"]));
        with_raw_edit(&mut settings, edit);
        let got = Value::Object(settings.backend_body());
        let input = json!({"stored": case["stored"], "edit": edit});
        replay.check(
            "backend body",
            &input,
            &canon(&got),
            &canon(&known_only(&case["body"])),
        );
        // The text is the same when the old object held no key of its own to send along.
        let keys: Vec<&str> = case["body"]
            .as_object()
            .expect("body")
            .keys()
            .map(String::as_str)
            .collect();
        if keys == known {
            replay.check(
                "backend text",
                &input,
                &Value::String(settings.backend_text()),
                &case["text"],
            );
        }
    }
    replay.finish("ui_settings_rules body");
}

#[test]
fn the_answer_to_a_save_says_what_the_page_says() {
    let mut replay = Replay::new();
    for case in cases(data(), "sync") {
        let answer = answer(&case["plan"]);
        let outcome = rules::sync_outcome(answer.response_ok, answer.body.as_ref());
        replay.check(
            "sync outcome",
            &case["plan"],
            &json!({"ok": outcome.ok, "persisted": outcome.persisted}),
            &case["outcome"],
        );
        let notices: Vec<Notice> = rules::sync_notice(outcome).into_iter().collect();
        replay.check(
            "sync notice",
            &case["plan"],
            &pairs(&notices),
            &recorded_statuses(&case["statuses"]),
        );
    }
    replay.finish("ui_settings_rules sync");
}

#[test]
fn a_reset_keeps_the_push_url_and_the_device_key() {
    let mut replay = Replay::new();
    for case in cases(data(), "reset") {
        let kept = match &case["stored"] {
            Value::String(text) => Some(settings_from_stored(text)),
            _ => None,
        };
        let confirm = case["confirm"] == json!(true);
        let (after, saved, updates, posted) = if confirm {
            let after = Settings::after_reset(kept.as_ref());
            let saved = json!([Value::Object(after.to_json())]);
            let updates = json!([Value::Object(after.notification_config().to_json())]);
            let posted = json!([Value::Object(after.backend_body())]);
            (after, saved, updates, posted)
        } else {
            let after = kept.clone().unwrap_or_default();
            (after, json!([]), json!([]), json!([]))
        };
        let got = json!({
            "settings": settings_enc(&after),
            "saved": saved,
            "updates": updates,
            "posted": posted,
        });
        let want = json!({
            "settings": known_only(&case["settings"]),
            "saved": case["saved"],
            "updates": case["updates"],
            "posted": case["posted"],
        });
        replay.check(
            "reset",
            &json!({"stored": case["stored"], "confirm": case["confirm"]}),
            &canon(&got),
            &canon(&want),
        );
    }
    replay.finish("ui_settings_rules reset");
}

/// What a test push shows and sends, from the settings and the plan of the answer.
fn test_push(settings: &Settings, plan: &Value) -> (Vec<Notice>, Vec<Value>) {
    let mut statuses = Vec::new();
    let mut posted = Vec::new();
    match settings.bark_test() {
        Err(notice) => statuses.push(notice),
        Ok(test) => {
            statuses.push(test.sending);
            posted.push(Value::Object(test.body));
            let answer = answer(plan);
            statuses.push(match (&answer.error, &answer.body) {
                (Some(reason), _) => rules::bark_test_failed(reason),
                (None, Some(body)) => rules::bark_test_outcome(answer.response_ok, body),
                (None, None) => panic!("an answer with no body"),
            });
        }
    }
    (statuses, posted)
}

#[test]
fn a_test_push_checks_the_settings_sends_the_options_and_says_how_it_went() {
    let mut replay = Replay::new();
    for case in cases(data(), "test_bark") {
        let settings = settings_from_stored(str_of(&case["stored"]));
        let (statuses, posted) = test_push(&settings, &case["plan"]);
        let got = json!({
            "statuses": pairs(&statuses),
            "posted": posted,
            "for_test": Value::Object(settings.bark.for_test_json()),
        });
        let want = json!({
            "statuses": recorded_statuses(&case["statuses"]),
            "posted": case["posted"],
            "for_test": case["for_test"],
        });
        replay.check(
            "test bark",
            &json!({"stored": case["stored"], "plan": case["plan"]}),
            &canon(&got),
            &canon(&want),
        );
    }
    replay.finish("ui_settings_rules test_bark");
}

#[test]
fn a_test_push_puts_the_default_url_in_place_of_a_blank_one() {
    let mut replay = Replay::new();
    let plan = json!({"kind": "ok", "body": {"status": "success", "message": "Bark sent"}});
    for case in cases(data(), "test_bark_raw") {
        let mut settings = settings_from_stored(str_of(&case["stored"]));
        with_raw_edit(&mut settings, &case["edit"]);
        let (statuses, posted) = test_push(&settings, &plan);
        let got = json!({"statuses": pairs(&statuses), "posted": posted});
        let want = json!({
            "statuses": recorded_statuses(&case["statuses"]),
            "posted": case["posted"],
        });
        replay.check(
            "test bark, raw edit",
            &json!({"stored": case["stored"], "edit": case["edit"]}),
            &canon(&got),
            &canon(&want),
        );
    }
    replay.finish("ui_settings_rules test_bark_raw");
}

#[test]
fn a_box_stores_what_the_server_would_keep() {
    let mut replay = Replay::new();
    for case in cases(data(), "events") {
        let before =
            Settings::from_object(case["before"].as_object().expect("before"), Spelling::Page);
        let id = str_of(&case["id"]);
        let checked = case["checked"] == json!(true);
        let value = str_of(&case["value"]);
        let mut after = before.clone();
        let mut statuses = Vec::new();
        let mut shown_value = value.to_owned();
        let mut updates = 0;
        let mut writes = 0;
        match rules::change_for_input(id, checked, value) {
            rules::Change::Ignored => {}
            rules::Change::Refused { warning } => statuses.extend(warning),
            rules::Change::Store { edit, rewrite } => {
                after.apply_edit(&edit);
                updates = 1;
                if let Some(text) = rewrite {
                    shown_value = text;
                    writes = 1;
                }
            }
        }
        let got = json!({
            "before": settings_enc(&before),
            "after": settings_enc(&after),
            "target_value": shown_value,
            "writes": writes,
            "statuses": pairs(&statuses),
            "updates": updates,
        });
        let want = json!({
            "before": case["before"],
            "after": case["after"],
            "target_value": case["target_value"],
            "writes": case["writes"],
            "statuses": recorded_statuses(&case["statuses"]),
            "updates": case["updates"],
        });
        replay.check(
            "change handler",
            &json!({"id": id, "checked": checked, "value": value}),
            &canon(&got),
            &canon(&want),
        );
    }
    replay.finish("ui_settings_rules events");
}

// --- the reply settings

/// A recorded value for the readers: `undefined` is `null`, which no reader tells apart.
fn reader_input(value: &Value) -> Value {
    if is_undefined(value) {
        Value::Null
    } else {
        value.clone()
    }
}

#[test]
fn the_reply_readers_keep_what_the_server_keeps() {
    let mut replay = Replay::new();
    for case in cases(data(), "prompt_readers") {
        let input = reader_input(&case["input"]);
        let presets: Vec<Value> = rules::read_presets(&input)
            .iter()
            .map(rules::Preset::to_json)
            .collect();
        let cut = match &input {
            Value::String(text) => json!([
                rules::cut(text, 5),
                rules::cut(text, rules::PROMPT_TEXT_MAX)
            ]),
            _ => Value::Null,
        };
        let got = json!({
            "mode": rules::read_mode(&input),
            "followups": rules::read_followups(&input),
            "presets": presets,
            "phase": rules::condition(&input, rules::PRESET_PHASE_MAX),
            "label": rules::condition(&input, rules::PRESET_LABEL_MAX),
            "cut": cut,
        });
        let want = json!({
            "mode": case["mode"],
            "followups": case["followups"],
            "presets": case["presets"],
            "phase": case["phase"],
            "label": case["label"],
            "cut": case["cut"],
        });
        replay.check(
            "prompt readers",
            &case["input"],
            &canon(&got),
            &canon(&want),
        );
    }
    replay.finish("ui_settings_rules prompt_readers");
}

/// The number of code points of a text, then the first three and the last three.
fn digest(text: &str) -> Value {
    let points: Vec<char> = text.chars().collect();
    let first: String = points.iter().take(3).collect();
    let last: String = points[points.len().saturating_sub(3)..].iter().collect();
    json!([points.len(), first, last])
}

#[test]
fn a_long_text_is_cut_at_a_hundred_thousand_code_points() {
    let mut replay = Replay::new();
    for case in cases(data(), "prompt_limits") {
        let unit = str_of(&case["unit"]);
        let tail = str_of(&case["tail"]);
        let count = usize::try_from(case["count"].as_u64().expect("count")).expect("count");
        let full = format!("{}{tail}", unit.repeat(count));
        let followups: Vec<Value> = rules::read_followups(&json!(["short", full]))
            .iter()
            .map(|text| digest(text))
            .collect();
        let preset: Vec<Value> = rules::read_presets(&json!([{
            "phase": full, "label": full, "suffix": full,
        }]))
        .iter()
        .map(|preset| {
            json!([
                digest(&preset.phase),
                digest(&preset.label),
                digest(&preset.suffix)
            ])
        })
        .collect();
        let got = json!({
            "cut_5": digest(&rules::cut(&full, 5)),
            "cut_max": digest(&rules::cut(&full, rules::PROMPT_TEXT_MAX)),
            "followups": followups,
            "preset": preset,
        });
        let want = json!({
            "cut_5": case["cut_5"],
            "cut_max": case["cut_max"],
            "followups": case["followups"],
            "preset": case["preset"],
        });
        replay.check(
            "prompt limits",
            &json!({"unit": unit, "count": count, "tail": tail}),
            &canon(&got),
            &canon(&want),
        );
    }
    replay.finish("ui_settings_rules prompt_limits");
}

#[test]
fn the_countdown_is_zero_or_between_ten_and_thirty_six_hundred() {
    let mut replay = Replay::new();
    for case in cases(data(), "countdown") {
        let got = match rules::normalize_countdown(&js_value(&case["raw"])) {
            Some(seconds) => json!(seconds),
            None => Value::Null,
        };
        replay.check(
            "countdown",
            &case["raw"],
            &canon(&got),
            &canon(&case["out"]),
        );
    }
    replay.finish("ui_settings_rules countdown");
}

#[test]
fn the_countdown_box_shows_what_the_server_keeps() {
    let mut replay = Replay::new();
    for case in cases(data(), "countdown_box") {
        let kept = match case["config"].get("frontend_countdown") {
            Some(Value::Number(n)) => n.as_f64(),
            _ => None,
        };
        let text = str_of(&case["text"]);
        let (value, writes, queued) = match rules::countdown_box(text, kept) {
            rules::CountdownBox::Restore { shown } => (shown, 1, json!([])),
            rules::CountdownBox::Save { value, rewrite } => (
                rewrite.clone().unwrap_or_else(|| text.to_owned()),
                u32::from(rewrite.is_some()),
                json!([{"frontend_countdown": value}]),
            ),
        };
        let got = json!({"value": value, "writes": writes, "queued": queued});
        let want =
            json!({"value": case["value"], "writes": case["writes"], "queued": case["queued"]});
        replay.check(
            "countdown box",
            &json!({"config": case["config"], "text": text}),
            &canon(&got),
            &canon(&want),
        );
    }
    replay.finish("ui_settings_rules countdown_box");
}

#[test]
fn the_mode_box_shows_the_mode_the_server_keeps() {
    let mut replay = Replay::new();
    for case in cases(data(), "mode_box") {
        let text = str_of(&case["text"]);
        let boxed = rules::mode_box(text);
        let got = json!({
            "value": if boxed.rewrite { boxed.value } else { text },
            "writes": u32::from(boxed.rewrite),
            "queued": [{"resubmit_mode": boxed.value}],
        });
        let want =
            json!({"value": case["value"], "writes": case["writes"], "queued": case["queued"]});
        replay.check("mode box", &case["text"], &canon(&got), &canon(&want));
    }
    replay.finish("ui_settings_rules mode_box");
}

#[test]
fn the_reply_settings_are_loaded_from_the_answer_of_the_server() {
    let mut replay = Replay::new();
    for case in cases(data(), "feedback_load") {
        let answer = answer(&case["plan"]);
        let config = rules::load_feedback(answer.response_ok, answer.body.as_ref());
        replay.check(
            "feedback load",
            &case["plan"],
            &canon(&Value::Object(config.to_json())),
            &canon(&case["out"]),
        );
    }
    replay.finish("ui_settings_rules feedback_load");
}

/// The update of the recorded body, built with the typed constructors and written again. A name or
/// a form of the value that the module gets wrong shows as a different body.
fn rebuilt_updates(updates: &Value) -> Map<String, Value> {
    let mut rebuilt = Map::new();
    let Value::Object(map) = updates else {
        return rebuilt;
    };
    if is_undefined(updates) {
        return rebuilt;
    }
    for (key, value) in map {
        let update = match key.as_str() {
            "frontend_countdown" => rules::FeedbackUpdate::Countdown(
                u32::try_from(value.as_u64().expect("seconds")).expect("seconds"),
            ),
            "resubmit_prompt" => rules::FeedbackUpdate::ResubmitPrompt(str_of(value).to_owned()),
            "prompt_suffix" => rules::FeedbackUpdate::PromptSuffix(str_of(value).to_owned()),
            "resubmit_mode" => rules::FeedbackUpdate::Mode(rules::read_mode(value)),
            "resubmit_followups" => rules::FeedbackUpdate::Followups(rules::read_followups(value)),
            "prompt_suffix_presets" => rules::FeedbackUpdate::Presets(rules::read_presets(value)),
            other => panic!("unknown update {other}"),
        };
        let (name, entry) = update.entry();
        rebuilt.insert(name.to_owned(), entry);
    }
    rebuilt
}

#[test]
fn a_save_of_the_reply_settings_is_taken_when_the_server_says_yes() {
    let mut replay = Replay::new();
    for case in cases(data(), "feedback_save") {
        let answer = answer(&case["plan"]);
        let updates = rebuilt_updates(&case["updates"]);
        let mut config = match &case["start"] {
            Value::Object(map) if !is_undefined(&case["start"]) => {
                rules::FeedbackConfig::from_map(map)
            }
            _ => rules::FeedbackConfig::default(),
        };
        let outcome = rules::feedback_save_outcome(answer.response_ok, answer.body.as_ref());
        if matches!(outcome, rules::FeedbackSave::Saved { .. }) {
            config.merge(&updates);
        }
        let notice = rules::feedback_save_notice(&outcome);
        let input =
            json!({"start": case["start"], "updates": case["updates"], "plan": case["plan"]});
        // The body that is sent is the update written again.
        let sent = if is_undefined(&case["updates"]) {
            Value::Object(Map::new())
        } else {
            case["updates"].clone()
        };
        replay.check(
            "feedback save body",
            &input,
            &canon(&Value::Object(updates)),
            &canon(&sent),
        );
        replay.check(
            "feedback save notice",
            &input,
            &pairs(&[notice]),
            &recorded_statuses(&case["statuses"]),
        );
        let got = Value::Object(config.to_json());
        if is_undefined(&case["start"]) {
            // The old page made a config of the updates alone. The typed one starts from the
            // defaults, so only the keys of the old object are compared.
            if let Value::Object(want) = &case["config"]
                && !is_undefined(&case["config"])
            {
                let part: Map<String, Value> = want
                    .keys()
                    .map(|key| (key.clone(), got[key.as_str()].clone()))
                    .collect();
                replay.check(
                    "feedback save config",
                    &input,
                    &canon(&Value::Object(part)),
                    &canon(&case["config"]),
                );
            }
        } else {
            replay.check(
                "feedback save config",
                &input,
                &canon(&got),
                &canon(&case["config"]),
            );
        }
    }
    replay.finish("ui_settings_rules feedback_save");
}

/// The answer of the second call, which the recorder gives when the reset sent no defaults.
fn reloaded() -> Value {
    json!({"status": "success", "config": {"frontend_countdown": 111, "resubmit_prompt": "reloaded"}})
}

#[test]
fn a_reset_of_the_reply_settings_takes_the_defaults_of_the_server() {
    let mut replay = Replay::new();
    for case in cases(data(), "feedback_reset") {
        let mut config = rules::FeedbackConfig {
            frontend_countdown: 5.0,
            resubmit_prompt: "mine".to_owned(),
            prompt_suffix: "mine".to_owned(),
            resubmit_followups: vec!["m".to_owned()],
            resubmit_mode: "rotate",
            prompt_suffix_presets: Vec::new(),
        };
        let mut statuses = Vec::new();
        let mut urls = Vec::new();
        if case["confirm"] == json!(true) {
            urls.push("/api/reset-feedback-config");
            let answer = answer(&case["plan"]);
            let outcome = rules::feedback_reset_outcome(answer.response_ok, answer.body.as_ref());
            if let rules::FeedbackReset::Done { defaults, .. } = &outcome {
                match defaults {
                    rules::ResetDefaults::Keys(keys) => config.merge(keys),
                    rules::ResetDefaults::Nothing => {}
                    rules::ResetDefaults::Reload => {
                        urls.push("/api/get-feedback-prompts");
                        config = rules::load_feedback(true, Some(&reloaded()));
                    }
                }
            }
            statuses.push(outcome.notice());
        }
        let got = json!({
            "config": Value::Object(config.to_json()),
            "statuses": pairs(&statuses),
            "urls": urls,
        });
        let want = json!({
            "config": case["config"],
            "statuses": recorded_statuses(&case["statuses"]),
            "urls": case["urls"],
        });
        replay.check(
            "feedback reset",
            &json!({"plan": case["plan"], "confirm": case["confirm"]}),
            &canon(&got),
            &canon(&want),
        );
    }
    replay.finish("ui_settings_rules feedback_reset");
}

// --- the two lists of rows

#[test]
fn a_row_says_its_number_in_its_title_and_in_its_buttons() {
    let mut replay = Replay::new();
    for case in cases(data(), "row_texts") {
        let kind = rules::PromptKind::from_name(str_of(&case["kind"])).expect("kind");
        let number = usize::try_from(case["number"].as_u64().expect("number")).expect("number");
        let texts = kind.row_texts(number);
        let got = json!({
            "title": say_text(&texts.title),
            "up": say_text(&texts.up),
            "down": say_text(&texts.down),
            "remove": say_text(&texts.remove),
        });
        replay.check(
            "row texts",
            &json!({"kind": case["kind"], "number": number}),
            &got,
            &case["texts"],
        );
    }
    replay.finish("ui_settings_rules row_texts");
}

/// The rows of a list as the boxes of the page hold them: one box for a sentence, three for a line
/// of the table.
struct Model {
    kind: rules::PromptKind,
    rows: Vec<Vec<String>>,
}

impl Model {
    fn box_count(&self) -> usize {
        match self.kind {
            rules::PromptKind::Followups => 1,
            rules::PromptKind::Presets => 3,
        }
    }

    fn field(&self, name: &str) -> usize {
        match (self.kind, name) {
            (rules::PromptKind::Followups, "text") | (rules::PromptKind::Presets, "phase") => 0,
            (rules::PromptKind::Presets, "label") => 1,
            (rules::PromptKind::Presets, "suffix") => 2,
            (_, other) => panic!("no box {other}"),
        }
    }

    /// `_promptRowValues`.
    fn values(&self) -> Value {
        Value::Array(
            self.rows
                .iter()
                .map(|row| match self.kind {
                    rules::PromptKind::Followups => json!(row[0]),
                    rules::PromptKind::Presets => {
                        json!({"phase": row[0], "label": row[1], "suffix": row[2]})
                    }
                })
                .collect(),
        )
    }

    /// `_savePromptList`: the update that is queued.
    fn update(&self) -> Value {
        let update = match self.kind {
            rules::PromptKind::Followups => rules::FeedbackUpdate::Followups(
                rules::followups_from_boxes(self.rows.iter().map(|row| row[0].as_str())),
            ),
            rules::PromptKind::Presets => {
                rules::FeedbackUpdate::Presets(rules::presets_from_boxes(
                    self.rows
                        .iter()
                        .map(|row| [row[0].as_str(), row[1].as_str(), row[2].as_str()]),
                ))
            }
        };
        Value::Object(update.to_json())
    }

    /// `_fillPromptList(kind, spec.read(values))`.
    fn fill(&mut self, values: &Value) {
        self.rows = match self.kind {
            rules::PromptKind::Followups => rules::read_followups(values)
                .into_iter()
                .map(|text| vec![text])
                .collect(),
            rules::PromptKind::Presets => rules::read_presets(values)
                .into_iter()
                .map(|preset| vec![preset.phase, preset.label, preset.suffix])
                .collect(),
        };
    }

    /// `_syncPromptList`, as the recorder writes it.
    fn view(&self) -> Value {
        let view = rules::list_view(self.kind, self.rows.len());
        let rows: Vec<Value> = view
            .rows
            .iter()
            .map(|row| {
                json!([
                    say_text(&row.texts.title),
                    row.up_disabled.to_string(),
                    row.down_disabled.to_string(),
                ])
            })
            .collect();
        json!({
            "rows": rows,
            "count": say_text(&view.count),
            "empty_hidden": view.empty_hidden,
            "add_disabled": view.add_disabled,
            "badge": view.badge,
            "badge_hidden": view.badge_hidden,
        })
    }
}

fn focus_json(focus: rules::Focus) -> Value {
    match focus {
        rules::Focus::Add => json!({"kind": "add"}),
        rules::Focus::FirstBox(row) => json!({"kind": "box", "row": row, "order": 0}),
        rules::Focus::Button { row, action } => {
            json!({"kind": "button", "row": row, "action": action.name()})
        }
    }
}

fn index_of(value: &Value) -> usize {
    usize::try_from(value.as_u64().expect("an index")).expect("an index")
}

#[test]
fn the_two_lists_add_move_and_remove_rows_as_the_page_does() {
    let mut replay = Replay::new();
    for case in cases(data(), "lists") {
        let kind = rules::PromptKind::from_name(str_of(&case["kind"])).expect("kind");
        let mut model = Model {
            kind,
            rows: Vec::new(),
        };
        for (number, step) in case["steps"].as_array().expect("steps").iter().enumerate() {
            let op = &step["op"];
            let mut saved = Vec::new();
            let mut focus = Vec::new();
            let mut rewrote = None;
            match str_of(&op["op"]) {
                "fill" => model.fill(&op["values"]),
                "add" => {
                    if kind.can_add(model.rows.len()) {
                        focus.push(focus_json(rules::Focus::FirstBox(model.rows.len())));
                        model.rows.push(vec![String::new(); model.box_count()]);
                    }
                }
                "type" => {
                    let (row, field) = (index_of(&op["row"]), model.field(str_of(&op["field"])));
                    model.rows[row][field] = str_of(&op["text"]).to_owned();
                    saved.push(model.update());
                }
                "leave" => {
                    let name = str_of(&op["field"]);
                    let (row, field) = (index_of(&op["row"]), model.field(name));
                    let max = if name == "phase" {
                        rules::PRESET_PHASE_MAX
                    } else {
                        rules::PRESET_LABEL_MAX
                    };
                    let typed = str_of(&op["text"]);
                    let kept = rules::leave_condition_box(typed, max);
                    rewrote = Some(kept.is_some());
                    model.rows[row][field] = kept.unwrap_or_else(|| typed.to_owned());
                    saved.push(model.update());
                }
                "act" => {
                    let action =
                        rules::RowAction::from_name(str_of(&op["action"])).expect("action");
                    if let Some(acted) = rules::act(model.rows.len(), index_of(&op["row"]), action)
                    {
                        match acted.order {
                            rules::Order::Remove { index } => {
                                model.rows.remove(index);
                            }
                            rules::Order::Move { from, to } => {
                                let row = model.rows.remove(from);
                                model.rows.insert(to, row);
                            }
                        }
                        saved.push(model.update());
                        focus.push(focus_json(acted.focus));
                    }
                }
                other => panic!("unknown op {other}"),
            }
            let got = json!({
                "rewrote": rewrote,
                "values": model.values(),
                "saved": saved,
                "focus": focus,
                "view": model.view(),
            });
            let want = json!({
                "rewrote": step["rewrote"],
                "values": step["values"],
                "saved": step["saved"],
                "focus": step["focus"],
                "view": step["view"],
            });
            replay.check(
                "list step",
                &json!({"kind": case["kind"], "step": number, "op": op}),
                &canon(&got),
                &canon(&want),
            );
        }
    }
    replay.finish("ui_settings_rules lists");
}

/// Not from the recording. The page never presses a button of a row that is not in the list, so
/// the recording has no such case. The rule of this port is that the call then does nothing.
#[test]
fn a_row_that_is_not_in_the_list_does_nothing() {
    for action in rules::RowAction::ALL {
        assert_eq!(rules::act(0, 0, action), None);
        assert_eq!(rules::act(3, 3, action), None);
        assert_eq!(rules::act(3, 100, action), None);
    }
}

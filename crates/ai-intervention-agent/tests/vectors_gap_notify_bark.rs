//! Replays `contract/vectors/gap_notify_bark.json.gz`, recorded from the tables of
//! `tests/test_bark_options_r1095.py` by `tools/golden/vectors/gap_notify_bark.py`.
//!
//! Every test names the Python tests that it locks. The replay compares each result with the
//! baseline, and then makes the assertions that the Python tests make on the same result, with
//! a Rust port of the byte model of the Python file (`go_json`, `apns_payload_size`,
//! `budget_size`).
//!
//! A number that JSON cannot carry is written in the vector as `{"$number": ...}` or
//! `{"$int": ...}`. A Rust value cannot hold it either. Through a config file it arrives as
//! `null`, and over the wire a request that carries it is refused whole (decision D1). Both
//! halves are tested below.

mod gap_notify_support;

use std::collections::HashMap;
use std::sync::Arc;
use std::time::Duration;

use ai_intervention_agent::clock::SystemClock;
use ai_intervention_agent::config::NotificationConfig;
use ai_intervention_agent::notify::bark_options as bark;
use ai_intervention_agent::notify::models::{
    NotificationEvent, NotificationTrigger, NotificationType,
};
use ai_intervention_agent::notify::providers::NotificationProvider;
use ai_intervention_agent::notify::providers::bark::BarkNotificationProvider;
use ai_intervention_agent::notify::settings::SettingsHandle;
use aiia_contract::fake_bark::FakeBark;
use aiia_contract::vectors::{self, Replay};
use gap_notify_support::Rig;
use serde_json::{Map, Value, json};

const APNS_LIMIT: usize = 4096;
const BASE_FIELDS: [&str; 3] = ["title", "body", "device_key"];
const ELLIPSIS: char = '\u{2026}';

fn list<'a>(data: &'a Value, name: &str) -> &'a [Value] {
    data[name]
        .as_array()
        .unwrap_or_else(|| panic!("vector set {name} is missing"))
}

fn object(value: &Value) -> Map<String, Value> {
    value.as_object().cloned().unwrap_or_default()
}

fn text(value: &Value) -> &str {
    value.as_str().expect("a string in the vector")
}

fn is_tag(value: &Value) -> bool {
    value.as_object().is_some_and(|map| {
        map.len() == 1 && (map.contains_key("$number") || map.contains_key("$int"))
    })
}

/// The value as a Rust program can hold it: a tagged number becomes `null`, which is what a
/// config file gives for `nan` and `inf`.
fn plain(value: &Value) -> Value {
    match value {
        tag if is_tag(tag) => Value::Null,
        Value::Array(items) => Value::Array(items.iter().map(plain).collect()),
        Value::Object(map) => Value::Object(
            map.iter()
                .map(|(key, item)| (key.clone(), plain(item)))
                .collect(),
        ),
        other => other.clone(),
    }
}

/// The value as JSON text, a tagged number written as the literal that Python's `json` accepts.
fn raw_json(value: &Value) -> String {
    match value {
        Value::Object(map) if is_tag(value) => {
            if let Some(kind) = map.get("$number").and_then(Value::as_str) {
                match kind {
                    "inf" => "Infinity".to_owned(),
                    "-inf" => "-Infinity".to_owned(),
                    _ => "NaN".to_owned(),
                }
            } else {
                text(&map["$int"]).to_owned()
            }
        }
        Value::Object(map) => {
            let members: Vec<String> = map
                .iter()
                .map(|(key, item)| format!("{}:{}", json!(key), raw_json(item)))
                .collect();
            format!("{{{}}}", members.join(","))
        }
        Value::Array(items) => {
            let members: Vec<String> = items.iter().map(raw_json).collect();
            format!("[{}]", members.join(","))
        }
        other => other.to_string(),
    }
}

// The size model of the Python file.

/// Go's `json.Marshal`: compact, with `<`, `>`, `&`, U+2028 and U+2029 written as `\uXXXX`.
fn go_json(value: &Value) -> String {
    let mut written = serde_json::to_string(value).expect("a value is JSON");
    for escaped in ['<', '>', '&', '\u{2028}', '\u{2029}'] {
        written = written.replace(escaped, &format!("\\u{:04x}", u32::from(escaped)));
    }
    written
}

fn python_str(value: &Value) -> String {
    match value {
        Value::String(text) => text.clone(),
        Value::Number(number) => number.to_string(),
        other => panic!("the body holds a value that the model has no text for: {other}"),
    }
}

/// The bytes of the payload that bark-server sends to APNs for `request`.
fn apns_payload_size(request: &Map<String, Value>) -> usize {
    let field = |name: &str| request.get(name).cloned().unwrap_or_else(|| json!(""));
    let mut sound = request
        .get("sound")
        .and_then(Value::as_str)
        .unwrap_or("1107")
        .to_owned();
    if request.contains_key("sound") && !sound.ends_with(".caf") {
        sound.push_str(".caf");
    }
    let mut aps = json!({
        "alert": {"title": field("title"), "subtitle": field("subtitle"), "body": field("body")},
        "category": "myNotificationCategory",
        "mutable-content": 1,
        "sound": sound,
    });
    if let Some(group) = request.get("group") {
        aps["thread-id"] = group.clone();
    }
    let mut whole = Map::new();
    whole.insert("aps".to_owned(), aps);
    for (key, value) in request {
        if !["device_key", "subtitle", "title", "body", "sound"].contains(&key.as_str()) {
            whole.insert(key.to_lowercase(), json!(python_str(value)));
        }
    }
    go_json(&Value::Object(whole)).len()
}

/// What `BARK_PAYLOAD_BUDGET` counts: the request as Go writes it, and `group` a second time.
fn budget_size(request: &Map<String, Value>) -> usize {
    let twice = request
        .get("group")
        .filter(|group| group.is_string())
        .map_or(0, |group| go_json(group).len());
    go_json(&Value::Object(request.clone())).len() + twice
}

fn chars(text: &str) -> usize {
    text.chars().count()
}

fn summary_of(prompt: &str) -> String {
    let head: String = prompt.chars().take(100).collect();
    if chars(prompt) > 100 {
        format!("{head}...")
    } else {
        head
    }
}

// A. The normalisers.

/// `test_the_table`, `test_normalising_twice_changes_nothing`,
/// `test_the_registered_normaliser_is_the_one_the_table_tests`,
/// `test_the_default_is_a_fixed_point_of_its_normaliser`, `test_the_tables_cover_every_setting`
/// and `test_the_levels_and_archive_modes_are_what_bark_knows`.
#[test]
fn the_tables_of_the_normalisers_match_python() {
    let data = vectors::load("gap_notify_bark").expect("load vectors");
    let mut replay = Replay::new();
    for case in list(&data, "table") {
        let key = text(&case["key"]);
        let input = plain(&case["in"]);
        let got = bark::normalize_option(key, &input).expect("a setting of this name");
        replay.check(key, &case["in"], &got, &case["out"]);
        let again = bark::normalize_option(key, &got).expect("a setting of this name");
        replay.check("twice", &case["in"], &again, &got);
    }
    for case in list(&data, "default_fixed_point") {
        let key = text(&case["key"]);
        let got = bark::normalize_option(key, &case["default"]).expect("a setting of this name");
        replay.check("fixed point", &case["key"], &got, &case["out"]);
        assert_eq!(got, case["default"], "{key}");
    }
    replay.finish("gap_notify_bark table");

    let keys = &data["keys"];
    let mut have: Vec<&str> = bark::OPTION_KEYS.to_vec();
    have.sort_unstable();
    assert_eq!(keys["tables"], json!(have));
    assert_eq!(keys["normalizers"], json!(have));
    let defaults = keys["defaults"].as_object().expect("defaults");
    let mut named: Vec<&str> = defaults.keys().map(String::as_str).collect();
    named.sort_unstable();
    assert_eq!(named, have);
    for key in bark::OPTION_KEYS {
        assert_eq!(
            bark::default_option(key).as_ref(),
            defaults.get(key),
            "{key}"
        );
    }
    assert_eq!(keys["levels"], json!(bark::BARK_LEVELS));
    assert_eq!(keys["archive_modes"], json!(bark::BARK_ARCHIVE_MODES));
}

// B. What a REST caller may send.

/// `test_it_is_listed`, `test_a_value_that_can_be_read_is_not`, `test_the_defaults_are_usable`,
/// `test_every_setting_has_a_value_that_is_unusable`,
/// `test_each_name_is_listed_once_in_the_order_given` and
/// `test_a_name_that_is_no_option_is_left_to_the_caller`.
#[test]
fn the_values_a_caller_may_not_send_are_named_as_python_names_them() {
    let data = vectors::load("gap_notify_bark").expect("load vectors");
    let mut replay = Replay::new();
    let mut unusable_names = std::collections::BTreeSet::new();
    for case in list(&data, "unusable") {
        let values = object(&case["in"]);
        let got = json!(bark::unusable_option_fields(&values));
        replay.check(text(&case["kind"]), &case["in"], &got, &case["out"]);
        let names: Vec<&String> = values.keys().collect();
        match text(&case["kind"]) {
            "unusable" => {
                assert_eq!(got, json!(names), "{values:?}");
                unusable_names.extend(values.keys().cloned());
            }
            "usable" | "defaults" | "not_options" => assert_eq!(got, json!([]), "{values:?}"),
            _ => {}
        }
    }
    replay.finish("gap_notify_bark unusable");
    for case in list(&data, "unusable_non_json") {
        unusable_names.extend(object(&case["in"]).keys().cloned());
    }
    let mut every: Vec<String> = unusable_names.into_iter().collect();
    every.sort();
    let mut options: Vec<String> = bark::OPTION_KEYS
        .iter()
        .map(|key| (*key).to_owned())
        .collect();
    options.sort();
    assert_eq!(every, options);
}

/// `test_what_the_file_would_turn_into_the_default_the_routes_refuse`: one rule decides both, a
/// text is refused exactly when reading it gives up and takes the default.
#[test]
fn the_routes_refuse_what_the_file_would_turn_into_the_default() {
    let data = vectors::load("gap_notify_bark").expect("load vectors");
    let mut replay = Replay::new();
    for case in list(&data, "file_rule") {
        let key = text(&case["key"]);
        let value = text(&case["in"]);
        let normalized = bark::normalize_option(key, &json!(value)).expect("a setting");
        let default = bark::default_option(key).expect("a default");
        let default_text = default.as_str().expect("a text default").to_lowercase();
        let gave_up = normalized == default
            && !["", default_text.as_str()].contains(&value.trim().to_lowercase().as_str());
        let mut one = Map::new();
        one.insert(key.to_owned(), json!(value));
        let listed = bark::unusable_option_fields(&one)
            .iter()
            .any(|name| name == key);
        assert_eq!(listed, gave_up, "{key} {value:?}");
        replay.check(
            "file rule",
            &case["in"],
            &json!({"listed": listed, "normalized": normalized}),
            &json!({"listed": case["listed"], "normalized": case["normalized"]}),
        );
    }
    replay.finish("gap_notify_bark file rule");
}

/// `test_unreadable_values_in_the_config_are_the_defaults_not_a_failure`,
/// `test_payload_options_is_empty_for_the_defaults_and_only_then`.
#[test]
fn a_config_that_cannot_be_read_pushes_the_defaults() {
    let data = vectors::load("gap_notify_bark").expect("load vectors");
    let mut replay = Replay::new();
    for case in list(&data, "payload") {
        let got = Value::Object(bark::payload_options(&object(&case["config"])));
        replay.check(text(&case["name"]), &case["config"], &got, &case["out"]);
    }
    replay.finish("gap_notify_bark payload");
}

/// `test_it_is_listed[bark_volume: inf]` and `test_it_is_listed[bark_ttl: nan]`: Python names the
/// field in a 400. A JSON body that carries the number is refused whole by decision D1, so the
/// answer is a 400 of another kind and nothing changes.
#[tokio::test]
async fn a_number_json_cannot_hold_is_refused_whole_by_decision_d1() {
    let data = vectors::load("gap_notify_bark").expect("load vectors");
    let cases = list(&data, "unusable_non_json");
    assert!(!cases.is_empty());
    for case in cases {
        let rig = Rig::in_memory();
        let before = rig.everything();
        let answer = rig
            .post_text("/api/update-notification-config", &raw_json(&case["in"]))
            .await;
        assert_eq!(answer.status, 400, "{}", answer.text);
        assert_eq!(
            answer.json()["error"],
            json!("invalid_json"),
            "{}",
            answer.text
        );
        assert_eq!(rig.everything(), before);
    }
}

// C, D and E. What the provider sends.

fn config_with(url: &str, settings: &Value) -> NotificationConfig {
    let Value::Object(mut map) =
        serde_json::to_value(NotificationConfig::default()).expect("the config is JSON")
    else {
        panic!("a config is an object");
    };
    map.insert("bark_enabled".to_owned(), json!(true));
    map.insert("bark_url".to_owned(), json!(url));
    map.insert("bark_device_key".to_owned(), json!("KEY"));
    map.insert("bark_icon".to_owned(), json!(""));
    map.insert("bark_action".to_owned(), json!("none"));
    map.insert("bark_url_template".to_owned(), json!(""));
    for (key, value) in settings.as_object().expect("settings are an object") {
        map.insert(key.clone(), value.clone());
    }
    serde_json::from_value(Value::Object(map)).expect("typed settings")
}

/// The real provider and a capture server: what `push` of the Python file does with a recording
/// session.
struct Wire {
    server: FakeBark,
    url: String,
    settings: SettingsHandle,
    provider: BarkNotificationProvider,
    sent: usize,
}

impl Wire {
    fn start() -> Self {
        let server = FakeBark::start(Vec::new()).expect("a capture server");
        let url = format!("{}/push", server.base_url());
        let settings = SettingsHandle::new(config_with(&url, &json!({})));
        let provider =
            BarkNotificationProvider::new(settings.clone(), Arc::new(SystemClock::new()));
        Self {
            server,
            url,
            settings,
            provider,
            sent: 0,
        }
    }

    /// The body, and the text the server read.
    async fn push(
        &mut self,
        settings: &Value,
        metadata: &Value,
        message: &str,
        title: &str,
    ) -> (Map<String, Value>, String) {
        self.settings.replace(config_with(&self.url, settings));
        let mut event = NotificationEvent::new(
            "ev1",
            title,
            message,
            NotificationTrigger::Immediate,
            1_700_000_000.0,
        );
        event.types = vec![NotificationType::Bark];
        event.metadata = object(metadata);
        let delivery = self
            .provider
            .send(&event)
            .await
            .expect("the channel answers");
        assert!(delivery.ok, "the push of {settings} was not sent");
        self.sent += 1;
        let seen = self.server.wait_for(self.sent, Duration::from_secs(20));
        assert_eq!(seen.len(), self.sent, "the server did not see the push");
        let raw = seen[self.sent - 1].body.clone();
        let body: Value = serde_json::from_str(&raw).expect("the push is JSON");
        (object(&body), raw)
    }
}

fn extras(body: &Map<String, Value>) -> Map<String, Value> {
    body.iter()
        .filter(|(key, _)| !BASE_FIELDS.contains(&key.as_str()))
        .map(|(key, value)| (key.clone(), value.clone()))
        .collect()
}

fn markdown_of(body: &Map<String, Value>) -> &str {
    body.get("markdown")
        .and_then(Value::as_str)
        .expect("the body has markdown")
}

/// The assertions that the Python tests make on one body, taken from the `expect` of the case.
fn verify(name: &str, body: &Map<String, Value>, case: &Value) {
    let expect = &case["expect"];
    for (key, want) in expect["has"].as_object().into_iter().flatten() {
        assert_eq!(body.get(key), Some(want), "{name}: {key}");
    }
    for key in expect["absent"].as_array().into_iter().flatten() {
        assert!(
            !body.contains_key(text(key)),
            "{name}: {key} must be absent"
        );
    }
    if let Some(want) = expect["extras"].as_object() {
        assert_eq!(&extras(body), want, "{name}");
    }
    if let Some(keys) = expect["extras_keys"].as_array() {
        let mut got: Vec<String> = extras(body).keys().cloned().collect();
        let mut want: Vec<String> = keys.iter().map(|key| text(key).to_owned()).collect();
        got.sort();
        want.sort();
        assert_eq!(got, want, "{name}");
    }
    if expect["base"].as_bool() == Some(true) {
        let base: Map<String, Value> = BASE_FIELDS
            .iter()
            .map(|key| ((*key).to_owned(), body[*key].clone()))
            .collect();
        assert_eq!(
            Value::Object(base),
            json!({"title": "Title", "body": "Message", "device_key": "KEY"}),
            "{name}"
        );
    }
    for (key, kind) in expect["types"].as_object().into_iter().flatten() {
        let ok = match text(kind) {
            "str" => body[key].is_string(),
            _ => body[key].is_i64() || body[key].is_u64(),
        };
        assert!(ok, "{name}: {key} has the wrong wire type: {}", body[key]);
    }
    if let Some(prefix) = expect["markdown_prefix"].as_str() {
        assert!(markdown_of(body).starts_with(prefix), "{name}");
    }
    for (key, tail) in expect["suffix"].as_object().into_iter().flatten() {
        let value = body[key].as_str().expect("a text field");
        assert!(value.ends_with(text(tail)), "{name}: {key}");
    }
    let full = case["metadata"][bark::BARK_FULL_MESSAGE_KEY]
        .as_str()
        .unwrap_or_default();
    for check in expect["checks"].as_array().into_iter().flatten() {
        match text(check) {
            "has_markdown" => assert!(body.contains_key("markdown"), "{name}"),
            "fits_apns" => assert!(apns_payload_size(body) <= APNS_LIMIT, "{name}"),
            "fills_budget" => {
                let size = budget_size(body);
                assert!(
                    bark::BARK_PAYLOAD_BUDGET - 16 < size && size <= bark::BARK_PAYLOAD_BUDGET,
                    "{name}: {size}"
                );
            }
            "markdown_is_prompt_start" => {
                let markdown = markdown_of(body);
                let kept = markdown.strip_suffix(ELLIPSIS).unwrap_or(markdown);
                assert!(full.trim().starts_with(kept), "{name}");
                assert!(
                    markdown == full.trim() || markdown.ends_with(ELLIPSIS),
                    "{name}"
                );
            }
            "markdown_whole_chars" => {
                let markdown = markdown_of(body);
                let kept = markdown.strip_suffix(ELLIPSIS).expect("a cut markdown");
                let unit = full.chars().next().expect("a prompt");
                assert!(kept.chars().all(|ch| ch == unit), "{name}");
            }
            other => panic!("the vector names a check that this replay lacks: {other}"),
        }
    }
}

/// `TestThePushCarriesTheSettings`, `TestTheEventMayStillAskForItself`,
/// `TestThePushFitsWhatAppleAccepts` (all but the two sweeps) and `test_no_setting_is_dead`.
#[tokio::test]
async fn the_push_is_the_body_that_python_sends() {
    let data = vectors::load("gap_notify_bark").expect("load vectors");
    let mut wire = Wire::start();
    let mut replay = Replay::new();
    let mut bodies: HashMap<String, Map<String, Value>> = HashMap::new();
    for case in list(&data, "push") {
        let name = text(&case["name"]).to_owned();
        let (body, raw) = wire
            .push(
                &case["settings"],
                &case["metadata"],
                text(&case["message"]),
                text(&case["title"]),
            )
            .await;
        replay.check(
            &name,
            &json!([case["settings"], case["metadata"]]),
            &Value::Object(body.clone()),
            &case["out"],
        );
        verify(&name, &body, case);
        if name == "defaults" {
            assert_eq!(
                raw,
                text(&data["defaults_raw"]),
                "the defaults are the three fields, in this order"
            );
        }
        bodies.insert(name, body);
    }
    replay.finish("gap_notify_bark push");

    // test_a_config_without_the_options_is_the_defaults
    assert_eq!(bodies["defaults as settings"], bodies["defaults"]);
    // test_no_setting_is_dead, test_the_alternatives_cover_every_setting
    for key in bark::OPTION_KEYS {
        assert_ne!(
            bodies[&format!("alternative: {key}")],
            bodies[&format!("reference: {key}")],
            "{key}"
        );
    }
    // test_a_character_that_go_writes_in_six_bytes_costs_six
    let plain_len = chars(markdown_of(&bodies["go six bytes: a"]));
    let html_len = chars(markdown_of(&bodies["go six bytes: <"]));
    assert!(html_len < plain_len);
    assert!(html_len * 6 <= plain_len + 6);
    // test_a_group_counts_twice
    let without = chars(markdown_of(&bodies["group counts twice: without"]));
    let with_group = chars(markdown_of(&bodies["group counts twice: with"]));
    assert!(with_group < without);
    assert!(without - with_group >= 1200);
    // test_the_budget_leaves_room_below_the_limit
    let worst = bodies
        .iter()
        .filter(|(name, _)| name.starts_with("hostile with the longest others: "))
        .map(|(_, body)| apns_payload_size(body))
        .max()
        .expect("the hostile prompts");
    assert!(worst <= bark::BARK_PAYLOAD_BUDGET + 200, "{worst}");
    const { assert!(bark::BARK_PAYLOAD_BUDGET + 200 < APNS_LIMIT) };
}

/// `test_the_markdown_is_sent_exactly_when_the_summary_fits_in_what_is_left` and
/// `test_the_point_itself_and_the_byte_on_each_side_of_it`: the room is the budget less the push
/// without markdown, and the markdown goes out exactly when the summary fits in it.
#[tokio::test]
async fn the_markdown_is_sent_exactly_when_the_summary_fits_in_what_is_left() {
    let data = vectors::load("gap_notify_bark").expect("load vectors");
    let summary_bytes = data["summary_bytes"].as_i64().expect("the summary size");
    let prompt = "<".repeat(5000);
    let full: String = prompt.chars().take(bark::BARK_FULL_MESSAGE_MAX).collect();
    let metadata = json!({"task_id": "t1", bark::BARK_FULL_MESSAGE_KEY: full});
    let message = summary_of(&prompt);
    let marker = r#","markdown":"""#.len();
    let mut wire = Wire::start();
    let mut replay = Replay::new();
    let mut sent_by_crowd: HashMap<String, (usize, usize)> = HashMap::new();
    for case in list(&data, "sweep") {
        let length = usize::try_from(case["length"].as_u64().expect("length")).expect("length");
        let mut settings = object(&case["extra"]);
        settings.insert(
            "bark_image".to_owned(),
            json!(format!("https://i.test/{}", "a".repeat(length - 15))),
        );
        let without = wire
            .push(
                &Value::Object(settings.clone()),
                &metadata,
                &message,
                "Title",
            )
            .await
            .0;
        settings.insert("bark_markdown".to_owned(), json!(true));
        let with = wire
            .push(&Value::Object(settings), &metadata, &message, "Title")
            .await
            .0;
        let room = i64::try_from(bark::BARK_PAYLOAD_BUDGET).expect("budget")
            - i64::try_from(budget_size(&without)).expect("size")
            - i64::try_from(marker).expect("marker");
        let sent = with.contains_key("markdown");
        replay.check(
            text(&case["kind"]),
            &json!([case["crowd"], case["length"]]),
            &json!({"sent": sent, "room": room}),
            &json!({"sent": case["sent"], "room": case["room"]}),
        );
        assert_eq!(sent, room >= summary_bytes, "{} {length}", case["crowd"]);
        if case["kind"] == json!("sweep") {
            let counts = sent_by_crowd
                .entry(text(&case["crowd"]).to_owned())
                .or_default();
            counts.0 += usize::from(sent);
            counts.1 += 1;
        }
    }
    replay.finish("gap_notify_bark sweep");
    assert_eq!(sent_by_crowd.len(), 2);
    for (crowd, (sent, all)) in sent_by_crowd {
        assert!(
            0 < sent && sent < all,
            "{crowd}: the sweep must cross the point"
        );
    }
}

/// `test_a_markdown_that_cannot_hold_the_summary_is_not_sent`: the rule holds at every point of
/// the room, here for a prompt in Chinese and an image address that grows.
#[tokio::test]
async fn a_markdown_that_cannot_hold_the_summary_is_not_sent() {
    let data = vectors::load("gap_notify_bark").expect("load vectors");
    let chinese = list(&data, "push")
        .iter()
        .find(|case| case["name"] == json!("hostile alone: chinese"))
        .expect("the chinese prompt");
    let mut wire = Wire::start();
    let mut replay = Replay::new();
    for case in list(&data, "image_sweep") {
        let mut settings = object(&case["settings"]);
        settings.insert("bark_markdown".to_owned(), json!(true));
        let (body, _) = wire
            .push(
                &Value::Object(settings),
                &chinese["metadata"],
                text(&chinese["message"]),
                "Title",
            )
            .await;
        replay.check(
            "image sweep",
            &case["image_length"],
            &Value::Object(body.clone()),
            &case["out"],
        );
        if let Some(markdown) = body.get("markdown").and_then(Value::as_str) {
            assert!(markdown.len() >= text(&body["body"]).len());
            assert!(apns_payload_size(&body) <= APNS_LIMIT);
        }
    }
    replay.finish("gap_notify_bark image sweep");
}

// F. The cut to bytes.

/// `TestFitToBytes`: the five tests of that class, on the inputs that they use.
#[test]
fn the_cut_to_bytes_is_what_python_cuts() {
    let data = vectors::load("gap_notify_bark").expect("load vectors");
    let mut replay = Replay::new();
    for case in list(&data, "fit") {
        let source = text(&case["text"]);
        let limit = usize::try_from(case["limit"].as_i64().expect("limit")).expect("limit");
        let cut = bark::fit_to_bytes(source, limit);
        replay.check(
            "fit_to_bytes",
            &json!([chars(source), case["limit"]]),
            &json!(cut),
            &case["out"],
        );
        if chars(source) < 20 {
            // test_text_that_fits_comes_back_unchanged, test_the_limit_is_in_bytes_of_the_encoded_json_string
            if source.len() <= limit {
                assert_eq!(cut, source);
            } else if limit > 0 {
                assert_eq!(cut, format!("{}{ELLIPSIS}", "a".repeat(limit - 3)));
                assert_eq!(cut.len(), limit);
            }
        } else if source.starts_with("<>&") {
            // test_the_result_never_costs_more_than_the_limit_as_go_writes_it
            assert!(go_json(&json!(cut)).len() - 2 <= limit, "{limit}");
        } else {
            // test_the_longest_cut_is_taken
            let kept = cut.strip_suffix(ELLIPSIS).expect("a cut text");
            assert!(source.starts_with(kept));
            let one_more: String = source.chars().take(chars(kept) + 1).collect();
            assert!(
                go_json(&json!(format!("{one_more}{ELLIPSIS}"))).len() - 2 > limit,
                "{limit}"
            );
        }
    }
    replay.finish("gap_notify_bark fit");
    // test_a_limit_of_zero_or_less_keeps_nothing: a limit below zero cannot be written in a
    // `usize`, and the markdown step takes the room with `checked_sub`, so zero stands for both.
    assert_eq!(bark::fit_to_bytes("abc", 0), "");
}

#[test]
fn the_constants_of_the_size_model_are_the_ones_of_python() {
    let data = vectors::load("gap_notify_bark").expect("load vectors");
    let constants = &data["constants"];
    assert_eq!(constants["apns_limit"], json!(APNS_LIMIT));
    assert_eq!(constants["budget"], json!(bark::BARK_PAYLOAD_BUDGET));
    assert_eq!(
        constants["full_message_max"],
        json!(bark::BARK_FULL_MESSAGE_MAX)
    );
}

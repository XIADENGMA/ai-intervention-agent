//! Mirrors of the parts of `tests/test_bark_options_r1095.py` that the vector replay
//! (`vectors_gap_notify_bark.rs`) cannot show: the models, the config file, the two routes and the
//! list of keys. Each test names the Python tests that it locks and makes the same assertion.
//!
//! The Python models hold raw values and clean them on assignment. A typed Rust config holds
//! clean values, and the cleaning happens where a raw value comes in: the section reader of the
//! config file and the settings routes. The tests below go through those doors.

mod gap_notify_support;

use std::time::Duration;

use ai_intervention_agent::config::ConfigManager;
use ai_intervention_agent::config::model::NotificationConfig;
use ai_intervention_agent::config::sections::{section_defaults, validate_section};
use ai_intervention_agent::notify::bark_options as bark;
use ai_intervention_agent::web::routes::notify::bark_test::provider_config;
use aiia_contract::fake_bark::FakeBark;
use gap_notify_support::Rig;
use serde_json::{Map, Value, json};

const UPDATE: &str = "/api/update-notification-config";
const TEST_BARK: &str = "/api/test-bark";

fn object(value: Value) -> Map<String, Value> {
    match value {
        Value::Object(map) => map,
        other => panic!("an object was expected, got {other}"),
    }
}

fn notification(raw: Value) -> Map<String, Value> {
    validate_section("notification", &raw)
}

fn typed_defaults() -> Value {
    serde_json::to_value(NotificationConfig::default()).expect("the defaults serialize")
}

// E. The settings in the model, the section, the file and the manager.

/// `test_the_manager_model_starts_at_the_defaults`,
/// `test_the_section_model_has_the_same_defaults`: every option starts at its default, with the
/// type of the default.
#[test]
fn the_typed_config_and_the_section_start_at_the_defaults() {
    let typed = typed_defaults();
    let section = section_defaults("notification").expect("the notification section");
    for key in bark::OPTION_KEYS {
        let default = bark::default_option(key).expect("a default");
        assert_eq!(typed[key], default, "{key}");
        assert_eq!(section[key], default, "{key}");
    }
}

/// `test_an_unreadable_value_in_the_constructor_is_the_default`: a Rust config cannot hold
/// `"loud"` as a volume, so the doors are the section reader and the manager's validators.
#[test]
fn an_unreadable_value_becomes_the_default_where_it_comes_in() {
    let section = notification(json!({
        "bark_level": "loud", "bark_volume": "x", "bark_call": [],
    }));
    assert_eq!(section["bark_level"], json!("default"));
    assert_eq!(section["bark_volume"], json!(5));
    assert_eq!(section["bark_call"], json!(false));
}

/// `test_assignment_normalises`: the eight rows, through the section reader, and the four rows
/// that a typed field can hold, through the validators that the manager runs on a change.
#[tokio::test]
async fn an_assignment_is_cleaned() {
    let rows = [
        ("bark_level", json!("TIMESENSITIVE"), json!("timeSensitive")),
        ("bark_volume", json!("7"), json!(7)),
        ("bark_volume", json!(99), json!(10)),
        ("bark_call", json!("yes"), json!(true)),
        ("bark_is_archive", json!(true), json!("always")),
        ("bark_ttl", json!("-4"), json!(0)),
        ("bark_group", json!("a\nb"), json!("a b")),
        ("bark_image", json!("ftp://x"), json!("")),
    ];
    for (key, value, expected) in &rows {
        let mut raw = Map::new();
        raw.insert((*key).to_owned(), value.clone());
        let section = notification(Value::Object(raw));
        assert_eq!(&section[*key], expected, "{key} {value}");
    }

    let rig = Rig::in_memory();
    let typed = [
        ("bark_level", json!("TIMESENSITIVE"), json!("timeSensitive")),
        ("bark_volume", json!(99), json!(10)),
        ("bark_group", json!("a\nb"), json!("a b")),
        ("bark_image", json!("ftp://x"), json!("")),
    ];
    for (key, value, expected) in &typed {
        rig.state.notifier.update_config(|config| {
            let mut whole = serde_json::to_value(&*config).expect("the config serializes");
            whole[*key] = value.clone();
            *config = serde_json::from_value(whole).expect("a typed config");
        });
        assert_eq!(&rig.manager_config()[*key], expected, "{key}");
    }
}

/// A raw value that the normaliser of its key changes.
type Raw = fn() -> Value;

const RAW_VALUES: [(&str, Raw); 11] = [
    ("bark_level", || json!("TIMESENSITIVE")),
    ("bark_volume", || json!("99")),
    ("bark_sound", || json!("  minuet  ")),
    ("bark_call", || json!(2.5)),
    ("bark_group", || json!(format!("a\n{}", "b".repeat(200)))),
    ("bark_is_archive", || json!(true)),
    ("bark_ttl", || json!("-4")),
    ("bark_subtitle", || {
        json!(format!("x\u{7}{}", "y".repeat(200)))
    }),
    ("bark_image", || json!("  https://img.test/a.png  ")),
    ("bark_markdown", || json!(5)),
    ("bark_retract", || json!(3)),
];

/// `test_the_section_model_reads_every_key_as_its_normaliser_does` and
/// `test_the_raw_values_name_every_key`.
#[test]
fn the_section_reads_every_key_as_its_normaliser_does() {
    let mut named: Vec<&str> = RAW_VALUES.iter().map(|(key, _)| *key).collect();
    named.sort_unstable();
    let mut options = bark::OPTION_KEYS.to_vec();
    options.sort_unstable();
    assert_eq!(named, options);
    for (key, raw) in RAW_VALUES {
        let raw = raw();
        let expected = bark::normalize_option(key, &raw).expect("a Bark setting");
        assert_ne!(
            expected, raw,
            "the value must be one that the normaliser changes: {key}"
        );
        let mut one = Map::new();
        one.insert(key.to_owned(), raw);
        assert_eq!(notification(Value::Object(one))[key], expected, "{key}");
    }
}

/// `test_the_section_reads_each_key_on_its_own`: one bad option falls back to its default and
/// does not reject the section.
#[test]
fn one_bad_option_does_not_reject_the_section() {
    let result = notification(json!({
        "bark_level": "loud",
        "bark_volume": "abc",
        "bark_sound": "a b",
        "bark_call": "maybe",
        "bark_ttl": -5,
        "bark_image": "ftp://x",
        "bark_is_archive": "perhaps",
        "bark_group": "kept",
        "bark_markdown": "yes",
        "sound_volume": 250,
    }));
    assert_eq!(result["bark_level"], json!("default"));
    assert_eq!(result["bark_volume"], json!(5));
    assert_eq!(result["bark_sound"], json!(""));
    assert_eq!(result["bark_call"], json!(false));
    assert_eq!(result["bark_ttl"], json!(0));
    assert_eq!(result["bark_image"], json!(""));
    assert_eq!(result["bark_is_archive"], json!("default"));
    assert_eq!(result["bark_group"], json!("kept"));
    assert_eq!(result["bark_markdown"], json!(true));
    assert_eq!(result["sound_volume"], json!(100));
}

const EVERY_OPTION_IN_THE_FILE: &str = "\
bark_level = \"critical\"
bark_volume = 8
bark_sound = \"minuet\"
bark_call = true
bark_group = \"aiia\"
bark_is_archive = \"never\"
bark_ttl = 3600
bark_subtitle = \"sub\"
bark_image = \"https://img.test/a.png\"
bark_markdown = true
bark_retract = true
";

fn every_option_value() -> Value {
    json!({
        "bark_level": "critical",
        "bark_volume": 8,
        "bark_sound": "minuet",
        "bark_call": true,
        "bark_group": "aiia",
        "bark_is_archive": "never",
        "bark_ttl": 3600,
        "bark_subtitle": "sub",
        "bark_image": "https://img.test/a.png",
        "bark_markdown": true,
        "bark_retract": true,
    })
}

fn rig_on(body: &str) -> Rig {
    Rig::on_file(format!("[notification]\n{body}").as_bytes())
}

/// The settings of the notification that the config holds now, as typed values.
fn from_the_file(rig: &Rig) -> Value {
    serde_json::to_value(&rig.state.config.snapshot().notification).expect("the config serializes")
}

/// `test_the_manager_reads_every_option_from_the_file` and
/// `test_the_manager_builds_its_config_from_the_file`: the typed config that every reader of the
/// settings takes is the one that the file makes.
#[tokio::test]
async fn the_manager_reads_every_option_from_the_file() {
    let rig = rig_on(EVERY_OPTION_IN_THE_FILE);
    let typed = from_the_file(&rig);
    for (key, value) in every_option_value().as_object().expect("the options") {
        assert_eq!(&typed[key], value, "{key}");
    }
}

/// `test_a_file_without_the_options_gives_the_defaults`.
#[tokio::test]
async fn a_file_without_the_options_gives_the_defaults() {
    let rig = rig_on("bark_url = \"https://h.test/push\"\n");
    let typed = from_the_file(&rig);
    for key in bark::OPTION_KEYS {
        assert_eq!(
            typed[key],
            bark::default_option(key).expect("a default"),
            "{key}"
        );
    }
}

/// `test_a_typo_in_the_file_costs_that_one_option_only`.
#[tokio::test]
async fn a_typo_in_the_file_costs_that_one_option_only() {
    let rig = rig_on(
        "bark_level = \"critial\"\nbark_volume = \"abc\"\nbark_group = \"kept\"\n\
         bark_image = \"ftp://x\"\nbark_ttl = 90\n",
    );
    let typed = from_the_file(&rig);
    assert_eq!(typed["bark_level"], json!("default"));
    assert_eq!(typed["bark_volume"], json!(5));
    assert_eq!(typed["bark_image"], json!(""));
    assert_eq!(typed["bark_group"], json!("kept"));
    assert_eq!(typed["bark_ttl"], json!(90));
}

/// A TOML float or an infinity in a Bark number is no number to the reader. This is how the
/// values of the vector that JSON cannot carry (`nan`, `inf`) reach a Rust program.
#[tokio::test]
async fn a_toml_nan_or_infinity_is_the_default() {
    let rig = rig_on("bark_volume = inf\nbark_ttl = nan\nbark_call = nan\n");
    let typed = from_the_file(&rig);
    assert_eq!(typed["bark_volume"], json!(5));
    assert_eq!(typed["bark_ttl"], json!(0));
    assert_eq!(typed["bark_call"], json!(false));
}

/// `test_a_change_goes_to_the_section_and_back_through_the_file`: what the route changes is in
/// the section, is written as TOML with the types of the options and reads back the same.
#[tokio::test]
async fn a_change_goes_to_the_section_and_back_through_the_file() {
    let rig = rig_on("enabled = true\n");
    let answer = rig
        .post(
            UPDATE,
            &json!({
                "bark_level": "timeSensitive",
                "bark_volume": 3,
                "bark_call": true,
                "bark_ttl": 600,
                "bark_is_archive": "always",
                "bark_group": "g",
                "bark_markdown": true,
            }),
        )
        .await;
    assert_eq!(answer.status, 200, "{}", answer.text);
    let section = rig.manager().get_section("notification");
    assert_eq!(section["bark_level"], json!("timeSensitive"));
    assert_eq!(section["bark_volume"], json!(3));
    assert_eq!(section["bark_call"], json!(true));
    assert_eq!(section["bark_ttl"], json!(600));
    assert_eq!(section["bark_is_archive"], json!("always"));

    rig.manager()
        .force_save()
        .expect("the file takes the change");
    let file = rig.file.clone().expect("a file");
    let written = std::fs::read_to_string(&file)
        .expect("read the file")
        .parse::<toml_edit::DocumentMut>()
        .expect("TOML");
    let notification = &written["notification"];
    assert_eq!(notification["bark_level"].as_str(), Some("timeSensitive"));
    assert_eq!(notification["bark_call"].as_bool(), Some(true));
    assert_eq!(notification["bark_ttl"].as_integer(), Some(600));
    assert_eq!(notification["bark_markdown"].as_bool(), Some(true));

    let reread = ConfigManager::open(&file.to_string_lossy());
    let again = reread.get_section("notification");
    for key in [
        "bark_level",
        "bark_volume",
        "bark_call",
        "bark_ttl",
        "bark_is_archive",
        "bark_group",
        "bark_markdown",
    ] {
        assert_eq!(again[key], section[key], "{key}");
    }
    reread.shutdown();
}

/// `test_a_saved_default_is_written_as_the_default`: a change to one option leaves the rest of
/// the options at their defaults.
#[tokio::test]
async fn a_saved_default_is_written_as_the_default() {
    let rig = rig_on("enabled = true\n");
    let answer = rig.post(UPDATE, &json!({"bark_group": "g"})).await;
    assert_eq!(answer.status, 200, "{}", answer.text);
    let section = rig.manager().get_section("notification");
    for key in bark::OPTION_KEYS {
        if key != "bark_group" {
            assert_eq!(
                section[key],
                bark::default_option(key).expect("a default"),
                "{key}"
            );
        }
    }
}

// F. The routes.

fn page_request() -> Value {
    json!({
        "barkLevel": "timeSensitive",
        "barkVolume": 9,
        "barkSound": "minuet",
        "barkCall": true,
        "barkGroup": "aiia",
        "barkIsArchive": "always",
        "barkTtl": 3600,
        "barkSubtitle": "sub",
        "barkImage": "https://img.test/a.png",
        "barkMarkdown": true,
        "barkRetract": true,
    })
}

/// `test_the_page_spelling_sets_every_option` and
/// `test_the_page_names_are_the_camel_case_of_the_keys`.
#[tokio::test]
async fn the_page_spelling_sets_every_option() {
    let rig = Rig::in_memory();
    let answer = rig.post(UPDATE, &page_request()).await;
    assert_eq!(answer.status, 200, "{}", answer.text);
    let expected = json!({
        "bark_level": "timeSensitive",
        "bark_volume": 9,
        "bark_sound": "minuet",
        "bark_call": true,
        "bark_group": "aiia",
        "bark_is_archive": "always",
        "bark_ttl": 3600,
        "bark_subtitle": "sub",
        "bark_image": "https://img.test/a.png",
        "bark_markdown": true,
        "bark_retract": true,
    });
    let section = rig.section("notification");
    for (key, value) in expected.as_object().expect("the options") {
        assert_eq!(&rig.manager_config()[key], value, "{key}");
        assert_eq!(&section[key], value, "{key}");
    }
    let mut names: Vec<String> = bark::OPTION_KEYS
        .iter()
        .map(|key| bark::camel_case_name(key))
        .collect();
    names.sort();
    let mut sent: Vec<String> = page_request()
        .as_object()
        .expect("a request")
        .keys()
        .cloned()
        .collect();
    sent.sort();
    assert_eq!(names, sent);
}

/// `test_the_snake_case_spelling_works_too`.
#[tokio::test]
async fn the_snake_case_spelling_works_too() {
    let rig = Rig::in_memory();
    let answer = rig
        .post(
            UPDATE,
            &json!({"bark_level": "passive", "bark_ttl": 5, "bark_markdown": true}),
        )
        .await;
    assert_eq!(answer.status, 200, "{}", answer.text);
    let config = rig.manager_config();
    assert_eq!(config["bark_level"], json!("passive"));
    assert_eq!(config["bark_ttl"], json!(5));
    assert_eq!(config["bark_markdown"], json!(true));
}

/// `test_a_request_that_names_one_option_leaves_the_others_alone`: the manager and the section
/// keep every option that the request does not name.
#[tokio::test]
async fn a_request_that_names_one_option_leaves_the_others_alone() {
    let rig = Rig::in_memory();
    rig.start_manager(&json!({"bark_group": "kept", "bark_volume": 2}));
    let before = rig.section("notification");
    let answer = rig.post(UPDATE, &json!({"barkLevel": "passive"})).await;
    assert_eq!(answer.status, 200, "{}", answer.text);
    let config = rig.manager_config();
    assert_eq!(config["bark_group"], json!("kept"));
    assert_eq!(config["bark_volume"], json!(2));
    assert_eq!(config["bark_level"], json!("passive"));
    let after = rig.section("notification");
    let changed: Vec<&String> = after
        .keys()
        .filter(|key| after[*key] != before[*key])
        .collect();
    assert_eq!(changed, ["bark_level"]);
}

/// `test_values_are_normalised_on_the_way_in`.
#[tokio::test]
async fn values_are_normalised_on_the_way_in() {
    let rig = Rig::in_memory();
    let answer = rig
        .post(
            UPDATE,
            &json!({
                "barkLevel": "TIMESENSITIVE",
                "barkVolume": "7",
                "barkTtl": "3600",
                "barkIsArchive": true,
                "barkGroup": "a\nb",
                "barkCall": "yes",
            }),
        )
        .await;
    assert_eq!(answer.status, 200, "{}", answer.text);
    let section = rig.section("notification");
    let persisted = json!({
        "bark_level": "timeSensitive",
        "bark_volume": 7,
        "bark_ttl": 3600,
        "bark_is_archive": "always",
        "bark_group": "a b",
        "bark_call": true,
    });
    for (key, value) in persisted.as_object().expect("the keys") {
        assert_eq!(&section[key], value, "{key}");
    }
    assert_eq!(rig.manager_config()["bark_level"], json!("timeSensitive"));
}

/// `test_a_value_that_cannot_be_used_is_a_400_that_names_the_field`: the fifteen rows. A usable
/// value for another option rides along, and the 400 changes none of it.
#[tokio::test]
async fn a_value_that_cannot_be_used_is_a_400_that_names_the_field() {
    let rows: [(&str, &str, Value); 15] = [
        ("barkLevel", "bark_level", json!("critial")),
        ("barkLevel", "bark_level", json!(3)),
        ("barkLevel", "bark_level", json!(true)),
        ("barkVolume", "bark_volume", json!("loud")),
        ("barkVolume", "bark_volume", json!([7])),
        ("barkVolume", "bark_volume", json!(true)),
        ("barkSound", "bark_sound", json!("a b")),
        ("barkCall", "bark_call", json!([])),
        ("barkGroup", "bark_group", json!(["a"])),
        ("barkIsArchive", "bark_is_archive", json!("maybe")),
        ("barkTtl", "bark_ttl", json!({})),
        ("barkSubtitle", "bark_subtitle", json!(5)),
        ("barkImage", "bark_image", json!("ftp://img.test/a.png")),
        ("barkMarkdown", "bark_markdown", json!(["yes"])),
        ("bark_level", "bark_level", json!("critial")),
    ];
    for (request_key, field, bad) in rows {
        let rig = Rig::in_memory();
        let before = rig.everything();
        let mut body = object(json!({"webIcon": "changed.png", "barkGroup": "also"}));
        body.insert(request_key.to_owned(), bad.clone());
        let answer = rig.post(UPDATE, &Value::Object(body)).await;
        assert_eq!(answer.status, 400, "{field} {bad}: {}", answer.text);
        let payload = answer.json();
        assert_eq!(payload["status"], json!("error"), "{field}");
        assert_eq!(payload["error"], json!("invalid_value"), "{field}");
        assert_eq!(payload["fields"], json!([field]), "{field} {bad}");
        assert_eq!(rig.everything(), before, "{field} {bad}");
    }
}

/// `test_several_bad_values_are_all_named`.
#[tokio::test]
async fn several_bad_values_are_all_named() {
    let rig = Rig::in_memory();
    let answer = rig
        .post(
            UPDATE,
            &json!({"barkLevel": "loud", "barkVolume": [1], "barkCall": "yes"}),
        )
        .await;
    assert_eq!(answer.status, 400, "{}", answer.text);
    assert_eq!(
        answer.json()["fields"],
        json!(["bark_level", "bark_volume"])
    );
}

/// `test_the_value_is_not_echoed`.
#[tokio::test]
async fn the_value_is_not_echoed() {
    let rig = Rig::in_memory();
    let answer = rig
        .post(
            UPDATE,
            &json!({"barkImage": "ftp://secret.example/token-123"}),
        )
        .await;
    assert_eq!(answer.status, 400, "{}", answer.text);
    assert!(!answer.text.contains("token-123"), "{}", answer.text);
}

/// `test_null_puts_an_option_back_to_its_default`: not a 400. A `null` clears a text setting of
/// this route, and for these options that is the default.
#[tokio::test]
async fn null_puts_an_option_back_to_its_default() {
    let rig = Rig::in_memory();
    rig.start_manager(&json!({"bark_group": "was", "bark_level": "passive", "bark_volume": 2}));
    let answer = rig
        .post(
            UPDATE,
            &json!({"barkLevel": null, "barkGroup": null, "barkVolume": null}),
        )
        .await;
    assert_eq!(answer.status, 200, "{}", answer.text);
    let config = rig.manager_config();
    assert_eq!(config["bark_group"], json!(""));
    assert_eq!(config["bark_level"], json!("default"));
    assert_eq!(config["bark_volume"], json!(bark::BARK_VOLUME_DEFAULT));
}

fn test_request() -> Value {
    json!({
        "bark_device_key": "K",
        "bark_level": "timeSensitive",
        "bark_volume": 9,
        "bark_sound": "minuet",
        "bark_call": true,
        "bark_group": "aiia",
        "bark_is_archive": "never",
        "bark_ttl": 90,
        "bark_subtitle": "sub",
        "bark_image": "https://img.test/a.png",
        "bark_markdown": true,
    })
}

/// `test_the_options_in_the_request_reach_the_push`: the configuration that the test route builds
/// for its provider carries each option of the request.
#[test]
fn the_options_in_the_request_reach_the_push() {
    let config = provider_config(&object(test_request())).expect("a usable request");
    assert_eq!(config.bark_level, "timeSensitive");
    assert_eq!(config.bark_volume, 9);
    assert_eq!(config.bark_sound, "minuet");
    assert!(config.bark_call);
    assert_eq!(config.bark_group, "aiia");
    assert_eq!(config.bark_is_archive, "never");
    assert_eq!(config.bark_ttl, 90);
    assert_eq!(config.bark_subtitle, "sub");
    assert_eq!(config.bark_image, "https://img.test/a.png");
    assert!(config.bark_markdown);
}

/// `test_a_request_without_options_tests_with_the_defaults`.
#[test]
fn a_request_without_options_tests_with_the_defaults() {
    let config = provider_config(&object(json!({"bark_device_key": "K"}))).expect("usable");
    let typed = serde_json::to_value(&config).expect("the config serializes");
    for key in bark::OPTION_KEYS {
        assert_eq!(
            typed[key],
            bark::default_option(key).expect("a default"),
            "{key}"
        );
    }
}

/// `test_the_values_are_normalised_like_the_settings_are`.
#[test]
fn the_values_are_normalised_like_the_settings_are() {
    let config = provider_config(&object(json!({
        "bark_device_key": "K", "bark_volume": "99", "bark_level": " PASSIVE ",
    })))
    .expect("usable");
    assert_eq!(
        (config.bark_volume, config.bark_level.as_str()),
        (10, "passive")
    );
}

/// `test_a_value_that_cannot_be_used_is_a_400_and_nothing_is_sent`, for each of the eleven
/// options. The first unusable value of the Python table is used for each.
#[tokio::test]
async fn a_value_that_cannot_be_used_is_a_400_and_nothing_is_sent() {
    let bad = [
        ("bark_level", json!(3)),
        ("bark_is_archive", json!("maybe")),
        ("bark_sound", json!("a b")),
        ("bark_image", json!("ftp://img.test/a.png")),
        ("bark_group", json!(5)),
        ("bark_subtitle", json!(true)),
        ("bark_volume", json!(true)),
        ("bark_ttl", json!({})),
        ("bark_call", json!([])),
        ("bark_markdown", json!(["yes"])),
        ("bark_retract", json!([])),
    ];
    let mut covered: Vec<&str> = bad.iter().map(|(key, _)| *key).collect();
    covered.sort_unstable();
    let mut options = bark::OPTION_KEYS.to_vec();
    options.sort_unstable();
    assert_eq!(covered, options);
    let server = FakeBark::start(Vec::new()).expect("a capture server");
    for (field, value) in bad {
        let rig = Rig::in_memory();
        let mut body = object(json!({
            "bark_url": format!("{}/push", server.base_url()),
            "bark_device_key": "K",
        }));
        body.insert(field.to_owned(), value);
        let answer = rig.post(TEST_BARK, &Value::Object(body)).await;
        assert_eq!(answer.status, 400, "{field}: {}", answer.text);
        let payload = answer.json();
        assert_eq!(payload["error"], json!("invalid_value"), "{field}");
        assert_eq!(payload["fields"], json!([field]), "{field}");
    }
    assert!(server.seen().is_empty(), "nothing is sent");
}

/// `test_the_test_event_goes_through_the_real_provider_to_the_wire`: the request is sent as
/// asked, and the body that the server reads has the options.
#[tokio::test]
async fn the_test_event_goes_through_the_real_provider_to_the_wire() {
    let server = FakeBark::start(Vec::new()).expect("a capture server");
    let rig = Rig::in_memory();
    let mut request = object(test_request());
    request.insert(
        "bark_url".to_owned(),
        json!(format!("{}/push", server.base_url())),
    );
    let answer = rig.post(TEST_BARK, &Value::Object(request)).await;
    assert_eq!(answer.status, 200, "{}", answer.text);
    let seen = server.wait_for(1, Duration::from_secs(10));
    assert_eq!(seen.len(), 1);
    let body: Value = serde_json::from_str(&seen[0].body).expect("a JSON push");
    assert_eq!(body["level"], json!("timeSensitive"));
    assert_eq!(body["isArchive"], json!("0"));
    assert_eq!(body["ttl"], json!(90));
    assert_eq!(body["group"], json!("aiia"));
    assert!(body.get("volume").is_none(), "the level is not critical");
    assert!(body.get("markdown").is_some());
}

// G. One list of keys.

/// `test_the_numbers_the_documentation_gives_are_the_constants`: written as plain numbers on
/// purpose, as in the Python test.
#[test]
fn the_numbers_the_documentation_gives_are_the_constants() {
    assert_eq!(
        (
            bark::BARK_VOLUME_MIN,
            bark::BARK_VOLUME_MAX,
            bark::BARK_VOLUME_DEFAULT
        ),
        (0, 10, 5)
    );
    assert_eq!(bark::BARK_TTL_MAX, 31_536_000);
    assert_eq!(bark::BARK_LINE_MAX, 100);
    assert_eq!(bark::BARK_IMAGE_MAX, 2048);
    assert_eq!(bark::BARK_PAYLOAD_BUDGET, 3500);
    assert_eq!(bark::BARK_FULL_MESSAGE_MAX, 4000);
}

fn template_path() -> std::path::PathBuf {
    std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../config.toml.default")
}

/// `test_the_template_has_every_option_at_its_default` and
/// `test_the_template_comments_name_the_valid_values`: `config.toml.default` is the file that
/// users copy, so its Bark options are the defaults of the code, with the same types.
#[test]
fn the_template_has_every_option_at_its_default() {
    let text = std::fs::read_to_string(template_path()).expect("the template");
    let document = text.parse::<toml_edit::DocumentMut>().expect("TOML");
    let notification = &document["notification"];
    for key in bark::OPTION_KEYS {
        let default = bark::default_option(key).expect("a default");
        let item = notification
            .get(key)
            .unwrap_or_else(|| panic!("the template has no {key}"));
        match &default {
            Value::Bool(want) => assert_eq!(item.as_bool(), Some(*want), "{key}"),
            Value::String(want) => assert_eq!(item.as_str(), Some(want.as_str()), "{key}"),
            Value::Number(want) => {
                assert_eq!(item.as_integer(), want.as_i64(), "{key}");
            }
            other => panic!("{key}: a default of kind {other}"),
        }
    }
    for level in bark::BARK_LEVELS {
        assert!(text.contains(level), "{level}");
    }
    for mode in bark::BARK_ARCHIVE_MODES {
        assert!(text.contains(mode), "{mode}");
    }
}

/// `test_the_two_models_and_the_routes_agree_on_the_keys`: the typed config and the section
/// both hold every option, and the routes read the page names of them (see
/// `the_page_spelling_sets_every_option`).
#[test]
fn the_models_hold_every_option() {
    let typed = typed_defaults();
    let section = section_defaults("notification").expect("the notification section");
    for key in bark::OPTION_KEYS {
        assert!(typed.get(key).is_some(), "{key}");
        assert!(section.contains_key(key), "{key}");
    }
}

//! The page half of `tests/test_blank_bark_url_means_the_default_on_both_pages_r1093.py`: a blank
//! Push URL or link template is the default one when the settings page loads, saves and tests.
//!
//! The Python tests run the real `settings-manager.js` in Node. These tests run the Rust
//! settings model that replaces it, on the same four inputs and the same expected pairs. The
//! recorded rules of the page are replayed in `vectors_ui_settings_rules.rs`, on many more inputs.
//! These tests keep the table of the Python file, so each of its cases has a lock of its own.
//!
//! Python classes and what runs here:
//!
//! - `TestThePageUsesTheDefaultsWhenABoxIsBlank` (6 cases): `every_step_shows_what_the_scenario_expects`
//!   and the three tests that follow it.
//! - `TestThePageTestButton` (the three cases that run the page): the test button tests.
//! - `TestTheOtherWaysTheSettingsReachThePage` (3 cases): the copy in the browser and the reset.
//!
//! The panel of the VS Code extension has its own script. Its four cases and the agreement case
//! (`test_the_page_and_the_panel_answer_the_same_for_every_input`) stay with that script.

use aiia_ui_core::settings_rules::{Notice, Say, Settings};
use serde_json::{Value, json};

const DEFAULT_URL: &str = "https://api.day.app/push";
const DEFAULT_TEMPLATE: &str = "{base_url}/?task_id={task_id}";
const OWN_URL: &str = "https://bark.example/push";
const OWN_TEMPLATE: &str = "https://agent.example/?t={task_id}";

struct Scenario {
    name: &'static str,
    url: String,
    template: String,
    shown_url: &'static str,
    shown_template: &'static str,
}

fn scenarios() -> Vec<Scenario> {
    let scenario = |name, url: &str, template: &str, shown_url, shown_template| Scenario {
        name,
        url: url.to_owned(),
        template: template.to_owned(),
        shown_url,
        shown_template,
    };
    vec![
        scenario("blank", "", "", DEFAULT_URL, DEFAULT_TEMPLATE),
        scenario(
            "whitespace only",
            "   ",
            " \t ",
            DEFAULT_URL,
            DEFAULT_TEMPLATE,
        ),
        scenario("own server", OWN_URL, OWN_TEMPLATE, OWN_URL, OWN_TEMPLATE),
        scenario(
            "own server, padded",
            &format!("  {OWN_URL}  "),
            &format!("  {OWN_TEMPLATE}  "),
            OWN_URL,
            OWN_TEMPLATE,
        ),
    ]
}

/// What the page does with one input: the pair after loading, after saving and in the test call.
struct Row {
    loaded: [String; 2],
    saved: [String; 2],
    tested: [String; 2],
}

fn text(body: &serde_json::Map<String, Value>, key: &str) -> String {
    body.get(key)
        .and_then(Value::as_str)
        .unwrap_or_else(|| panic!("{key} is text in {body:?}"))
        .to_owned()
}

/// The settings that the person typed: Bark on, the key `KEY`, and the two boxes of the scenario.
fn typed(scenario: &Scenario) -> Settings {
    Settings {
        bark_enabled: true,
        bark_device_key: "KEY".to_owned(),
        bark_url: scenario.url.clone(),
        bark_url_template: scenario.template.clone(),
        ..Settings::default()
    }
}

fn row(scenario: &Scenario) -> Row {
    let answer = json!({
        "status": "success",
        "config": {"bark_url": scenario.url, "bark_url_template": scenario.template},
    });
    let loaded = Settings::load(Some(&answer), None);
    let saved = typed(scenario).backend_body();
    let sent = typed(scenario).bark_test().expect("a test call");
    Row {
        loaded: [loaded.bark_url, loaded.bark_url_template],
        saved: [text(&saved, "barkUrl"), text(&saved, "barkUrlTemplate")],
        tested: [
            text(&sent.body, "bark_url"),
            text(&sent.body, "bark_url_template"),
        ],
    }
}

/// `TestThePageUsesTheDefaultsWhenABoxIsBlank::test_every_step_shows_what_the_scenario_expects`,
/// for each of the three steps.
#[test]
fn every_step_shows_what_the_scenario_expects() {
    for scenario in scenarios() {
        let row = row(&scenario);
        let expected = [scenario.shown_url, scenario.shown_template];
        assert_eq!(row.loaded, expected, "{}: loaded", scenario.name);
        assert_eq!(row.saved, expected, "{}: saved", scenario.name);
        assert_eq!(row.tested, expected, "{}: tested", scenario.name);
    }
}

/// `test_a_blank_box_is_the_default_when_saved`.
#[test]
fn a_blank_box_is_the_default_when_saved() {
    let all = scenarios();
    let blank = row(&all[0]);
    assert_eq!(blank.saved, [DEFAULT_URL, DEFAULT_TEMPLATE]);
}

/// `test_whitespace_alone_is_blank`: the same three pairs as for a blank box.
#[test]
fn whitespace_alone_is_blank() {
    let all = scenarios();
    let (blank, spaces) = (row(&all[0]), row(&all[1]));
    assert_eq!(
        (spaces.loaded, spaces.saved, spaces.tested),
        (blank.loaded, blank.saved, blank.tested)
    );
}

/// `test_the_own_server_survives_and_loses_only_its_padding`.
#[test]
fn the_own_server_survives_and_loses_only_its_padding() {
    let all = scenarios();
    let (own, padded) = (row(&all[2]), row(&all[3]));
    assert_eq!(
        (&padded.loaded, &padded.saved, &padded.tested),
        (&own.loaded, &own.saved, &own.tested)
    );
    assert_eq!(own.tested, [OWN_URL, OWN_TEMPLATE]);
}

// TestThePageTestButton

fn warning(notice: &Notice) -> (&'static str, &'static str) {
    match &notice.say {
        Say::Key { key, .. } => (key, notice.level.as_str()),
        Say::Text(text) => panic!("a key was expected, got {text}"),
    }
}

fn pressed(
    overrides: impl FnOnce(&mut Settings),
) -> Result<serde_json::Map<String, Value>, Notice> {
    let mut settings = Settings {
        bark_enabled: true,
        ..Settings::default()
    };
    overrides(&mut settings);
    settings.bark_test().map(|sent| sent.body)
}

/// `test_no_request_without_a_device_key_whatever_the_address`: a blank key stops the test for a
/// blank address and for an address of one's own, with the one warning about the key.
#[test]
fn no_request_without_a_device_key_whatever_the_address() {
    for url in ["", OWN_URL] {
        let answer = pressed(|settings| {
            settings.bark_device_key = String::new();
            settings.bark_url = url.to_owned();
        });
        let notice = answer.expect_err("no request goes out");
        assert_eq!(
            warning(&notice),
            ("status.configureBark", "warning"),
            "{url:?}"
        );
    }
}

/// `test_a_blank_address_alone_does_not_stop_the_test`: the one request has the default address
/// and the key, and the status that follows a good answer says it was sent.
#[test]
fn a_blank_address_alone_does_not_stop_the_test() {
    let body = pressed(|settings| {
        settings.bark_device_key = "KEY".to_owned();
        settings.bark_url = String::new();
    })
    .expect("a request goes out");
    assert_eq!(text(&body, "bark_url"), DEFAULT_URL);
    assert_eq!(text(&body, "bark_device_key"), "KEY");
    let done = aiia_ui_core::settings_rules::bark_test_outcome(
        true,
        &json!({"status": "success", "message": "sent"}),
    );
    assert_eq!(done.say, Say::Text("sent".to_owned()));
    assert_eq!(done.level.as_str(), "success");
}

/// `test_bark_switched_off_still_comes_first`.
#[test]
fn bark_switched_off_still_comes_first() {
    let answer = pressed(|settings| {
        settings.bark_enabled = false;
        settings.bark_device_key = "KEY".to_owned();
    });
    let notice = answer.expect_err("no request goes out");
    assert_eq!(warning(&notice), ("status.enableBarkFirst", "warning"));
}

// TestTheOtherWaysTheSettingsReachThePage

/// `test_the_copy_in_the_browser_is_read_the_same_way` and
/// `test_a_copy_without_the_two_fields_gets_the_defaults`: the server is down and the page reads
/// the copy it saved.
#[test]
fn the_copy_in_the_browser_is_read_the_same_way() {
    let load = |stored: &str| {
        let settings = Settings::load(None, Some(stored));
        [settings.bark_url, settings.bark_url_template]
    };
    assert_eq!(
        load(r#"{"barkUrl":"","barkUrlTemplate":""}"#),
        [DEFAULT_URL, DEFAULT_TEMPLATE]
    );
    assert_eq!(
        load(
            &json!({
                "barkUrl": format!("  {OWN_URL}  "),
                "barkUrlTemplate": format!("  {OWN_TEMPLATE}  "),
            })
            .to_string()
        ),
        [OWN_URL, OWN_TEMPLATE]
    );
    assert_eq!(
        load(r#"{"barkEnabled":true}"#),
        [DEFAULT_URL, DEFAULT_TEMPLATE]
    );
}

/// `test_a_reset_keeps_the_key_and_writes_the_default_for_a_blank_address`: a reset keeps the
/// key and the address, the blank address is saved as the default, and the template and the
/// switch go back to their defaults.
#[test]
fn a_reset_keeps_the_key_and_writes_the_default_for_a_blank_address() {
    let before = Settings {
        bark_enabled: true,
        bark_url: String::new(),
        bark_device_key: "KEY".to_owned(),
        bark_url_template: OWN_TEMPLATE.to_owned(),
        ..Settings::default()
    };
    let posted = Settings::after_reset(Some(&before)).backend_body();
    assert_eq!(text(&posted, "barkUrl"), DEFAULT_URL);
    assert_eq!(text(&posted, "barkDeviceKey"), "KEY");
    assert_eq!(text(&posted, "barkUrlTemplate"), DEFAULT_TEMPLATE);
    assert_eq!(posted["barkEnabled"], json!(false));
}

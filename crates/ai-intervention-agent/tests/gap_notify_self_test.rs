//! Mirrors of `tests/test_self_test_reads_the_settings_r1108.py`: the self-test of the notification
//! channels judges by the settings in the file, as the real senders do.
//!
//! The Python tests replace `send_notification` of the manager with a mock and read the call.
//! These tests let the channel send, with a Bark address that points at a stand-in server, and
//! read what reached it.
//!
//! Three differences come from how the port refreshes the settings. The route copies the
//! settings of the config handle into the notifier, and that copy cannot fail, so the case
//! `test_a_refresh_that_fails_leaves_the_settings_in_memory_in_force` is tested as the failure
//! that can happen: the file is broken and the handle keeps the last good settings.
//! `TestTheRefresh::test_it_is_asked_once_per_request` and the order of the bad provider check
//! are read from `plan`, which takes the refresh as a closure. The last Python test removes the
//! optional import of the notification module. A Rust notifier is always there, so that case has
//! nothing to mirror.

mod gap_notify_support;

use std::sync::atomic::{AtomicUsize, Ordering};
use std::time::Duration;

use aiia_contract::fake_bark::FakeBark;
use gap_notify_support::Rig;
use serde_json::{Map, Value, json};

use ai_intervention_agent::config::NotificationConfig;
use ai_intervention_agent::web::routes::notify::system_test::{Plan, plan};

const URL: &str = "/api/system/notifications/test";

/// The file at the start of a test: the feature on, Bark and web off. The address of Bark is the
/// stand-in, so that a Bark that is on can send and the log of the server shows it.
fn table(server: &FakeBark, settings: &[(&str, bool)]) -> String {
    let mut text = format!(
        "[notification]\nbark_url = \"{}/push\"\nbark_device_key = \"KEY\"\n",
        server.base_url()
    );
    for (key, value) in settings {
        text.push_str(&format!("{key} = {value}\n"));
    }
    text
}

/// `World.edit` and `watcher_loads_the_file`: write the file and let the config load it.
fn edit(rig: &Rig, text: &str) {
    let file = rig.file.as_ref().expect("a rig with a file");
    std::fs::write(file, text).expect("write the file");
    rig.state.config.reload();
}

fn world(server: &FakeBark) -> Rig {
    let rig = Rig::on_file(
        table(
            server,
            &[
                ("enabled", true),
                ("bark_enabled", false),
                ("web_enabled", false),
            ],
        )
        .as_bytes(),
    );
    rig.state.config.reload();
    rig
}

async fn test_route(rig: &Rig, body: &Value) -> (u16, Value) {
    let answer = rig.post(URL, body).await;
    (answer.status, answer.json())
}

// The file decides.

/// `TestTheFileDecides::test_bark_switched_on_in_the_file_is_dispatched`: the answer lists Bark
/// and the push reaches the server.
#[tokio::test]
async fn bark_switched_on_in_the_file_is_dispatched() {
    let server = FakeBark::start(Vec::new()).expect("a server");
    let rig = world(&server);
    edit(
        &rig,
        &table(
            &server,
            &[
                ("enabled", true),
                ("bark_enabled", true),
                ("web_enabled", false),
            ],
        ),
    );

    let (status, body) = test_route(&rig, &json!({"provider": "bark"})).await;
    assert_eq!(status, 200);
    assert_eq!(body["success"], json!(true), "{body}");
    assert_eq!(body["providers_dispatched"], json!(["bark"]));
    let seen = server.wait_for(1, Duration::from_secs(10));
    assert_eq!(seen.len(), 1, "one push reached the server");
}

/// `test_bark_switched_off_in_the_file_is_not_dispatched`: on, then off, and the second test
/// sends nothing.
#[tokio::test]
async fn bark_switched_off_in_the_file_is_not_dispatched() {
    let server = FakeBark::start(Vec::new()).expect("a server");
    let rig = world(&server);
    edit(
        &rig,
        &table(
            &server,
            &[
                ("enabled", true),
                ("bark_enabled", true),
                ("web_enabled", false),
            ],
        ),
    );
    let (_, first) = test_route(&rig, &json!({"provider": "bark"})).await;
    assert_eq!(first["success"], json!(true));
    assert_eq!(server.wait_for(1, Duration::from_secs(10)).len(), 1);

    edit(
        &rig,
        &table(
            &server,
            &[
                ("enabled", true),
                ("bark_enabled", false),
                ("web_enabled", false),
            ],
        ),
    );
    let (_, body) = test_route(&rig, &json!({"provider": "bark"})).await;
    assert_eq!(body["success"], json!(false));
    assert_eq!(body["providers_dispatched"], json!([]));
    assert_eq!(server.seen().len(), 1, "the second test sent nothing");
}

/// `test_the_whole_feature_switched_off_in_the_file_is_reported`.
#[tokio::test]
async fn the_whole_feature_switched_off_in_the_file_is_reported() {
    let server = FakeBark::start(Vec::new()).expect("a server");
    let rig = world(&server);
    edit(
        &rig,
        &table(
            &server,
            &[
                ("enabled", false),
                ("bark_enabled", true),
                ("web_enabled", true),
            ],
        ),
    );

    let (_, body) = test_route(&rig, &json!({})).await;
    assert_eq!(body["success"], json!(false));
    assert!(
        body["message"]
            .as_str()
            .is_some_and(|text| text.contains("enabled=false")),
        "{body}"
    );
    assert!(server.seen().is_empty());
}

/// `test_all_providers_follow_the_file`.
#[tokio::test]
async fn all_providers_follow_the_file() {
    let server = FakeBark::start(Vec::new()).expect("a server");
    let rig = world(&server);
    edit(
        &rig,
        &table(
            &server,
            &[
                ("enabled", true),
                ("bark_enabled", true),
                ("web_enabled", true),
                ("sound_enabled", false),
                ("system_enabled", false),
            ],
        ),
    );

    let (_, body) = test_route(&rig, &json!({"provider": "all"})).await;
    assert_eq!(body["success"], json!(true), "{body}");
    let mut dispatched: Vec<String> = body["providers_dispatched"]
        .as_array()
        .expect("a list")
        .iter()
        .map(|name| name.as_str().expect("a name").to_owned())
        .collect();
    dispatched.sort();
    assert_eq!(dispatched, ["bark", "web"]);
}

// The refresh.

fn body(value: Value) -> Map<String, Value> {
    match value {
        Value::Object(map) => map,
        other => panic!("an object was expected, got {other}"),
    }
}

/// `TestTheRefresh::test_it_is_asked_once_per_request`: the settings are asked for once, and
/// `test_a_bad_provider_is_refused_whether_or_not_the_file_is_read`: a provider that is none of
/// the channels is refused before they are asked for.
#[test]
fn the_settings_are_asked_for_once_and_only_after_the_provider_is_accepted() {
    let asked = AtomicUsize::new(0);
    let settings = || {
        asked.fetch_add(1, Ordering::SeqCst);
        std::sync::Arc::new(NotificationConfig {
            bark_enabled: true,
            ..NotificationConfig::default()
        })
    };
    let outcome = plan(&body(json!({"provider": "bark"})), settings, "now");
    assert!(matches!(outcome, Plan::Send { .. }), "{outcome:?}");
    assert_eq!(asked.load(Ordering::SeqCst), 1);

    let refused = plan(&body(json!({"provider": "weibo"})), settings, "now");
    assert!(matches!(refused, Plan::Invalid(_)), "{refused:?}");
    assert_eq!(
        asked.load(Ordering::SeqCst),
        1,
        "no second ask for a bad provider"
    );
}

/// `test_a_bad_provider_is_refused_whether_or_not_the_file_is_read`, through the route: a 400
/// that names the error, and nothing is sent.
#[tokio::test]
async fn a_bad_provider_is_refused_and_nothing_is_sent() {
    let server = FakeBark::start(Vec::new()).expect("a server");
    let rig = world(&server);
    edit(
        &rig,
        &table(
            &server,
            &[
                ("enabled", true),
                ("bark_enabled", true),
                ("web_enabled", false),
            ],
        ),
    );
    let (status, body) = test_route(&rig, &json!({"provider": "weibo"})).await;
    assert_eq!(status, 400);
    assert_eq!(body["error"], json!("invalid_provider"));
    assert!(server.seen().is_empty());
}

/// `test_a_refresh_that_fails_leaves_the_settings_in_memory_in_force`. The refresh of the port
/// copies memory and cannot fail. What fails is the read of the file, so the file is broken
/// after a good read: the settings of the last good read stay in force, the answer is still a
/// 200, and the self-test is not an error.
#[tokio::test]
async fn a_broken_file_leaves_the_last_good_settings_in_force() {
    let server = FakeBark::start(Vec::new()).expect("a server");
    let rig = world(&server);
    edit(
        &rig,
        &table(
            &server,
            &[
                ("enabled", true),
                ("bark_enabled", true),
                ("web_enabled", false),
            ],
        ),
    );
    edit(&rig, "[notification]\nthis is not valid toml\n");

    let (status, body) = test_route(&rig, &json!({"provider": "bark"})).await;
    assert_eq!(status, 200, "{body}");
    assert_eq!(body["success"], json!(true), "{body}");
    assert_eq!(body["providers_dispatched"], json!(["bark"]));
    assert_eq!(server.wait_for(1, Duration::from_secs(10)).len(), 1);
}

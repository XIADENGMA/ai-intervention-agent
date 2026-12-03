//! The routes that send judge by the settings that are saved when the request comes.
//!
//! The manager of the process was built from the settings of the start, and the settings page may
//! have saved others since. Python loads the file again before each decision. Each test gives the
//! manager one set of settings, saves the opposite set in the configuration, and shows that the
//! route follows the saved one. The system channel is never turned on, so no toast is raised.

use std::net::{Ipv4Addr, SocketAddr};
use std::time::Duration;

use ai_intervention_agent::config::{Config, NotificationConfig};
use ai_intervention_agent::i18n::get_locale_message;
use ai_intervention_agent::web::{self, AppState};
use aiia_contract::fake_bark::{FakeBark, Reply, Seen};
use axum::Router;
use axum::body::{Body, to_bytes};
use axum::extract::ConnectInfo;
use axum::http::{Request, StatusCode};
use serde_json::{Value, json};
use tower::ServiceExt;

const NEW_TASKS: &str = "/api/notify-new-tasks";
const SELF_TEST: &str = "/api/system/notifications/test";
/// How long a test waits for a push that a worker sends after the answer.
const WAIT: Duration = Duration::from_secs(5);
/// How long a test waits to be sure that no push comes.
const QUIET: Duration = Duration::from_millis(400);

/// Settings that send to `bark` and to no other channel.
fn sending(bark: &FakeBark) -> NotificationConfig {
    NotificationConfig {
        enabled: true,
        web_enabled: false,
        sound_enabled: false,
        system_enabled: false,
        bark_enabled: true,
        bark_url: format!("{}/push", bark.base_url()),
        bark_device_key: "saved-key".to_owned(),
        ..NotificationConfig::default()
    }
}

/// A Web UI whose manager holds `started`, and whose configuration holds `saved`.
fn web_ui(started: NotificationConfig, saved: NotificationConfig) -> Router {
    let state = AppState::for_tests_on(
        "127.0.0.1",
        8081,
        Config {
            notification: saved,
            ..Config::default()
        },
    );
    state.notifier.apply_config(started);
    web::app(state)
}

/// POST `body` as the page or the MCP process does, and read the answer, which must be a 200.
async fn post(app: &Router, path: &str, body: &str) -> Value {
    let mut request = Request::builder()
        .method("POST")
        .uri(path)
        .header("host", "127.0.0.1:8081")
        .header("content-type", "application/json")
        .body(Body::from(body.to_owned()))
        .expect("a request");
    request.extensions_mut().insert(ConnectInfo(SocketAddr::new(
        Ipv4Addr::LOCALHOST.into(),
        50_000,
    )));
    let response = app.clone().oneshot(request).await.expect("served");
    assert_eq!(response.status(), StatusCode::OK);
    let bytes = to_bytes(response.into_body(), 1 << 20)
        .await
        .expect("a body");
    serde_json::from_slice(&bytes).expect("a JSON answer")
}

fn pushed_key(seen: &Seen) -> Value {
    let body: Value = serde_json::from_str(&seen.body).expect("a JSON push");
    body["device_key"].clone()
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn new_tasks_are_pushed_with_the_settings_saved_since_the_start() {
    let bark = FakeBark::start(vec![Reply::success()]).expect("a fake Bark server");
    let app = web_ui(NotificationConfig::default(), sending(&bark));

    let answer = post(&app, NEW_TASKS, r#"{"taskIds": ["t-1"]}"#).await;

    assert_eq!(answer["status"], "success");
    let seen = bark.wait_for(1, WAIT);
    assert_eq!(seen.len(), 1);
    assert_eq!(pushed_key(&seen[0]), "saved-key");
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn new_tasks_are_skipped_when_the_saved_settings_turn_bark_off() {
    let bark = FakeBark::start(Vec::new()).expect("a fake Bark server");
    let saved_off = NotificationConfig {
        bark_enabled: false,
        ..sending(&bark)
    };
    let app = web_ui(sending(&bark), saved_off);

    let answer = post(&app, NEW_TASKS, r#"{"taskIds": ["t-1"]}"#).await;

    assert_eq!(answer["status"], "skipped");
    assert_eq!(
        answer["message"],
        get_locale_message("notify.barkDisabled", "en", &[])
    );
    assert!(bark.wait_for(1, QUIET).is_empty());
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn the_self_test_sends_with_the_settings_saved_since_the_start() {
    let bark = FakeBark::start(vec![Reply::success()]).expect("a fake Bark server");
    let app = web_ui(NotificationConfig::default(), sending(&bark));

    let answer = post(&app, SELF_TEST, r#"{"provider": "bark"}"#).await;

    assert_eq!(answer["success"], true);
    assert_eq!(answer["providers_dispatched"], json!(["bark"]));
    let seen = bark.wait_for(1, WAIT);
    assert_eq!(seen.len(), 1);
    assert_eq!(pushed_key(&seen[0]), "saved-key");
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn the_self_test_sends_nothing_when_the_saved_settings_turn_notifications_off() {
    let bark = FakeBark::start(Vec::new()).expect("a fake Bark server");
    let saved_off = NotificationConfig {
        enabled: false,
        ..sending(&bark)
    };
    let app = web_ui(sending(&bark), saved_off);

    let answer = post(&app, SELF_TEST, r#"{"provider": "bark"}"#).await;

    assert_eq!(answer["success"], false);
    assert_eq!(answer["providers_dispatched"], json!([]));
    assert!(bark.wait_for(1, QUIET).is_empty());
}

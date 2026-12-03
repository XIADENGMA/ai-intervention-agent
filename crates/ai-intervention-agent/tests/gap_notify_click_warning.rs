//! Mirrors of `TestTheWarningForAnEmptyBaseUrl` in `tests/test_bark_click_url_mcp_path_r778.py`
//! (3 of the 8 cases of that file).
//!
//! The other five cases are locked by the `mcp-notifier` slice: the metadata that the MCP tool
//! hands to the notifier (`TestTheMetadataTheNotificationGets`, 3 cases) and the push that the
//! real manager and the Bark channel make from it (`TestWhatBarkReceives`, 2 cases). See
//! `api/mcp-notifier.md` and `tests/mcp_notifier.rs`.
//!
//! The Python tests replace the logger and the HTTP session. These tests run the Bark channel on
//! a stand-in Bark server and read what the thread logs, so the push and the warning are both
//! the real ones. The warning is in English in Rust, with the same facts as in Python: what the
//! template rendered to, and the setting that a user changes.

mod gap_notify_support;

use std::sync::Arc;
use std::time::Duration;

use ai_intervention_agent::clock::SystemClock;
use ai_intervention_agent::config::model::NotificationConfig;
use ai_intervention_agent::notify::models::{
    NotificationEvent, NotificationTrigger, NotificationType,
};
use ai_intervention_agent::notify::providers::NotificationProvider;
use ai_intervention_agent::notify::providers::bark::BarkNotificationProvider;
use ai_intervention_agent::notify::settings::SettingsHandle;
use aiia_contract::fake_bark::FakeBark;
use gap_notify_support::{Line, Logs};
use serde_json::{Value, json};
use tracing::Level;

const TASK_ID: &str = "t-notify";
const EXTERNAL: &str = "http://192.168.1.50:18998";

/// What `send` did: the answer, the body that reached the server and the warnings.
struct Sent {
    ok: bool,
    pushed: Value,
    warnings: Vec<Line>,
}

/// `_bark_provider` and `_event`: Bark is on with a click action, the template is the one given,
/// and the event carries the task id and whatever `metadata` adds.
async fn send(template: &str, metadata: Value) -> Sent {
    let server = FakeBark::start(Vec::new()).expect("a stand-in Bark server");
    let config = NotificationConfig {
        bark_enabled: true,
        bark_url: format!("{}/push", server.base_url()),
        bark_device_key: "ABCDEF1234567890abcdef".to_owned(),
        bark_action: "url".to_owned(),
        bark_url_template: template.to_owned(),
        ..NotificationConfig::default()
    };
    let provider =
        BarkNotificationProvider::new(SettingsHandle::new(config), Arc::new(SystemClock::new()));
    let mut event = NotificationEvent::new(
        "r778",
        "title",
        "message",
        NotificationTrigger::Immediate,
        1_700_000_000.0,
    );
    event.types = vec![NotificationType::Bark];
    event.metadata.insert("task_id".to_owned(), json!(TASK_ID));
    for (key, value) in metadata.as_object().cloned().unwrap_or_default() {
        event.metadata.insert(key, value);
    }

    let (logs, guard) = Logs::capture();
    let delivery = provider.send(&event).await.expect("the channel answers");
    drop(guard);
    provider.close();
    let seen = server.wait_for(1, Duration::from_secs(10));
    assert_eq!(seen.len(), 1, "one push");
    Sent {
        ok: delivery.ok,
        pushed: serde_json::from_str(&seen[0].body).expect("a JSON push"),
        warnings: logs.at_least(Level::WARN),
    }
}

/// `test_it_names_the_cause_and_the_setting`: the template needs `{base_url}` and the event has
/// none. The push goes out with no link, and one warning says what the template came to and which
/// setting fills the gap.
#[tokio::test]
async fn the_warning_names_the_cause_and_the_setting() {
    let sent = send("{base_url}/?task_id={task_id}", json!({})).await;
    assert!(sent.ok);
    assert!(sent.pushed.get("url").is_none(), "{}", sent.pushed);
    assert_eq!(sent.warnings.len(), 1, "{:?}", sent.warnings);
    let text = &sent.warnings[0].text;
    assert!(text.contains("/?task_id="), "{text}");
    assert!(text.contains("external_base_url"), "{text}");
}

/// `test_a_template_without_a_base_url_placeholder_gets_no_such_hint`: a template that has no
/// `{base_url}` is not the fault of a missing base URL, so the warning does not send the user
/// to that setting.
#[tokio::test]
async fn a_template_without_a_base_url_placeholder_gets_no_such_hint() {
    let sent = send("ai.local/?task_id={task_id}", json!({})).await;
    assert!(sent.ok);
    assert!(sent.pushed.get("url").is_none(), "{}", sent.pushed);
    assert_eq!(sent.warnings.len(), 1, "{:?}", sent.warnings);
    assert!(
        !sent.warnings[0].text.contains("external_base_url"),
        "{}",
        sent.warnings[0].text
    );
}

/// `test_a_known_base_url_still_renders_the_link`: with a base URL in the metadata the push has
/// the link, and nothing is warned about.
#[tokio::test]
async fn a_known_base_url_still_renders_the_link() {
    let sent = send(
        "{base_url}/?task_id={task_id}",
        json!({"base_url": EXTERNAL}),
    )
    .await;
    assert!(sent.ok);
    assert_eq!(
        sent.pushed["url"],
        json!(format!("{EXTERNAL}/?task_id={TASK_ID}"))
    );
    assert!(sent.warnings.is_empty(), "{:?}", sent.warnings);
}

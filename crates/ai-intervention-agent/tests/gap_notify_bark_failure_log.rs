//! A Bark push that fails must not write its address into the log.
//!
//! The address of a Bark server often holds a secret: the device key as a path segment
//! (`https://host/<key>`), a token in the query (`?token=…`), a password in the user info. reqwest
//! names the address after the kind of a failure, as in `error sending request for url (…)`. httpx,
//! which the Python provider uses, never does: its text for a refused connection is
//! `[Errno 61] Connection refused`. So the log of the Python release holds no secret, and the log
//! of this one must not hold one either. A recent-logs route, the file `logs/web_ui.log` and the
//! standard error of the Web UI all show these lines.
//!
//! The cases are the ones that the review of round 15 found with a probe on a refused connection.
//! The text of a failure is logged in two places: a push that could not be sent, and a withdrawal
//! that failed. Each has a test.

use std::sync::{Arc, Mutex, PoisonError};
use std::time::Duration;

use ai_intervention_agent::clock::SystemClock;
use ai_intervention_agent::config::model::NotificationConfig;
use ai_intervention_agent::notify::models::{
    NotificationEvent, NotificationTrigger, NotificationType,
};
use ai_intervention_agent::notify::providers::NotificationProvider;
use ai_intervention_agent::notify::providers::bark::BarkNotificationProvider;
use ai_intervention_agent::notify::settings::SettingsHandle;
use aiia_contract::fake_bark::{FakeBark, Reply, closed_port_url};
use serde_json::Value;
use tracing::field::{Field, Visit};
use tracing::{Event, Subscriber};
use tracing_subscriber::Layer;
use tracing_subscriber::layer::{Context, SubscriberExt};

/// A path segment, a query value and a password that stand for secrets. None of them may reach a
/// log line.
const PATH_SECRET: &str = "pMxQ8vB2nK5tR7wY9zA1bKEY";
const QUERY_SECRET: &str = "tokQ7w3Zr9Lm2Xv5Np8Dd4Hs";
const PASSWORD_SECRET: &str = "pw9Zk2Lq7Xm4Tn6Rb8Vc";

/// Every line that the code under test logs, at every level, with the text of every field.
#[derive(Clone, Default)]
struct Lines(Arc<Mutex<Vec<String>>>);

struct Text(String);

impl Visit for Text {
    fn record_debug(&mut self, field: &Field, value: &dyn std::fmt::Debug) {
        self.0 = format!("{}{}={value:?} ", self.0, field.name());
    }
}

impl<S: Subscriber> Layer<S> for Lines {
    fn on_event(&self, event: &Event<'_>, _context: Context<'_, S>) {
        let mut text = Text(String::new());
        event.record(&mut text);
        self.0
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .push(text.0);
    }
}

fn config(url: &str) -> NotificationConfig {
    NotificationConfig {
        bark_enabled: true,
        bark_url: url.to_owned(),
        bark_device_key: "KEY123".to_owned(),
        bark_icon: String::new(),
        bark_action: "none".to_owned(),
        bark_url_template: String::new(),
        ..NotificationConfig::default()
    }
}

fn event() -> NotificationEvent {
    let mut event = NotificationEvent::new(
        "r1500",
        "Title",
        "Message",
        NotificationTrigger::Immediate,
        1_700_000_000.0,
    );
    event.types = vec![NotificationType::Bark];
    event
}

/// One push to `url` that cannot connect. The lines that were logged, and whether it was delivered.
async fn failed_push(url: &str) -> (Vec<String>, bool) {
    let lines = Lines::default();
    let _guard =
        tracing::subscriber::set_default(tracing_subscriber::registry().with(lines.clone()));
    let provider = BarkNotificationProvider::new(
        SettingsHandle::new(config(url)),
        Arc::new(SystemClock::new()),
    );
    let delivery = provider.send(&event()).await.expect("the channel answers");
    provider.close();
    let logged = lines
        .0
        .lock()
        .unwrap_or_else(PoisonError::into_inner)
        .clone();
    (logged, delivery.ok)
}

/// Where nothing listens, with `tail` after the host and the port.
fn refused(tail: &str) -> String {
    closed_port_url().expect("a closed port") + tail
}

#[tokio::test]
async fn a_refused_push_does_not_log_the_secrets_of_the_address() {
    let cases = [
        ("a key in the path", refused(&format!("/{PATH_SECRET}"))),
        (
            "a key in the path and a token in the query",
            refused(&format!("/{PATH_SECRET}/push?token={QUERY_SECRET}")),
        ),
        (
            "a token in the query",
            refused(&format!("/push?token={QUERY_SECRET}")),
        ),
        (
            "a password in the user info",
            refused("/push").replacen("http://", &format!("http://bark:{PASSWORD_SECRET}@"), 1),
        ),
    ];
    for (label, url) in cases {
        let (lines, delivered) = failed_push(&url).await;
        assert!(!delivered, "{label}: a closed port cannot take a push");
        let failure: Vec<&String> = lines
            .iter()
            .filter(|line| line.contains("Bark push could not be sent"))
            .collect();
        assert!(
            !failure.is_empty(),
            "{label}: the failure is not logged at all: {lines:?}"
        );
        for line in &lines {
            for secret in [PATH_SECRET, QUERY_SECRET, PASSWORD_SECRET] {
                assert!(
                    !line.contains(secret),
                    "{label}: the line holds a secret of the address ({secret}): {line}"
                );
            }
        }
        // The reason is still there. A person who reads the log must be able to tell a refused
        // connection from a timeout.
        assert!(
            failure
                .iter()
                .any(|line| line.contains("error sending request")),
            "{label}: the reason was cut away: {failure:?}"
        );
    }
}

/// The push of a task to a server that cuts every connection, and then the withdrawal of that
/// push. The push may have reached the server, so the withdrawal is owed. The lines that were
/// logged, and whether the withdrawal was accepted.
async fn cut_push_and_withdrawal(url: &str) -> (Vec<String>, bool) {
    let lines = Lines::default();
    let _guard =
        tracing::subscriber::set_default(tracing_subscriber::registry().with(lines.clone()));
    let mut settings = config(url);
    settings.bark_retract = true;
    settings.retry_count = 0;
    let provider =
        BarkNotificationProvider::new(SettingsHandle::new(settings), Arc::new(SystemClock::new()));
    let mut task_event = event();
    task_event
        .metadata
        .insert("task_id".to_owned(), Value::from("task-r1500"));
    let delivery = provider
        .send(&task_event)
        .await
        .expect("the channel answers");
    assert!(
        !delivery.ok,
        "a server that cuts the connection takes no push"
    );
    let withdrawn = provider.retract("task-r1500", None).await;
    provider.close();
    let logged = lines
        .0
        .lock()
        .unwrap_or_else(PoisonError::into_inner)
        .clone();
    (logged, withdrawn)
}

#[tokio::test]
async fn a_failed_withdrawal_does_not_log_the_secrets_of_the_address() {
    let cut = Reply {
        abort: true,
        ..Reply::success()
    };
    let server = FakeBark::start(vec![cut.clone(), cut]).expect("a fake Bark server");
    let url = format!(
        "{}/{PATH_SECRET}/push?token={QUERY_SECRET}",
        server.base_url()
    );
    let (lines, withdrawn) = cut_push_and_withdrawal(&url).await;
    assert!(
        !withdrawn,
        "a server that cuts the connection takes nothing back"
    );
    // Both requests reached the server: the push and the withdrawal.
    assert_eq!(server.wait_for(2, Duration::from_secs(5)).len(), 2);
    for wanted in [
        "Bark push could not be sent",
        "withdrawing a Bark push failed",
    ] {
        assert!(
            lines.iter().any(|line| line.contains(wanted)),
            "no line says {wanted:?}: {lines:?}"
        );
    }
    for line in &lines {
        for secret in [PATH_SECRET, QUERY_SECRET] {
            assert!(
                !line.contains(secret),
                "the line holds a secret of the address ({secret}): {line}"
            );
        }
    }
}

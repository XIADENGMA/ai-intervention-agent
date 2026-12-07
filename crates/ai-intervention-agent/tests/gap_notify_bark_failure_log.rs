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
//! that failed. Four tests read the lines that the provider logs: a refused connection (three forms
//! of the address), a password in the user info, a timeout and a withdrawal. The fifth runs the push
//! and the withdrawal through the log engine of the Web UI (its layer, its sanitizer, its ring and
//! the writer behind the file), because that is where a person reads them.

use std::io::{self, Write};
use std::sync::{Arc, Mutex, PoisonError};
use std::time::Duration;

use ai_intervention_agent::clock::SystemClock;
use ai_intervention_agent::config::model::NotificationConfig;
use ai_intervention_agent::logging::{Logging, Zone};
use ai_intervention_agent::notify::models::{
    NotificationEvent, NotificationTrigger, NotificationType,
};
use ai_intervention_agent::notify::providers::NotificationProvider;
use ai_intervention_agent::notify::providers::bark::BarkNotificationProvider;
use ai_intervention_agent::notify::settings::SettingsHandle;
use aiia_contract::fake_bark::{FakeBark, Reply, closed_port_url};
use serde_json::Value;
use tracing::field::{Field, Visit};
use tracing::subscriber::DefaultGuard;
use tracing::{Event, Subscriber};
use tracing_subscriber::Layer;
use tracing_subscriber::layer::{Context, SubscriberExt};

/// A path segment, a query value and a password that stand for secrets. None of them may reach a
/// log line.
const PATH_SECRET: &str = "pMxQ8vB2nK5tR7wY9zA1bKEY";
const QUERY_SECRET: &str = "tokQ7w3Zr9Lm2Xv5Np8Dd4Hs";
const PASSWORD_SECRET: &str = "pw9Zk2Lq7Xm4Tn6Rb8Vc";

/// The words after `error sending request` that name the kind of a failure: hyper-util writes
/// `tcp connect error` for a refused connection, reqwest writes `operation timed out` for a
/// timeout. A person who reads the log tells the two apart by these words, so the tests look for
/// them. If an upgrade rewords one of them, change the constant.
const REFUSED: &str = "tcp connect error";
const TIMED_OUT: &str = "operation timed out";
/// The words that a cut connection leaves in the text of a failure, in the line of the push and in
/// the line of the withdrawal that follows it (hyper writes them). If an upgrade rewords them,
/// change the constant.
const CUT: &str = "connection closed before message completed";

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

impl Lines {
    fn all(&self) -> Vec<String> {
        self.0
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .clone()
    }
}

/// Keeps every line for the length of the test. The guard puts the subscriber back when it drops.
fn capture() -> (Lines, DefaultGuard) {
    let lines = Lines::default();
    let guard =
        tracing::subscriber::set_default(tracing_subscriber::registry().with(lines.clone()));
    (lines, guard)
}

/// The writer behind the file `logs/web_ui.log`, and behind the standard error of the Web UI, as
/// far as the test can tell: it keeps the bytes that the engine writes.
#[derive(Clone, Default)]
struct Written(Arc<Mutex<Vec<u8>>>);

impl Write for Written {
    fn write(&mut self, bytes: &[u8]) -> io::Result<usize> {
        self.0
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .extend_from_slice(bytes);
        Ok(bytes.len())
    }

    fn flush(&mut self) -> io::Result<()> {
        Ok(())
    }
}

impl Written {
    fn text(&self) -> String {
        let bytes = self
            .0
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .clone();
        String::from_utf8_lossy(&bytes).into_owned()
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

fn provider(settings: NotificationConfig) -> BarkNotificationProvider {
    BarkNotificationProvider::new(SettingsHandle::new(settings), Arc::new(SystemClock::new()))
}

/// One push with `settings`. Whether it was delivered.
async fn push_with(settings: NotificationConfig) -> bool {
    let provider = provider(settings);
    let delivery = provider.send(&event()).await.expect("the channel answers");
    provider.close();
    delivery.ok
}

/// The failure of a push is logged, no line holds a secret of the address, and the reason is
/// still there, in the words of `reason`: a person who reads the log must be able to tell a
/// refused connection from a timeout.
fn assert_failure_logged_without_secrets(label: &str, lines: &[String], reason: &str) {
    let failure: Vec<&String> = lines
        .iter()
        .filter(|line| line.contains("Bark push could not be sent"))
        .collect();
    assert!(
        !failure.is_empty(),
        "{label}: the failure is not logged at all: {lines:?}"
    );
    for line in lines {
        for secret in [PATH_SECRET, QUERY_SECRET, PASSWORD_SECRET] {
            assert!(
                !line.contains(secret),
                "{label}: the line holds a secret of the address ({secret}): {line}"
            );
        }
    }
    assert!(
        failure.iter().any(|line| line.contains(reason)),
        "{label}: the failure line does not say {reason:?}, the reason was cut away: {failure:?}"
    );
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
    ];
    for (label, url) in cases {
        let (lines, _guard) = capture();
        let delivered = push_with(config(&url)).await;
        assert!(!delivered, "{label}: a closed port cannot take a push");
        assert_failure_logged_without_secrets(label, &lines.all(), REFUSED);
    }
}

/// The password form. This test was green before the fix, and it stays green when the fix is
/// switched off: the provider moves the user info into an Authorization header and sends reqwest
/// the address without it (`basic_authorization` and `connect_url` in `notify/httpx_url.rs`), so
/// reqwest never names the password. The test records that second line
/// of defence. It turns red only when the provider sends the address as typed and the failure
/// text still holds the address.
#[tokio::test]
async fn a_password_in_the_user_info_does_not_reach_the_log() {
    let url = refused("/push").replacen("http://", &format!("http://bark:{PASSWORD_SECRET}@"), 1);
    let (lines, _guard) = capture();
    let delivered = push_with(config(&url)).await;
    assert!(!delivered, "a closed port cannot take a push");
    assert_failure_logged_without_secrets("a password in the user info", &lines.all(), REFUSED);
}

/// A server that answers after the time that the provider waits. A timeout is another kind of
/// failure than a refused connection, and reqwest names the address in its text as well.
#[tokio::test]
async fn a_push_that_times_out_does_not_log_the_secrets_of_the_address() {
    let slow = Reply {
        delay_ms: 2_500,
        ..Reply::success()
    };
    let server = FakeBark::start(vec![slow]).expect("a fake Bark server");
    let url = format!(
        "{}/{PATH_SECRET}/push?token={QUERY_SECRET}",
        server.base_url()
    );
    let mut settings = config(&url);
    settings.bark_timeout = 1;
    let (lines, _guard) = capture();
    let delivered = push_with(settings).await;
    assert!(!delivered, "an answer that comes too late takes no push");
    assert_failure_logged_without_secrets("a timeout", &lines.all(), TIMED_OUT);
}

/// The push of a task to a server that cuts every connection, and then the withdrawal of that
/// push. The push may have reached the server, so the withdrawal is owed, and the task ending is
/// what sends it: the call of `retract` is the second request (without it the server sees one).
/// Whether the withdrawal was accepted.
async fn cut_push_and_withdrawal(url: &str) -> bool {
    let mut settings = config(url);
    settings.bark_retract = true;
    settings.retry_count = 0;
    let provider = provider(settings);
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
    withdrawn
}

/// A server that cuts the first two connections: the push and the withdrawal.
fn cutting_server() -> (FakeBark, String) {
    let cut = Reply {
        abort: true,
        ..Reply::success()
    };
    let server = FakeBark::start(vec![cut.clone(), cut]).expect("a fake Bark server");
    let url = format!(
        "{}/{PATH_SECRET}/push?token={QUERY_SECRET}",
        server.base_url()
    );
    (server, url)
}

#[tokio::test]
async fn a_failed_withdrawal_does_not_log_the_secrets_of_the_address() {
    let (server, url) = cutting_server();
    let (lines, _guard) = capture();
    let withdrawn = cut_push_and_withdrawal(&url).await;
    assert!(
        !withdrawn,
        "a server that cuts the connection takes nothing back"
    );
    // Both requests reached the server: the push and the withdrawal.
    assert_eq!(server.wait_for(2, Duration::from_secs(5)).len(), 2);
    let lines = lines.all();
    // Both lines say that the connection was cut. The withdrawal line is the one that nothing
    // else reads, so its reason is checked on its own.
    for wanted in [
        "Bark push could not be sent",
        "withdrawing a Bark push failed",
    ] {
        let line = lines
            .iter()
            .find(|line| line.contains(wanted))
            .unwrap_or_else(|| panic!("no line says {wanted:?}: {lines:?}"));
        assert!(
            line.contains(CUT),
            "the line that says {wanted:?} does not say {CUT:?}, the reason was cut away: {line}"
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

/// The lines of the provider go through the log engine of the Web UI: its `tracing` layer, its
/// sanitizer (which cannot find a key of 22 letters in a path), its ring (the recent-logs route
/// reads it) and its writer (the file `logs/web_ui.log` and the standard error). Neither the text
/// that the writer got nor an entry of the ring may hold a secret of the address, and both must
/// still say that the push failed and that its withdrawal failed.
#[tokio::test]
async fn the_log_engine_of_the_web_ui_keeps_the_secrets_out_of_its_file_and_its_ring() {
    let written = Written::default();
    let engine = Logging::new(
        Arc::new(SystemClock::new()),
        Box::new(written.clone()),
        Zone::Fixed(0),
    );
    let _guard =
        tracing::subscriber::set_default(tracing_subscriber::registry().with(engine.layer()));

    let url = refused(&format!("/{PATH_SECRET}/push?token={QUERY_SECRET}"));
    assert!(
        !push_with(config(&url)).await,
        "a closed port takes no push"
    );
    let (server, url) = cutting_server();
    assert!(!cut_push_and_withdrawal(&url).await);
    assert_eq!(server.wait_for(2, Duration::from_secs(5)).len(), 2);

    let file = written.text();
    let ring: Vec<String> = engine
        .recent_logs(None)
        .into_iter()
        .map(|entry| entry.message)
        .collect();
    for (place, text) in [("the file", file.clone()), ("the ring", ring.join("\n"))] {
        for wanted in [
            "Bark push could not be sent",
            "withdrawing a Bark push failed",
        ] {
            assert!(
                text.contains(wanted),
                "{place} has no line that says {wanted:?}: {text}"
            );
        }
        for secret in [PATH_SECRET, QUERY_SECRET] {
            assert!(
                !text.contains(secret),
                "{place} holds a secret of the address ({secret}): {text}"
            );
        }
        assert!(
            text.contains(REFUSED),
            "{place}: the line does not say {REFUSED:?}, the reason was cut away: {text}"
        );
        // Every failure line says why, the line of the withdrawal too: a refused push says
        // `REFUSED`, the cut push and the cut withdrawal say `CUT`.
        let failure_lines: Vec<&str> = text
            .lines()
            .filter(|line| {
                line.contains("Bark push could not be sent")
                    || line.contains("withdrawing a Bark push failed")
            })
            .collect();
        assert_eq!(
            failure_lines.len(),
            3,
            "{place}: the refused push, the cut push and the cut withdrawal each log one line: {text}"
        );
        for line in failure_lines {
            assert!(
                line.contains(REFUSED) || line.contains(CUT),
                "{place}: a failure line does not say why, the reason was cut away: {line}"
            );
        }
    }
}

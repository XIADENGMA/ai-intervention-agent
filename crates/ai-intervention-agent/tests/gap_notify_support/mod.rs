//! What the `gap_notify_*` tests share: the Web UI of the crate in process, on a config that a
//! test builds, one request at a time.
//!
//! Each test names the Python tests that it mirrors. A test makes the same assertion as its
//! Python twin, so the expected values below are the ones that the Python test writes by hand.

#![allow(dead_code)]

use std::net::SocketAddr;
use std::path::PathBuf;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::{Arc, Mutex, PoisonError};

use ai_intervention_agent::clock::{ManualClock, SystemClock};
use ai_intervention_agent::config::model::NotificationConfig;
use ai_intervention_agent::config::{Config, ConfigHandle, ConfigManager};
use ai_intervention_agent::notify::manager::{NotificationManager, NotificationRequest};
use ai_intervention_agent::notify::models::{NotificationEvent, NotificationType};
use ai_intervention_agent::notify::providers::{Delivery, NotificationProvider, ProviderError};
use ai_intervention_agent::notify::settings::SettingsHandle;
use ai_intervention_agent::tasks::TaskQueue;
use ai_intervention_agent::web::hosts::FixedCards;
use ai_intervention_agent::web::state::WebSettings;
use ai_intervention_agent::web::system_host::HostServices;
use ai_intervention_agent::web::{self, AppState};
use axum::Router;
use axum::body::{Body, to_bytes};
use axum::extract::ConnectInfo;
use axum::http::Request;
use futures_util::future::BoxFuture;
use serde_json::{Map, Value};
use tempfile::TempDir;
use tower::ServiceExt;
use tracing::field::{Field, Visit};
use tracing::subscriber::DefaultGuard;
use tracing::{Event, Level, Subscriber};
use tracing_subscriber::Layer;
use tracing_subscriber::layer::{Context, SubscriberExt};

pub const PORT: u16 = 8081;

/// What a caller sees of an answer.
pub struct Answer {
    pub status: u16,
    pub text: String,
}

impl Answer {
    /// The answer as JSON. The routes under test answer in JSON.
    pub fn json(&self) -> Value {
        serde_json::from_str(&self.text)
            .unwrap_or_else(|error| panic!("a JSON answer, got {:?}: {error}", self.text))
    }
}

/// An app with a config and a notification manager that no test shares. The limiter is new, so a
/// test sends the requests of one case to one rig and the next case to another.
pub struct Rig {
    pub state: AppState,
    app: Router,
    /// The config file of a rig that has one.
    pub file: Option<PathBuf>,
    /// The clock of the app. It moves only when a test moves it.
    pub clock: Arc<ManualClock>,
    /// The machine that the host routes see, when a test replaces it.
    services: Option<HostServices>,
    // The directory holds the file.
    _dir: Option<TempDir>,
}

impl Rig {
    /// A config with no file. Sections are read from and written to the typed config.
    pub fn in_memory() -> Self {
        Self::on(Arc::new(ConfigHandle::new(Config::default())), None, None)
    }

    /// A config that starts from `config`, with no file.
    pub fn with_config(config: Config) -> Self {
        Self::on(Arc::new(ConfigHandle::new(config)), None, None)
    }

    /// A real config manager on a file with this content. The file may be broken on purpose.
    pub fn on_file(content: &[u8]) -> Self {
        let dir = tempfile::tempdir().expect("a temporary directory");
        let file = dir.path().join("config.toml");
        std::fs::write(&file, content).expect("write the file");
        let handle = ConfigHandle::open(&file.to_string_lossy());
        Self::on(handle, Some(file), Some(dir))
    }

    /// A config on a manager that the test opened, for a test that needs its own timers.
    pub fn on_manager(manager: ConfigManager, file: PathBuf, dir: TempDir) -> Self {
        Self::on(ConfigHandle::with_manager(manager), Some(file), Some(dir))
    }

    /// The manager behind the config of a rig that has a file.
    pub fn manager(&self) -> &ConfigManager {
        self.state.config.manager().expect("a rig with a file")
    }

    fn on(config: Arc<ConfigHandle>, file: Option<PathBuf>, dir: Option<TempDir>) -> Self {
        let clock = Arc::new(ManualClock::new(1_700_000_000.25));
        let tasks = Arc::new(TaskQueue::new(10, None, clock.clone()));
        let notifier = Arc::new(NotificationManager::new(
            SettingsHandle::default(),
            clock.clone(),
            None,
        ));
        let state = AppState::with_parts(
            "127.0.0.1".to_owned(),
            PORT,
            config,
            WebSettings::default(),
            clock.clone(),
            Arc::new(FixedCards::default()),
            tasks,
            notifier,
        );
        Self {
            app: web::app(state.clone()),
            state,
            file,
            clock,
            services: None,
            _dir: dir,
        }
    }

    /// Give the host routes this machine instead of the real one.
    pub fn with_services(mut self, services: HostServices) -> Self {
        self.services = Some(services);
        self
    }

    /// Send one request from the loopback address and read the answer.
    pub async fn request(
        &self,
        method: &str,
        path: &str,
        headers: &[(&str, &str)],
        body: Option<Vec<u8>>,
    ) -> Answer {
        let mut builder = Request::builder()
            .method(method)
            .uri(path)
            .header("host", format!("127.0.0.1:{PORT}"));
        for (name, value) in headers {
            builder = builder.header(*name, *value);
        }
        let payload = body.unwrap_or_default();
        let mut request = builder.body(Body::from(payload)).expect("a request");
        request
            .extensions_mut()
            .insert(ConnectInfo(SocketAddr::from(([127, 0, 0, 1], 50_000))));
        if let Some(services) = &self.services {
            request.extensions_mut().insert(services.clone());
        }
        let response = self.app.clone().oneshot(request).await.expect("served");
        let (parts, body) = response.into_parts();
        let bytes = to_bytes(body, 1 << 26).await.expect("a body");
        Answer {
            status: parts.status.as_u16(),
            text: String::from_utf8(bytes.to_vec()).expect("an answer in UTF-8"),
        }
    }

    /// POST a JSON body.
    pub async fn post(&self, path: &str, body: &Value) -> Answer {
        self.post_with(path, &[], body).await
    }

    /// POST a JSON body with more headers, such as `Accept-Language`.
    pub async fn post_with(&self, path: &str, headers: &[(&str, &str)], body: &Value) -> Answer {
        let mut all = vec![("content-type", "application/json")];
        all.extend_from_slice(headers);
        let bytes = serde_json::to_vec(body).expect("a body");
        self.request("POST", path, &all, Some(bytes)).await
    }

    /// POST raw text as a JSON body, as a caller can write what `serde_json` would not.
    pub async fn post_text(&self, path: &str, text: &str) -> Answer {
        self.request(
            "POST",
            path,
            &[("content-type", "application/json")],
            Some(text.as_bytes().to_vec()),
        )
        .await
    }

    /// GET a path.
    pub async fn get(&self, path: &str) -> Answer {
        self.request("GET", path, &[], None).await
    }

    /// POST nothing, as the reset button does.
    pub async fn post_empty(&self, path: &str) -> Answer {
        self.request("POST", path, &[], None).await
    }

    /// The settings of the notification manager as JSON.
    pub fn manager_config(&self) -> Value {
        serde_json::to_value(&*self.state.notifier.config()).expect("the settings serialize")
    }

    /// Give the manager the defaults with some keys changed, as a test of the manager sets up
    /// its object before it calls the route.
    pub fn start_manager(&self, changes: &Value) {
        let mut start =
            serde_json::to_value(NotificationConfig::default()).expect("the defaults serialize");
        for (key, value) in changes.as_object().expect("an object of changes") {
            start[key.as_str()] = value.clone();
        }
        self.state
            .notifier
            .apply_config(serde_json::from_value(start).expect("a config of the manager"));
    }

    /// Everything that a refused request must leave as it was: the settings of the manager, the
    /// channels it has and every section of the config.
    pub fn everything(&self) -> Value {
        serde_json::json!({
            "manager": self.manager_config(),
            "providers": self.providers(),
            "config": serde_json::to_value(&*self.state.config.snapshot()).expect("the config serializes"),
        })
    }

    /// One section of the config as it stands now.
    pub fn section(&self, name: &str) -> Map<String, Value> {
        match serde_json::to_value(&*self.state.config.snapshot()) {
            Ok(Value::Object(mut sections)) => match sections.remove(name) {
                Some(Value::Object(section)) => section,
                _ => Map::new(),
            },
            _ => Map::new(),
        }
    }

    /// Write keys over a section of the config.
    pub fn set_section(&self, name: &str, keys: &Value) {
        let changes = keys.as_object().cloned().unwrap_or_default();
        self.state
            .config
            .update(name, &changes)
            .expect("the section takes the keys");
    }

    /// The names of the channels that the manager has, sorted.
    pub fn providers(&self) -> Vec<String> {
        providers_of(&self.state.notifier)
    }
}

impl Drop for Rig {
    fn drop(&mut self) {
        // The manager of a file saves what waits when it stops, which the temporary directory
        // must outlive.
        if let Some(manager) = self.state.config.manager() {
            manager.shutdown();
        }
    }
}

/// The names of the channels of a manager, sorted.
pub fn providers_of(notifier: &NotificationManager) -> Vec<String> {
    let status = notifier.get_status();
    let mut names: Vec<String> = status["providers"]
        .as_array()
        .expect("providers")
        .iter()
        .map(|name| name.as_str().expect("a name").to_owned())
        .collect();
    names.sort();
    names
}

// ---------------------------------------------------------------------------------- the log

/// One line of the log: how severe it is, the module that wrote it, and the text of its message
/// and fields.
#[derive(Clone, Debug)]
pub struct Line {
    pub level: Level,
    pub target: String,
    pub text: String,
}

/// The lines that the thread of a test logs while the guard of [`Logs::capture`] lives. Work that
/// runs on another thread is not seen, so a test that awaits uses a current-thread runtime. That
/// is what `#[tokio::test]` builds.
#[derive(Clone, Default)]
pub struct Logs(Arc<Mutex<Vec<Line>>>);

/// The message of an event, then its fields as `name=value`.
struct Text(String);

impl Visit for Text {
    fn record_debug(&mut self, field: &Field, value: &dyn std::fmt::Debug) {
        if !self.0.is_empty() {
            self.0.push(' ');
        }
        if field.name() == "message" {
            self.0.push_str(&format!("{value:?}"));
        } else {
            self.0.push_str(&format!("{}={value:?}", field.name()));
        }
    }
}

impl<S: Subscriber> Layer<S> for Logs {
    fn on_event(&self, event: &Event<'_>, _context: Context<'_, S>) {
        let mut text = Text(String::new());
        event.record(&mut text);
        let meta = event.metadata();
        self.0
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .push(Line {
                level: *meta.level(),
                target: meta.target().to_owned(),
                text: text.0,
            });
    }
}

/// Runs an action when the `nth` line that has `needle` in it is logged. The action runs inside
/// the call that logs, on the thread of the test, so a test can put an event at an exact point
/// of the code under test, as the Python tests do with their gated executor. What the action
/// logs itself is not seen: `tracing` drops the events that a subscriber causes.
struct Hook {
    needle: &'static str,
    nth: usize,
    seen: AtomicUsize,
    action: Box<dyn Fn() + Send + Sync>,
}

impl<S: Subscriber> Layer<S> for Hook {
    fn on_event(&self, event: &Event<'_>, _context: Context<'_, S>) {
        let mut text = Text(String::new());
        event.record(&mut text);
        if text.0.contains(self.needle) && self.seen.fetch_add(1, Ordering::SeqCst) + 1 == self.nth
        {
            (self.action)();
        }
    }
}

impl Logs {
    /// Start to collect the events of this thread. Keep the guard for as long as the test logs.
    pub fn capture() -> (Self, DefaultGuard) {
        let logs = Self::default();
        let guard =
            tracing::subscriber::set_default(tracing_subscriber::registry().with(logs.clone()));
        (logs, guard)
    }

    /// [`Logs::capture`], and `action` runs when the `nth` line with `needle` in its text is
    /// logged. The line is in the log before the action runs.
    pub fn capture_hooked(
        needle: &'static str,
        nth: usize,
        action: impl Fn() + Send + Sync + 'static,
    ) -> (Self, DefaultGuard) {
        let logs = Self::default();
        let hook = Hook {
            needle,
            nth,
            seen: AtomicUsize::new(0),
            action: Box::new(action),
        };
        let guard = tracing::subscriber::set_default(
            tracing_subscriber::registry().with(logs.clone()).with(hook),
        );
        (logs, guard)
    }

    pub fn lines(&self) -> Vec<Line> {
        self.0
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .clone()
    }

    /// The lines of `level` and the levels that are more severe.
    pub fn at_least(&self, level: Level) -> Vec<Line> {
        // `tracing` orders the levels by how much they say: `ERROR` is the smallest.
        self.lines()
            .into_iter()
            .filter(|line| line.level <= level)
            .collect()
    }
}

// ----------------------------------------------------------------------- scripted channels

/// What a scripted channel does with an event.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Outcome {
    /// The push goes out.
    Sent,
    /// The channel answers that it did not send.
    Refused,
    /// The channel fails with an error, as a Python provider does when it raises.
    Raises,
}

/// A channel that answers as the test says, and counts its calls.
pub struct Script {
    kind: NotificationType,
    outcome: Mutex<Outcome>,
    /// The text of the error that [`Outcome::Raises`] gives.
    error_text: Mutex<String>,
    calls: AtomicUsize,
}

impl Script {
    pub fn new(kind: NotificationType, outcome: Outcome) -> Arc<Self> {
        Arc::new(Self {
            kind,
            outcome: Mutex::new(outcome),
            error_text: Mutex::new("boom".to_owned()),
            calls: AtomicUsize::new(0),
        })
    }

    /// Say what the error of a channel that raises is.
    pub fn error_text(&self, text: &str) {
        *self
            .error_text
            .lock()
            .unwrap_or_else(PoisonError::into_inner) = text.to_owned();
    }

    /// Change what the next calls do, as `provider.send.return_value = ...` does in Python.
    pub fn set(&self, outcome: Outcome) {
        *self.outcome.lock().unwrap_or_else(PoisonError::into_inner) = outcome;
    }

    pub fn calls(&self) -> usize {
        self.calls.load(Ordering::SeqCst)
    }
}

impl NotificationProvider for Script {
    fn notification_type(&self) -> NotificationType {
        self.kind
    }

    fn send<'a>(
        &'a self,
        _event: &'a NotificationEvent,
    ) -> BoxFuture<'a, Result<Delivery, ProviderError>> {
        self.calls.fetch_add(1, Ordering::SeqCst);
        let outcome = *self.outcome.lock().unwrap_or_else(PoisonError::into_inner);
        let message = self
            .error_text
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .clone();
        Box::pin(async move {
            match outcome {
                Outcome::Sent => Ok(Delivery::sent()),
                Outcome::Refused => Ok(Delivery::failed()),
                Outcome::Raises => Err(ProviderError {
                    type_name: "RuntimeError".to_owned(),
                    message,
                }),
            }
        })
    }
}

/// A manager with no file, the real clock and no retries, so that a failed send is counted once.
pub fn quiet_manager() -> NotificationManager {
    let config = NotificationConfig {
        retry_count: 0,
        ..NotificationConfig::default()
    };
    NotificationManager::new(
        SettingsHandle::new(config),
        Arc::new(SystemClock::new()),
        None,
    )
}

/// Send one immediate event on one channel and wait until the round is over. The channels that
/// have no provider count as failed.
pub async fn send_on(manager: &NotificationManager, kind: NotificationType) -> String {
    let mut request = NotificationRequest::new("title", "message");
    request.types = Some(vec![kind]);
    manager.send_notification(request).await
}

/// The record of one channel, as `get_status` shows it. `Null` before the channel was used.
pub fn stats_of(manager: &NotificationManager, name: &str) -> Value {
    manager.get_status()["stats"]["providers"][name].clone()
}

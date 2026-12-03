//! What the replays of the settings routes share: an app on a config that a test builds, one
//! request at a time, and the helpers that compare what changed.
//!
//! The recorders `notify_settings_update.py` and `notify_settings_feedback.py` run the real routes
//! of the Flask app on a fake config. A replay builds the same start state in Rust, sends the
//! same request to the router of the crate, and compares the same things.

use std::net::SocketAddr;
use std::sync::Arc;

use ai_intervention_agent::clock::ManualClock;
use ai_intervention_agent::config::{Config, ConfigHandle};
use ai_intervention_agent::notify::manager::NotificationManager;
use ai_intervention_agent::notify::settings::SettingsHandle;
use ai_intervention_agent::tasks::TaskQueue;
use ai_intervention_agent::web::hosts::FixedCards;
use ai_intervention_agent::web::state::WebSettings;
use ai_intervention_agent::web::{self, AppState};
use axum::Router;
use axum::body::{Body, to_bytes};
use axum::extract::ConnectInfo;
use axum::http::Request;
use serde_json::{Map, Value};
use tempfile::TempDir;
use tower::ServiceExt;

const PORT: u16 = 8081;
/// A file that the config reader cannot parse: the table header has no closing bracket.
const BROKEN_FILE: &str = "[notification\nenabled = false\n";

/// An app with a config of its own and a notification manager that no test shares.
pub struct Rig {
    pub state: AppState,
    app: Router,
    // The directory holds the config file of a rig that has one.
    _dir: Option<TempDir>,
}

impl Rig {
    /// A config with no file behind it. Sections are read from and written to the typed config.
    pub fn in_memory() -> Self {
        Self::on(Arc::new(ConfigHandle::new(Config::default())), None)
    }

    /// A config on a file that cannot be parsed, so a change holds in memory only.
    pub fn on_broken_file() -> Self {
        let dir = tempfile::tempdir().expect("a temporary directory");
        let file = dir.path().join("config.toml");
        std::fs::write(&file, BROKEN_FILE).expect("write the file");
        let handle = ConfigHandle::open(&file.to_string_lossy());
        assert!(handle.on_disk_config_invalid(), "the file must not parse");
        Self::on(handle, Some(dir))
    }

    fn on(config: Arc<ConfigHandle>, dir: Option<TempDir>) -> Self {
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
            clock,
            Arc::new(FixedCards::default()),
            tasks,
            notifier,
        );
        Self {
            app: web::app(state.clone()),
            state,
            _dir: dir,
        }
    }

    /// Send one request and return the status and the text of the answer.
    pub async fn send(
        &self,
        method: &str,
        path: &str,
        headers: Option<&Value>,
        body: Option<&Value>,
    ) -> (u16, String) {
        let mut builder = Request::builder()
            .method(method)
            .uri(path)
            .header("host", format!("127.0.0.1:{PORT}"));
        if let Some(headers) = headers.and_then(Value::as_object) {
            for (name, value) in headers {
                builder = builder.header(name, value.as_str().expect("header value"));
            }
        }
        let payload = match body {
            Some(body) => {
                builder = builder.header("content-type", "application/json");
                serde_json::to_vec(body).expect("a body")
            }
            None => Vec::new(),
        };
        let mut request = builder.body(Body::from(payload)).expect("request");
        request
            .extensions_mut()
            .insert(ConnectInfo(SocketAddr::from(([127, 0, 0, 1], 50_000))));
        let response = self.app.clone().oneshot(request).await.expect("served");
        let (parts, body) = response.into_parts();
        let bytes = to_bytes(body, 1 << 26).await.expect("body");
        (
            parts.status.as_u16(),
            String::from_utf8(bytes.to_vec()).expect("an answer in UTF-8"),
        )
    }

    /// Write keys over a section of the config, as a recorded case asks.
    pub fn set_section(&self, name: &str, keys: Option<&Value>) {
        let changes = keys.map(object).unwrap_or_default();
        if !changes.is_empty() {
            self.state
                .config
                .update(name, &changes)
                .expect("the section takes the keys");
        }
    }
}

/// The JSON object of a recorded value.
pub fn object(value: &Value) -> Map<String, Value> {
    value.as_object().cloned().unwrap_or_default()
}

/// The keys of `after` whose value differs from `before`, sorted by key. Values are compared as
/// JSON text, so that `1`, `1.0` and `true` differ, as they do in the recorder.
pub fn changed(before: &Map<String, Value>, after: &Map<String, Value>) -> Value {
    let mut keys: Vec<&String> = after.keys().collect();
    keys.sort();
    let mut out = Map::new();
    for key in keys {
        let now = after[key].to_string();
        let same = before.get(key).map(Value::to_string).as_deref() == Some(now.as_str());
        if !same {
            out.insert(key.clone(), after[key].clone());
        }
    }
    Value::Object(out)
}

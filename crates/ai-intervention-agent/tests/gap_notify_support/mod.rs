//! What the `gap_notify_*` tests share: the Web UI of the crate in process, on a config that a
//! test builds, one request at a time.
//!
//! Each test names the Python tests that it mirrors. A test makes the same assertion as its
//! Python twin, so the expected values below are the ones that the Python test writes by hand.

#![allow(dead_code)]

use std::net::SocketAddr;
use std::path::PathBuf;
use std::sync::Arc;

use ai_intervention_agent::clock::ManualClock;
use ai_intervention_agent::config::model::NotificationConfig;
use ai_intervention_agent::config::{Config, ConfigHandle, ConfigManager};
use ai_intervention_agent::notify::manager::NotificationManager;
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
use serde_json::{Map, Value};
use tempfile::TempDir;
use tower::ServiceExt;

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

//! What the replays of the notify-send routes share: a Web UI that runs in process, and the
//! reading of a response into what a vector can hold.

use std::net::SocketAddr;
use std::sync::Arc;

use ai_intervention_agent::clock::ManualClock;
use ai_intervention_agent::config::{BoolOrText, Config, ConfigHandle};
use ai_intervention_agent::notify::manager::NotificationManager;
use ai_intervention_agent::notify::settings::SettingsHandle;
use ai_intervention_agent::tasks::{DEFAULT_MAX_TASKS, TaskQueue};
use ai_intervention_agent::web::hosts::FixedCards;
use ai_intervention_agent::web::state::WebSettings;
use ai_intervention_agent::web::{self, AppState};
use axum::Router;
use axum::body::{Body, to_bytes};
use axum::extract::ConnectInfo;
use axum::http::Request;
use axum::response::Response;
use serde_json::{Value, json};
use tower::ServiceExt;

/// The clock of the recorders: 2023-11-14 22:13:20 UTC plus half a second.
pub const FIXED_NOW: f64 = 1_700_000_000.5;
pub const PORT: u16 = 8081;

pub fn cases<'a>(data: &'a Value, name: &str) -> &'a [Value] {
    data[name]
        .as_array()
        .unwrap_or_else(|| panic!("vector set {name} is missing"))
}

/// The configuration that the settings of a case describe, over the defaults of the recorders.
pub fn config_with(settings: &Value) -> Config {
    let mut config = Config::default();
    config.web_ui.external_base_url = settings["external_base_url"]
        .as_str()
        .unwrap_or_default()
        .to_owned();
    config.web_ui.port = settings["port"].as_i64().unwrap_or(8080);
    config.network_security.bind_interface = settings["bind_interface"]
        .as_str()
        .unwrap_or("127.0.0.1")
        .to_owned();
    config.mdns.enabled = match &settings["mdns_enabled"] {
        Value::Bool(flag) => BoolOrText::Bool(*flag),
        Value::String(word) => BoolOrText::Text(word.clone()),
        _ => BoolOrText::Text("auto".to_owned()),
    };
    config.mdns.hostname = settings["mdns_hostname"]
        .as_str()
        .unwrap_or("ai.local")
        .to_owned();
    config
}

/// What a browser sees of a response: the status, the content type and the text.
pub async fn digest(response: Response) -> Value {
    let (parts, body) = response.into_parts();
    let bytes = to_bytes(body, 1 << 22).await.expect("a body");
    json!({
        "status": parts.status.as_u16(),
        "type": parts.headers.get("content-type").and_then(|v| v.to_str().ok()),
        "text": String::from_utf8_lossy(&bytes),
    })
}

/// The Web UI of the tests, with the saved settings of a configuration.
pub struct Rig {
    app: Router,
}

impl Rig {
    pub fn new(config: Config) -> Self {
        let saved = config.notification.clone();
        let clock = Arc::new(ManualClock::new(FIXED_NOW));
        let state = AppState::with_parts(
            "127.0.0.1".to_owned(),
            PORT,
            Arc::new(ConfigHandle::new(config)),
            WebSettings::default(),
            clock.clone(),
            Arc::new(FixedCards::default()),
            Arc::new(TaskQueue::new(DEFAULT_MAX_TASKS, None, clock.clone())),
            Arc::new(NotificationManager::new(
                SettingsHandle::new(saved),
                clock,
                None,
            )),
        );
        Self {
            app: web::app(state),
        }
    }

    /// POST `body` to `path` the way the page does. A case may name a `content_type`, give
    /// `headers`, or hold raw bytes (`raw_b64`) that are sent with no content type unless named.
    pub async fn post(&self, path: &str, case: &Value, body: Vec<u8>) -> Value {
        let mut builder = Request::builder()
            .method("POST")
            .uri(path)
            .header("host", format!("127.0.0.1:{PORT}"));
        if let Some(content_type) = case["content_type"].as_str() {
            builder = builder.header("content-type", content_type);
        } else if case.get("raw_b64").is_none() {
            builder = builder.header("content-type", "application/json");
        }
        for (name, value) in case["headers"].as_object().into_iter().flatten() {
            builder = builder.header(name.as_str(), value.as_str().expect("a header value"));
        }
        let mut request = builder.body(Body::from(body)).expect("a request");
        request.extensions_mut().insert(ConnectInfo(SocketAddr::new(
            "127.0.0.1".parse().expect("an address"),
            50_000,
        )));
        let response = self.app.clone().oneshot(request).await.expect("served");
        digest(response).await
    }
}

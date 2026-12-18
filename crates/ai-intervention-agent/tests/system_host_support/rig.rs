//! An app on a real config file, with a machine that a test owns: its programs, its home
//! directory, its working directory and its network. Requests go through the whole pipeline, so
//! the access list, the token wall and the rate limits apply as they do on a running server.

// Every test target includes this file and uses a part of it, so each target sees the rest as
// unused. The items are all used by some target.
#![allow(dead_code)]

use std::net::SocketAddr;
use std::path::PathBuf;
use std::sync::Arc;

use ai_intervention_agent::clock::ManualClock;
use ai_intervention_agent::config::env::MapEnv;
use ai_intervention_agent::config::paths::Platform;
use ai_intervention_agent::config::{Config, ConfigHandle};
use ai_intervention_agent::notify::manager::NotificationManager;
use ai_intervention_agent::notify::settings::SettingsHandle;
use ai_intervention_agent::service::mdns::Card;
use ai_intervention_agent::service::mdns::fakes::ScriptedNetwork;
use ai_intervention_agent::tasks::{DEFAULT_MAX_TASKS, TaskQueue};
use ai_intervention_agent::web::hosts::FixedCards;
use ai_intervention_agent::web::state::WebSettings;
use ai_intervention_agent::web::system_host::{HostServices, RecordingLauncher};
use ai_intervention_agent::web::{self, AppState};
use axum::Router;
use axum::body::{Body, to_bytes};
use axum::extract::ConnectInfo;
use axum::http::{HeaderMap, Request};
use serde_json::{Value, json};

// The page needs a build, and a server that holds none answers a plain page. The tests that read
// the page have the small build of the tests.
#[path = "../page_build/mod.rs"]
mod page_build;
use tower::ServiceExt;

use crate::system_host_support::Tree;

/// The port that the Web UI of a rig listens on.
pub const PORT: u16 = 8081;

/// The time that a rig starts at: 2023-11-14 22:13:20.5 UTC.
pub const START: f64 = 1_700_000_000.5;

/// A token that the standard config text sets, 22 characters.
pub const TOKEN: &str = "0123456789abcdef-token";

/// The programs of a standard tree, and the names of the places in it.
const PROGRAMS: [&str; 8] = [
    "cursor", "code", "zed", "subl", "xdg-open", "gio", "open", "cmd",
];

pub struct Reply {
    pub status: u16,
    pub headers: HeaderMap,
    pub body: String,
}

impl Reply {
    pub fn json(&self) -> Value {
        serde_json::from_str(&self.body)
            .unwrap_or_else(|error| panic!("the body is no JSON ({error}): {}", self.body))
    }
}

/// What a rig is built from. `Setup::default()` is a Web UI on `127.0.0.1` with a config file
/// that holds no token, and a bin directory of fake programs on the `PATH`.
pub struct Setup<'a> {
    pub host: &'a str,
    /// The config file inside the tree. `None` is a handle with no file at all.
    pub config_file: Option<&'a str>,
    pub config_text: String,
    /// The default config template inside the tree, if the machine has one.
    pub template: Option<&'a str>,
    /// The `PATH` of the machine. `<root>` is the directory of the tree.
    pub path: String,
    pub extra_env: Vec<(&'a str, String)>,
    pub sys_platform: &'a str,
    pub launcher: RecordingLauncher,
    pub cards: Vec<Card>,
    pub route: Option<String>,
    pub external_base_url: String,
    /// A tree of the test's own, in the JSON of a recorder. `None` is the standard tree.
    pub tree: Option<Value>,
}

impl Default for Setup<'_> {
    fn default() -> Self {
        Self {
            host: "127.0.0.1",
            config_file: Some("config/config.toml"),
            config_text: String::new(),
            template: None,
            path: "<root>/bin".to_owned(),
            extra_env: Vec::new(),
            sys_platform: "linux",
            launcher: RecordingLauncher::new(),
            cards: Vec::new(),
            route: None,
            external_base_url: String::new(),
            tree: None,
        }
    }
}

impl Setup<'_> {
    /// The config text of a file that sets a token.
    pub fn with_token(token: &str) -> String {
        format!("[network_security]\napi_token = \"{token}\"\n")
    }

    fn tree_spec(&self) -> Value {
        let mut files = serde_json::Map::new();
        for name in PROGRAMS {
            files.insert(format!("bin/{name}"), json!(["#!/bin/sh\n", "755"]));
        }
        // A directory with `gio` alone, for the opener that needs the word `open`.
        files.insert("gio_bin/gio".to_owned(), json!(["#!/bin/sh\n", "755"]));
        files.insert("config/other.toml".to_owned(), json!(["x = 1\n", "644"]));
        files.insert(
            "templates/config.toml.default".to_owned(),
            json!(["# template\n", "644"]),
        );
        files.insert(
            "config/config.toml".to_owned(),
            json!([self.config_text, "644"]),
        );
        json!({
            "dirs": ["work", "home", "bin_empty"],
            "files": files,
            "links": {"config/link.toml": "<root>/config/config.toml"},
        })
    }

    pub fn build(self) -> Rig {
        let spec = self.tree.clone().unwrap_or_else(|| self.tree_spec());
        let tree = Tree::build(&spec);
        let clock = Arc::new(ManualClock::new(START));
        let config = match self.config_file {
            Some(file) => ConfigHandle::open(&tree.path(file).to_string_lossy()),
            None => Arc::new(ConfigHandle::new(Config::default())),
        };
        let settings = WebSettings {
            external_base_url: self.external_base_url.clone(),
            wasm_ui: page_build::ui(),
            ..WebSettings::default()
        };
        let state = AppState::with_parts(
            self.host.to_owned(),
            PORT,
            Arc::clone(&config),
            settings,
            clock.clone(),
            Arc::new(FixedCards::default()),
            Arc::new(TaskQueue::new(DEFAULT_MAX_TASKS, None, clock.clone())),
            Arc::new(NotificationManager::new(
                SettingsHandle::default(),
                clock.clone(),
                None,
            )),
        );

        let launcher = Arc::new(self.launcher);
        let mut env = MapEnv::default();
        env.0.insert("PATH".to_owned(), tree.fill(&self.path));
        env.0.insert(
            "HOME".to_owned(),
            tree.path("home").to_string_lossy().into(),
        );
        for (name, value) in &self.extra_env {
            env.0.insert((*name).to_owned(), tree.fill(value));
        }
        let template: Option<PathBuf> = self.template.map(|file| tree.path(file));
        let services = HostServices {
            env: Arc::new(env),
            platform: Platform::Linux,
            sys_platform: self.sys_platform.to_owned(),
            cwd: Some(tree.path("work")),
            template: Arc::new(move || template.clone()),
            launcher: launcher.clone(),
            network: Arc::new(ScriptedNetwork::new(self.cards, self.route)),
        };
        let app = web::app(state.clone()).layer(axum::Extension(services));
        Rig {
            app,
            state,
            launcher,
            tree,
            clock,
        }
    }
}

pub struct Rig {
    pub app: Router,
    pub state: AppState,
    pub launcher: Arc<RecordingLauncher>,
    pub tree: Tree,
    pub clock: Arc<ManualClock>,
}

impl Rig {
    pub async fn send(
        &self,
        method: &str,
        target: &str,
        peer: &str,
        headers: &[(&str, &str)],
        body: &str,
    ) -> Reply {
        let mut builder = Request::builder().method(method).uri(target);
        if !headers.iter().any(|(name, _)| *name == "host") {
            builder = builder.header("host", format!("127.0.0.1:{PORT}"));
        }
        if !body.is_empty() && !headers.iter().any(|(name, _)| *name == "content-type") {
            builder = builder.header("content-type", "application/json");
        }
        for (name, value) in headers {
            builder = builder.header(*name, *value);
        }
        let mut request = builder.body(Body::from(body.to_owned())).expect("request");
        request.extensions_mut().insert(ConnectInfo(SocketAddr::new(
            peer.parse().expect("peer address"),
            50_000,
        )));
        let response = self.app.clone().oneshot(request).await.expect("served");
        let (parts, body) = response.into_parts();
        let bytes = to_bytes(body, 1 << 22).await.expect("body");
        Reply {
            status: parts.status.as_u16(),
            headers: parts.headers,
            body: String::from_utf8_lossy(&bytes).into_owned(),
        }
    }

    /// A request from this computer.
    pub async fn local(&self, method: &str, target: &str, body: &str) -> Reply {
        self.send(method, target, "127.0.0.1", &[], body).await
    }

    /// A request from a computer on the local network.
    pub async fn remote(
        &self,
        method: &str,
        target: &str,
        headers: &[(&str, &str)],
        body: &str,
    ) -> Reply {
        self.send(method, target, "192.168.1.20", headers, body)
            .await
    }

    /// The text of the config file now. A change that waits for its write is written first.
    pub fn config_text(&self, file: &str) -> String {
        if let Some(manager) = self.state.config.manager() {
            manager.force_save().expect("save the waiting change");
        }
        std::fs::read_to_string(self.tree.path(file)).expect("the config file")
    }
}

impl Drop for Rig {
    /// The manager of the config saves a change after a pause, on a timer that holds the manager.
    /// If the tree went first, the timer would write the file back later, make the directories
    /// again and leave them in the temp folder. So the manager writes what waits and stops its
    /// timer now, while the tree is still there.
    fn drop(&mut self) {
        if let Some(manager) = self.state.config.manager() {
            manager.shutdown();
        }
    }
}

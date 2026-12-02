//! The configuration as typed sections.
//!
//! Field names, types and defaults come from the Pydantic models in `shared_types.py`; the file
//! `config.toml.default` documents each key. A section keeps keys it does not know (`extra`), as
//! the Python models did with `extra="allow"`, so a newer file survives an older server.
//!
//! These types hold values. Reading a file leniently (a string `"true"` for a bool, a number out
//! of range clamped to its limits) is the job of the loader in this module's parent.

use serde::{Deserialize, Serialize};
use serde_json::{Map, Value};

/// The whole configuration. One field per `[section]` of `config.toml`.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Config {
    pub notification: NotificationConfig,
    pub web_ui: WebUiConfig,
    pub mdns: MdnsConfig,
    pub network_security: NetworkSecurityConfig,
    pub feedback: FeedbackConfig,
}

/// `[notification]`: how the user hears about a new task.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct NotificationConfig {
    pub enabled: bool,
    pub debug: bool,
    pub web_enabled: bool,
    pub auto_request_permission: bool,
    pub web_icon: String,
    /// Milliseconds. 1 to 600000.
    pub web_timeout: i64,
    pub system_enabled: bool,
    pub macos_native_enabled: bool,
    pub sound_enabled: bool,
    pub sound_mute: bool,
    pub sound_file: String,
    /// 0 to 100.
    pub sound_volume: i64,
    pub mobile_optimized: bool,
    pub mobile_vibrate: bool,
    /// 0 to 10.
    pub retry_count: i64,
    /// Seconds. 0 to 60.
    pub retry_delay: i64,
    pub bark_enabled: bool,
    pub bark_url: String,
    pub bark_device_key: String,
    pub bark_icon: String,
    pub bark_action: String,
    /// Seconds. 1 to 300.
    pub bark_timeout: i64,
    pub bark_url_template: String,
    pub bark_level: String,
    pub bark_volume: i64,
    pub bark_sound: String,
    pub bark_call: bool,
    pub bark_group: String,
    pub bark_is_archive: String,
    pub bark_ttl: i64,
    pub bark_subtitle: String,
    pub bark_image: String,
    pub bark_markdown: bool,
    pub bark_retract: bool,
    #[serde(flatten)]
    pub extra: Map<String, Value>,
}

impl Default for NotificationConfig {
    fn default() -> Self {
        Self {
            enabled: true,
            debug: false,
            web_enabled: true,
            auto_request_permission: true,
            web_icon: "default".into(),
            web_timeout: 5000,
            system_enabled: false,
            macos_native_enabled: true,
            sound_enabled: true,
            sound_mute: false,
            sound_file: "default".into(),
            sound_volume: 80,
            mobile_optimized: true,
            mobile_vibrate: true,
            retry_count: 3,
            retry_delay: 2,
            bark_enabled: false,
            bark_url: String::new(),
            bark_device_key: String::new(),
            bark_icon: String::new(),
            bark_action: "none".into(),
            bark_timeout: 10,
            bark_url_template: "{base_url}/?task_id={task_id}".into(),
            bark_level: "default".into(),
            bark_volume: 5,
            bark_sound: String::new(),
            bark_call: false,
            bark_group: String::new(),
            bark_is_archive: "default".into(),
            bark_ttl: 0,
            bark_subtitle: String::new(),
            bark_image: String::new(),
            bark_markdown: false,
            bark_retract: false,
            extra: Map::new(),
        }
    }
}

/// `[web_ui]`: the page and its server.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct WebUiConfig {
    /// Not the listen address. That is `network_security.bind_interface`.
    pub host: String,
    /// 1 to 65535.
    pub port: i64,
    /// `auto`, `en`, `zh-CN` or `zh-TW`.
    pub language: String,
    pub debug: bool,
    /// Seconds. 1 to 600.
    pub http_request_timeout: i64,
    /// 0 to 20.
    pub http_max_retries: i64,
    /// Seconds. 0 to 60.
    pub http_retry_delay: f64,
    pub log_level: String,
    pub external_base_url: String,
    pub ios_a2hs_hint_dismissed: bool,
    /// Stop an older, idle Web UI on the port and start this version in its place.
    pub replace_older_web_ui: bool,
    #[serde(flatten)]
    pub extra: Map<String, Value>,
}

impl Default for WebUiConfig {
    fn default() -> Self {
        Self {
            host: "127.0.0.1".into(),
            port: 8080,
            language: "auto".into(),
            debug: false,
            http_request_timeout: 30,
            http_max_retries: 3,
            http_retry_delay: 1.0,
            log_level: "WARNING".into(),
            external_base_url: String::new(),
            ios_a2hs_hint_dismissed: false,
            replace_older_web_ui: true,
            extra: Map::new(),
        }
    }
}

/// A value the file may write as a bool or as text such as `"auto"`.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(untagged)]
pub enum BoolOrText {
    Bool(bool),
    Text(String),
}

/// `[mdns]`: announcing the server on the local network.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct MdnsConfig {
    pub enabled: BoolOrText,
    pub hostname: String,
    pub service_name: String,
    pub auto_refresh: bool,
    #[serde(flatten)]
    pub extra: Map<String, Value>,
}

impl Default for MdnsConfig {
    fn default() -> Self {
        Self {
            enabled: BoolOrText::Text("auto".into()),
            hostname: "ai.local".into(),
            service_name: "AI Intervention Agent".into(),
            auto_refresh: true,
            extra: Map::new(),
        }
    }
}

/// `[network_security]`: who may reach the server.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct NetworkSecurityConfig {
    pub bind_interface: String,
    pub allowed_networks: Vec<String>,
    pub blocked_ips: Vec<String>,
    pub trusted_hosts: Vec<String>,
    pub trusted_proxy_hops: i64,
    pub access_control_enabled: bool,
    pub api_token: String,
    pub api_token_rotated_at: String,
    #[serde(flatten)]
    pub extra: Map<String, Value>,
}

impl Default for NetworkSecurityConfig {
    fn default() -> Self {
        Self {
            bind_interface: "127.0.0.1".into(),
            allowed_networks: [
                "127.0.0.0/8",
                "::1/128",
                "192.168.0.0/16",
                "10.0.0.0/8",
                "172.16.0.0/12",
            ]
            .map(String::from)
            .to_vec(),
            blocked_ips: Vec::new(),
            trusted_hosts: Vec::new(),
            trusted_proxy_hops: 1,
            access_control_enabled: true,
            api_token: String::new(),
            api_token_rotated_at: String::new(),
            extra: Map::new(),
        }
    }
}

/// `[feedback]`: waiting, countdown and the prompts the agent receives.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct FeedbackConfig {
    /// Seconds the MCP tool waits for an answer. 10 to 7200.
    pub backend_max_wait: i64,
    /// Seconds before the page answers for the user. 0 turns it off, else 10 to 3600.
    pub frontend_countdown: i64,
    pub resubmit_prompt: String,
    pub resubmit_followups: Vec<String>,
    pub resubmit_mode: String,
    pub prompt_suffix: String,
    /// Each preset is an object of string keys and string values.
    pub prompt_suffix_presets: Vec<Map<String, Value>>,
    pub skill_dirs: Vec<String>,
    pub local_image_dirs: Vec<String>,
    #[serde(flatten)]
    pub extra: Map<String, Value>,
}

impl Default for FeedbackConfig {
    fn default() -> Self {
        Self {
            backend_max_wait: 600,
            frontend_countdown: 240,
            resubmit_prompt: "请立即调用 interactive_feedback 工具".into(),
            resubmit_followups: Vec::new(),
            resubmit_mode: "escalate".into(),
            prompt_suffix: "\n请积极调用 interactive_feedback 工具".into(),
            prompt_suffix_presets: Vec::new(),
            skill_dirs: vec!["auto".into()],
            local_image_dirs: vec!["auto".into()],
            extra: Map::new(),
        }
    }
}

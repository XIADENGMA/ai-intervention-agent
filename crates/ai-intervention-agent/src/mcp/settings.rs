//! What the MCP process reads from the configuration and the environment.
//!
//! `FeedbackSettings` and `WebUiSettings` are the two views that `server_config.py` builds with
//! Pydantic models. The typed `Config` holds the values. These views apply the clamps, the
//! truncation and the fallbacks that the models applied, and read the three environment
//! overrides of the Web UI address.

use serde_json::{Map, Value};

use crate::config::env::{
    ENV_WEB_UI_HOST, ENV_WEB_UI_LANGUAGE, ENV_WEB_UI_PORT, Env, coerce_env_int, coerce_env_str,
};
use crate::config::model::{Config, FeedbackConfig};
use crate::config::prompt_switching::{
    PROMPT_TEXT_MAX_LENGTH, head, normalize_resubmit_followups, normalize_resubmit_mode,
    normalize_suffix_presets, pick_resubmit_prompt,
};
use crate::config::pyrepr::repr_text;
use crate::constants::{
    AUTO_RESUBMIT_TIMEOUT_MAX, AUTO_RESUBMIT_TIMEOUT_MIN, BACKEND_BUFFER, BACKEND_MIN,
    FEEDBACK_TIMEOUT_MAX, FEEDBACK_TIMEOUT_MIN,
};
use crate::pycompat::strip;

use super::response::SuffixSettings;

/// The text the AI reads when nobody answered, unless the configuration sets another. The
/// configuration model owns it, so the model and the tool settings cannot disagree.
pub use crate::config::model::RESUBMIT_PROMPT_DEFAULT;

const SUPPORTED_LANGUAGES: [&str; 4] = ["auto", "en", "zh-CN", "zh-TW"];

fn clamp_int(value: i64, min: i64, max: i64, field: &str) -> i64 {
    if value < min {
        tracing::warn!("{field} ({value}) 小于最小值 {min}，已调整");
        min
    } else if value > max {
        tracing::warn!("{field} ({value}) 大于最大值 {max}，已调整");
        max
    } else {
        value
    }
}

fn clamp_float(value: f64, min: f64, max: f64, field: &str) -> f64 {
    if value < min {
        tracing::warn!("{field} ({value}) 小于最小值 {min}，已调整");
        min
    } else if value > max {
        tracing::warn!("{field} ({value}) 大于最大值 {max}，已调整");
        max
    } else {
        value
    }
}

/// `truncate_string`: a blank value becomes `default` when there is one, a long value is cut to
/// `max` characters.
pub fn truncate_string(value: &str, max: usize, field: &str, default: Option<&str>) -> String {
    if strip(value).is_empty() {
        return match default {
            Some(default) => {
                tracing::warn!("{field} 为空，使用默认值");
                default.to_owned()
            }
            None => value.to_owned(),
        };
    }
    let length = value.chars().count();
    if length > max {
        tracing::warn!("{field} 过长 ({length}>{max})，已截断");
        return head(value, max).to_owned();
    }
    value.to_owned()
}

/// `[feedback]` after the checks of `FeedbackConfig`.
#[derive(Debug, Clone, PartialEq)]
pub struct FeedbackSettings {
    /// The longest wait for an answer, in seconds.
    pub timeout: i64,
    /// The countdown of the auto-resubmit, in seconds. 0 means no countdown.
    pub auto_resubmit_timeout: i64,
    pub resubmit_prompt: String,
    pub prompt_suffix: String,
    pub resubmit_followups: Vec<String>,
    pub resubmit_mode: String,
    pub prompt_suffix_presets: Vec<Map<String, Value>>,
}

impl FeedbackSettings {
    pub fn from_config(feedback: &FeedbackConfig) -> Self {
        let auto_resubmit_timeout = if feedback.frontend_countdown <= 0 {
            0
        } else {
            clamp_int(
                feedback.frontend_countdown,
                AUTO_RESUBMIT_TIMEOUT_MIN,
                AUTO_RESUBMIT_TIMEOUT_MAX,
                "feedback.frontend_countdown",
            )
        };
        let followups = Value::Array(
            feedback
                .resubmit_followups
                .iter()
                .cloned()
                .map(Value::String)
                .collect(),
        );
        let presets = Value::Array(
            feedback
                .prompt_suffix_presets
                .iter()
                .cloned()
                .map(Value::Object)
                .collect(),
        );
        Self {
            timeout: clamp_int(
                feedback.backend_max_wait,
                FEEDBACK_TIMEOUT_MIN,
                FEEDBACK_TIMEOUT_MAX,
                "feedback.backend_max_wait",
            ),
            auto_resubmit_timeout,
            resubmit_prompt: truncate_string(
                &feedback.resubmit_prompt,
                PROMPT_TEXT_MAX_LENGTH,
                "feedback.resubmit_prompt",
                Some(RESUBMIT_PROMPT_DEFAULT),
            ),
            prompt_suffix: truncate_string(
                &feedback.prompt_suffix,
                PROMPT_TEXT_MAX_LENGTH,
                "feedback.prompt_suffix",
                None,
            ),
            resubmit_followups: normalize_resubmit_followups(&followups),
            resubmit_mode: normalize_resubmit_mode(&Value::String(feedback.resubmit_mode.clone())),
            prompt_suffix_presets: normalize_suffix_presets(&presets),
        }
    }

    pub fn suffix_settings(&self) -> SuffixSettings {
        SuffixSettings {
            default: self.prompt_suffix.clone(),
            presets: self.prompt_suffix_presets.clone(),
        }
    }

    /// The sentence for unanswered round `attempt`, counted from 1.
    pub fn pick_resubmit_text(&self, first: &str, attempt: i64) -> String {
        pick_resubmit_prompt(
            attempt,
            first,
            &self.resubmit_followups,
            &self.resubmit_mode,
        )
    }
}

/// The longest wait of the backend for one task, in seconds. 0 means wait for ever.
///
/// With a countdown it is the countdown plus a buffer, at least `BACKEND_MIN` and at most
/// `max_timeout`. Without a countdown it is `max_timeout`, at least `BACKEND_MIN`. A
/// `max_timeout` of zero or less means `configured_max`, the configured `backend_max_wait`.
pub fn calculate_backend_timeout(
    auto_resubmit_timeout: i64,
    max_timeout: i64,
    infinite_wait: bool,
    configured_max: i64,
) -> i64 {
    if infinite_wait {
        return 0;
    }
    let max_timeout = if max_timeout <= 0 {
        configured_max
    } else {
        max_timeout
    };
    if auto_resubmit_timeout <= 0 {
        return max_timeout.max(BACKEND_MIN);
    }
    let calculated = (auto_resubmit_timeout + BACKEND_BUFFER).max(BACKEND_MIN);
    calculated.min(max_timeout)
}

/// `[web_ui]` with the address of the Web UI, after the checks of `WebUIConfig`.
#[derive(Debug, Clone, PartialEq)]
pub struct WebUiSettings {
    pub host: String,
    pub port: i64,
    pub language: String,
    /// Seconds for one HTTP request.
    pub timeout: i64,
    pub max_retries: i64,
    pub retry_delay: f64,
    pub external_base_url: String,
    pub mdns_hostname: String,
    pub trusted_hosts: Vec<String>,
    pub replace_older_web_ui: bool,
}

#[derive(Debug, thiserror::Error, PartialEq, Eq)]
pub enum SettingsError {
    /// The text is the one Python shows, with the validation report of `pydantic` inside.
    #[error(
        "Web UI 配置错误: 1 validation error for WebUIConfig\nport\n  Value error, 端口号必须在 1-65535 范围内，当前值: {0} [type=value_error, input_value={0}, input_type=int]\n    For further information visit https://errors.pydantic.dev/2.14/v/value_error"
    )]
    PortOutOfRange(i64),
}

impl WebUiSettings {
    /// The Web UI settings and the countdown of the auto-resubmit, from `config` and the
    /// environment variables read through `env`.
    pub fn from_config(
        config: &Config,
        env: &dyn Fn(&str) -> Option<String>,
    ) -> Result<(Self, i64), SettingsError> {
        let env: &dyn Env = &env;
        let web_ui = &config.web_ui;
        let mut host = config.network_security.bind_interface.clone();
        let mut port = web_ui.port;
        let mut language = web_ui.language.clone();

        if let Some(env_host) = coerce_env_str(env, ENV_WEB_UI_HOST) {
            tracing::info!(
                "环境变量 {ENV_WEB_UI_HOST} 覆盖监听地址: {} -> {}",
                repr_text(&host),
                repr_text(&env_host)
            );
            host = env_host;
        }
        if let Some(env_port) = coerce_env_int(env, ENV_WEB_UI_PORT, 1, 65535) {
            tracing::info!("环境变量 {ENV_WEB_UI_PORT} 覆盖 web_ui.port: {port} -> {env_port}");
            port = env_port;
        }
        if let Some(env_language) = coerce_env_str(env, ENV_WEB_UI_LANGUAGE) {
            tracing::info!(
                "环境变量 {ENV_WEB_UI_LANGUAGE} 覆盖 web_ui.language: {} -> {}",
                repr_text(&language),
                repr_text(&env_language)
            );
            language = env_language;
        }

        if !(1..=65535).contains(&port) {
            return Err(SettingsError::PortOutOfRange(port));
        }
        if !SUPPORTED_LANGUAGES.contains(&language.as_str()) {
            tracing::warn!(
                "不支持的语言 '{language}'，回退到 'auto'。支持的值: {}",
                SUPPORTED_LANGUAGES.join(", ")
            );
            language = "auto".to_owned();
        }
        if port < 1024 {
            tracing::warn!("端口 {port} 是特权端口（<1024），可能需要 root/管理员权限才能绑定");
        }

        let mdns_hostname = if config.mdns.hostname.is_empty() {
            "ai.local".to_owned()
        } else {
            config.mdns.hostname.clone()
        };
        let settings = Self {
            host,
            port,
            language,
            timeout: clamp_int(
                web_ui.http_request_timeout,
                1,
                600,
                "web_ui.http_request_timeout",
            ),
            max_retries: clamp_int(web_ui.http_max_retries, 0, 20, "web_ui.http_max_retries"),
            retry_delay: clamp_float(
                web_ui.http_retry_delay,
                0.0,
                60.0,
                "web_ui.http_retry_delay",
            ),
            external_base_url: web_ui.external_base_url.clone(),
            mdns_hostname,
            trusted_hosts: config
                .network_security
                .trusted_hosts
                .iter()
                .filter(|item| !strip(item).is_empty())
                .cloned()
                .collect(),
            replace_older_web_ui: web_ui.replace_older_web_ui,
        };
        Ok((settings, config.feedback.frontend_countdown))
    }
}

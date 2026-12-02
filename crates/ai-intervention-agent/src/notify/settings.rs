//! The settings that the channels read, and the checks that Python's runtime
//! `NotificationConfig` makes when a value is set.
//!
//! Python keeps one pydantic object that the manager and every channel share. Each assignment to
//! it runs the validators of the model. Here the section type is [`NotificationConfig`] and
//! [`normalize`] holds the validators, so a value that arrives from a reload or from an update
//! closure ends up as Python would store it. A [`SettingsHandle`] is the shared object: a channel
//! takes a snapshot for each send.

use std::sync::{Arc, RwLock};

use serde_json::Value;

use super::bark_options::{
    BARK_LINE_MAX, as_flag, normalize_bark_image, normalize_bark_is_archive, normalize_bark_level,
    normalize_bark_line, normalize_bark_sound, normalize_bark_ttl, normalize_bark_volume,
};
use crate::config::NotificationConfig;
use crate::pycompat::strip;

/// The values of `bark_action` besides a URL.
const BARK_ACTIONS: [&str; 3] = ["none", "url", "copy"];

/// Apply the validators of the Python model to `config`.
///
/// The section is already typed, so the validators that remain are the ones that change a value:
/// the ranges, the stripping of pasted text, the Bark option rules and the `bark_action` check.
/// It never fails. A value it cannot keep falls back to the default of its field.
pub fn normalize(config: &mut NotificationConfig) {
    config.sound_volume = config.sound_volume.clamp(0, 100);
    config.retry_count = config.retry_count.clamp(0, 10);
    config.retry_delay = config.retry_delay.clamp(0, 60);
    config.bark_timeout = config.bark_timeout.clamp(1, 300);

    for text in [
        &mut config.bark_url,
        &mut config.bark_device_key,
        &mut config.bark_icon,
    ] {
        *text = strip(text).to_owned();
    }

    config.bark_level = normalize_bark_level(&Value::from(config.bark_level.as_str()));
    config.bark_volume = normalize_bark_volume(&Value::from(config.bark_volume));
    config.bark_sound = normalize_bark_sound(&Value::from(config.bark_sound.as_str()));
    config.bark_call = as_flag(&Value::from(config.bark_call));
    config.bark_group =
        normalize_bark_line(&Value::from(config.bark_group.as_str()), BARK_LINE_MAX);
    config.bark_is_archive =
        normalize_bark_is_archive(&Value::from(config.bark_is_archive.as_str()));
    config.bark_ttl = normalize_bark_ttl(&Value::from(config.bark_ttl));
    config.bark_subtitle =
        normalize_bark_line(&Value::from(config.bark_subtitle.as_str()), BARK_LINE_MAX);
    config.bark_image = normalize_bark_image(&Value::from(config.bark_image.as_str()));
    config.bark_markdown = as_flag(&Value::from(config.bark_markdown));
    config.bark_retract = as_flag(&Value::from(config.bark_retract));

    config.bark_action = normalized_action(&config.bark_action);

    if !config.bark_url.is_empty() && !is_http_url(&config.bark_url) {
        tracing::warn!(
            bark_url = %config.bark_url,
            "bark_url is not valid: it must start with http:// or https://"
        );
    }
    if config.bark_enabled && config.bark_device_key.is_empty() {
        tracing::warn!("bark_enabled is on but bark_device_key is empty: Bark cannot send");
    }
}

/// `validate_bark_action`: `none`, `url`, `copy`, or a fixed `http(s)` URL. Anything else is
/// `none`.
fn normalized_action(action: &str) -> String {
    let action = strip(action);
    if BARK_ACTIONS.contains(&action) || is_http_url(action) {
        return action.to_owned();
    }
    tracing::warn!(bark_action = action, "bark_action is not valid: using none");
    "none".to_owned()
}

/// `str.lower().startswith(("http://", "https://"))`.
fn is_http_url(url: &str) -> bool {
    let lower = url.to_lowercase();
    lower.starts_with("http://") || lower.starts_with("https://")
}

/// The notification settings that the manager and the channels share.
///
/// Cloning gives another handle to the same settings. A reader gets a snapshot that does not
/// change while it is used.
#[derive(Debug, Clone)]
pub struct SettingsHandle {
    current: Arc<RwLock<Arc<NotificationConfig>>>,
}

impl SettingsHandle {
    /// A handle that holds `config` as the validators of the model keep it.
    pub fn new(mut config: NotificationConfig) -> Self {
        normalize(&mut config);
        Self {
            current: Arc::new(RwLock::new(Arc::new(config))),
        }
    }

    /// The settings now.
    pub fn snapshot(&self) -> Arc<NotificationConfig> {
        Arc::clone(&self.current.read().unwrap_or_else(|e| e.into_inner()))
    }

    /// Store `config` after the validators have run.
    pub fn replace(&self, mut config: NotificationConfig) {
        normalize(&mut config);
        *self.current.write().unwrap_or_else(|e| e.into_inner()) = Arc::new(config);
    }
}

impl Default for SettingsHandle {
    fn default() -> Self {
        Self::new(NotificationConfig::default())
    }
}

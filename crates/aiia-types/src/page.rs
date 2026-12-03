//! Bodies of the Web UI endpoints that are neither task nor stream types.
//!
//! The shapes come from the answers of the Python baseline, recorded in
//! `contract/vectors/ui_page_types.json`. The page ignores unknown keys, so no type here denies
//! them. A key that only some answers carry is an `Option`, and a missing key reads as its
//! default, so a half-filled answer of an error path parses too. Numbers are integers where the
//! server writes integers.

use serde::{Deserialize, Serialize};

/// A list that the server writes as `null` when the task has none. `GET /api/config` answers
/// `"predefined_options": null` for a task made without options, and the old page reads that as an
/// empty list. A plain `Vec` would refuse the answer and the page would say that the load failed.
fn null_as_empty<'de, D, T>(deserializer: D) -> Result<Vec<T>, D::Error>
where
    D: serde::Deserializer<'de>,
    T: Deserialize<'de>,
{
    Ok(Option::<Vec<T>>::deserialize(deserializer)?.unwrap_or_default())
}

/// `GET /api/config`. The server fills the first group in every shape. The task fields exist
/// only when the answer describes a queued task, and `remaining_time` only when a countdown runs.
#[derive(Debug, Clone, PartialEq, Default, Serialize, Deserialize)]
pub struct ConfigResponse {
    #[serde(default)]
    pub prompt: String,
    #[serde(default)]
    pub prompt_html: String,
    #[serde(default, deserialize_with = "null_as_empty")]
    pub predefined_options: Vec<String>,
    #[serde(default, deserialize_with = "null_as_empty")]
    pub predefined_options_defaults: Vec<bool>,
    #[serde(default)]
    pub task_id: Option<String>,
    #[serde(default)]
    pub auto_resubmit_timeout: u32,
    #[serde(default)]
    pub language: String,
    #[serde(default)]
    pub persistent: bool,
    #[serde(default)]
    pub has_content: bool,
    #[serde(default)]
    pub initial_empty: bool,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub remaining_time: Option<u32>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub server_time: Option<f64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub deadline: Option<f64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub feedback_placeholder: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub header_label: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub loop_id: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub loop_objective: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub loop_phase: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub success_criteria: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub iteration_label: Option<String>,
}

/// The `notification` section of the config file, as `GET /api/get-notification-config` sends
/// it. A key that is missing reads as the default of `config.toml.default`.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct NotificationConfig {
    pub enabled: bool,
    pub debug: bool,
    pub web_enabled: bool,
    pub auto_request_permission: bool,
    pub web_icon: String,
    pub web_timeout: u32,
    pub system_enabled: bool,
    pub macos_native_enabled: bool,
    pub sound_enabled: bool,
    pub sound_mute: bool,
    pub sound_file: String,
    pub sound_volume: u32,
    pub mobile_optimized: bool,
    pub mobile_vibrate: bool,
    pub bark_enabled: bool,
    pub bark_url: String,
    pub bark_device_key: String,
    pub bark_icon: String,
    pub bark_action: String,
    pub bark_url_template: String,
    pub bark_level: String,
    pub bark_volume: u32,
    pub bark_sound: String,
    pub bark_call: bool,
    pub bark_group: String,
    pub bark_is_archive: String,
    pub bark_ttl: u32,
    pub bark_subtitle: String,
    pub bark_image: String,
    pub bark_markdown: bool,
    pub bark_retract: bool,
    pub retry_count: u32,
    pub retry_delay: u32,
    pub bark_timeout: u32,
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
            bark_enabled: false,
            bark_url: String::new(),
            bark_device_key: String::new(),
            bark_icon: String::new(),
            bark_action: "none".into(),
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
            retry_count: 3,
            retry_delay: 2,
            bark_timeout: 10,
        }
    }
}

/// `GET /api/get-notification-config`.
#[derive(Debug, Clone, PartialEq, Default, Serialize, Deserialize)]
pub struct NotificationConfigResponse {
    #[serde(default)]
    pub status: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub config: Option<NotificationConfig>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub message: Option<String>,
}

/// One row of `prompt_suffix_presets`: a suffix chosen by the loop phase and the label of a task.
#[derive(Debug, Clone, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(default)]
pub struct PromptSuffixPreset {
    pub phase: String,
    pub label: String,
    pub suffix: String,
}

/// The `config` object of `GET /api/get-feedback-prompts`. This is what the page keeps as
/// `feedbackPrompts` and reads for the countdown and the prompts that it sends.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct FeedbackPrompts {
    pub frontend_countdown: u32,
    pub resubmit_prompt: String,
    pub prompt_suffix: String,
    pub resubmit_followups: Vec<String>,
    pub resubmit_mode: String,
    pub prompt_suffix_presets: Vec<PromptSuffixPreset>,
}

impl Default for FeedbackPrompts {
    fn default() -> Self {
        Self {
            frontend_countdown: 240,
            resubmit_prompt: String::new(),
            prompt_suffix: String::new(),
            resubmit_followups: Vec::new(),
            resubmit_mode: "escalate".into(),
            prompt_suffix_presets: Vec::new(),
        }
    }
}

/// The `meta` object of `GET /api/get-feedback-prompts`.
#[derive(Debug, Clone, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(default)]
pub struct FeedbackPromptsMeta {
    pub config_file: String,
    pub override_env: String,
}

/// `GET /api/get-feedback-prompts`.
#[derive(Debug, Clone, PartialEq, Default, Serialize, Deserialize)]
pub struct FeedbackPromptsResponse {
    #[serde(default)]
    pub status: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub config: Option<FeedbackPrompts>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub meta: Option<FeedbackPromptsMeta>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub message: Option<String>,
}

/// The `defaults` object that `POST /api/reset-feedback-config` sends back. It holds the keys of
/// `FeedbackPrompts` and three that only the config file uses.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct FeedbackDefaults {
    pub backend_max_wait: u32,
    pub frontend_countdown: u32,
    pub local_image_dirs: Vec<String>,
    pub prompt_suffix: String,
    pub prompt_suffix_presets: Vec<PromptSuffixPreset>,
    pub resubmit_followups: Vec<String>,
    pub resubmit_mode: String,
    pub resubmit_prompt: String,
    pub skill_dirs: Vec<String>,
}

impl Default for FeedbackDefaults {
    fn default() -> Self {
        let prompts = FeedbackPrompts::default();
        Self {
            backend_max_wait: 600,
            frontend_countdown: prompts.frontend_countdown,
            local_image_dirs: vec!["auto".into()],
            prompt_suffix: prompts.prompt_suffix,
            prompt_suffix_presets: prompts.prompt_suffix_presets,
            resubmit_followups: prompts.resubmit_followups,
            resubmit_mode: prompts.resubmit_mode,
            resubmit_prompt: prompts.resubmit_prompt,
            skill_dirs: vec!["auto".into()],
        }
    }
}

impl From<FeedbackDefaults> for FeedbackPrompts {
    fn from(defaults: FeedbackDefaults) -> Self {
        Self {
            frontend_countdown: defaults.frontend_countdown,
            resubmit_prompt: defaults.resubmit_prompt,
            prompt_suffix: defaults.prompt_suffix,
            resubmit_followups: defaults.resubmit_followups,
            resubmit_mode: defaults.resubmit_mode,
            prompt_suffix_presets: defaults.prompt_suffix_presets,
        }
    }
}

/// The answer of `POST /api/tasks/{id}/submit` and of the legacy `POST /api/submit`. The two
/// routes use different keys. The page reads `success` on the task route and the HTTP status on
/// the legacy route, and shows `message` or `error` when the reply was refused.
#[derive(Debug, Clone, PartialEq, Eq, Default, Serialize, Deserialize)]
pub struct SubmitResult {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub success: Option<bool>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub status: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub message: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub error: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub clear_content: Option<bool>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub persistent: Option<bool>,
}

/// `POST /api/tasks/{id}/activate`.
#[derive(Debug, Clone, PartialEq, Eq, Default, Serialize, Deserialize)]
pub struct ActivateResult {
    #[serde(default)]
    pub success: bool,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub active_task_id: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub error: Option<String>,
}

/// The answer of the routes that write a setting or stop the service: `update-notification-config`,
/// `update-feedback-config`, `reset-feedback-config`, `update-language`, `test-bark` and `close`.
/// A refused write carries `error` and `fields`. A save that reached no file carries
/// `persisted: false`.
#[derive(Debug, Clone, PartialEq, Eq, Default, Serialize, Deserialize)]
pub struct WriteReply {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub status: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub message: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub error: Option<String>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub fields: Vec<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub persisted: Option<bool>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub language: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub defaults: Option<FeedbackDefaults>,
}

/// An answer that only says whether the server did it, as `POST /api/system/ios-a2hs-dismiss`.
#[derive(Debug, Clone, PartialEq, Eq, Default, Serialize, Deserialize)]
pub struct SuccessReply {
    #[serde(default)]
    pub success: bool,
}

/// `GET /api/system/open-config-file/info`.
#[derive(Debug, Clone, PartialEq, Eq, Default, Serialize, Deserialize)]
pub struct OpenConfigFileInfo {
    #[serde(default)]
    pub success: bool,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub editor: Option<String>,
    #[serde(default)]
    pub editor_available: bool,
    #[serde(default)]
    pub system_fallback_available: bool,
    #[serde(default)]
    pub allowed_paths: Vec<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub primary_path: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub error: Option<String>,
}

/// `POST /api/system/open-config-file`.
#[derive(Debug, Clone, PartialEq, Eq, Default, Serialize, Deserialize)]
pub struct OpenConfigFileResult {
    #[serde(default)]
    pub success: bool,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub path: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub editor: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub error: Option<String>,
}

/// `GET /api/system/network-base-url-status`. `recommendation` is `ok` when the address that
/// the server advertises can be reached from another device.
#[derive(Debug, Clone, PartialEq, Eq, Default, Serialize, Deserialize)]
pub struct NetworkBaseUrlStatus {
    #[serde(default)]
    pub success: bool,
    #[serde(default)]
    pub is_loopback: bool,
    #[serde(default)]
    pub effective_base_url: String,
    #[serde(default)]
    pub external_safe_base_url: String,
    #[serde(default)]
    pub suggested_lan_base_url: String,
    #[serde(default)]
    pub port: u16,
    #[serde(default)]
    pub recommendation: String,
}

/// One entry of the slash menu.
#[derive(Debug, Clone, PartialEq, Eq, Default, Serialize, Deserialize)]
pub struct Skill {
    #[serde(default)]
    pub name: String,
    #[serde(default)]
    pub insert: String,
    #[serde(default)]
    pub description: String,
    #[serde(default)]
    pub kind: String,
    #[serde(default)]
    pub source: String,
}

/// `GET /api/skills`.
#[derive(Debug, Clone, PartialEq, Eq, Default, Serialize, Deserialize)]
pub struct SkillsResponse {
    #[serde(default)]
    pub status: String,
    #[serde(default)]
    pub skills: Vec<Skill>,
    #[serde(default)]
    pub truncated: bool,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub message: Option<String>,
}

/// Body of `POST /api/update-notification-config`. The page sends camelCase keys, and only the
/// keys that changed. The server also takes snake_case names and ignores `debug`,
/// `system_enabled`, `retry_count`, `retry_delay` and `bark_timeout`.
#[derive(Debug, Clone, PartialEq, Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct NotificationConfigUpdate {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub enabled: Option<bool>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub web_enabled: Option<bool>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub web_icon: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub web_timeout: Option<u32>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub auto_request_permission: Option<bool>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub sound_enabled: Option<bool>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub sound_file: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub sound_mute: Option<bool>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub sound_volume: Option<u32>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub mobile_optimized: Option<bool>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub mobile_vibrate: Option<bool>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub macos_native_enabled: Option<bool>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub bark_enabled: Option<bool>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub bark_url: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub bark_device_key: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub bark_icon: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub bark_action: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub bark_url_template: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub bark_level: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub bark_volume: Option<u32>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub bark_sound: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub bark_call: Option<bool>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub bark_group: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub bark_is_archive: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub bark_ttl: Option<u32>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub bark_subtitle: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub bark_image: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub bark_markdown: Option<bool>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub bark_retract: Option<bool>,
}

/// Body of `POST /api/update-feedback-config`. Each key replaces the stored value, and a list
/// replaces the whole list.
#[derive(Debug, Clone, PartialEq, Eq, Default, Serialize, Deserialize)]
pub struct FeedbackConfigUpdate {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub frontend_countdown: Option<u32>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub resubmit_prompt: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub prompt_suffix: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub resubmit_followups: Option<Vec<String>>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub resubmit_mode: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub prompt_suffix_presets: Option<Vec<PromptSuffixPreset>>,
}

/// Body of `POST /api/update-language`. The value is `auto`, `en`, `zh-CN` or `zh-TW`.
#[derive(Debug, Clone, PartialEq, Eq, Default, Serialize, Deserialize)]
pub struct LanguageUpdate {
    #[serde(default)]
    pub language: String,
}

/// Body of `POST /api/test-bark`. It holds the Bark keys of the settings form, without
/// `bark_retract`, which has no meaning for a test push.
#[derive(Debug, Clone, PartialEq, Eq, Default, Serialize, Deserialize)]
pub struct BarkTestRequest {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub bark_url: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub bark_device_key: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub bark_icon: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub bark_action: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub bark_url_template: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub bark_level: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub bark_volume: Option<u32>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub bark_sound: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub bark_call: Option<bool>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub bark_group: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub bark_is_archive: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub bark_ttl: Option<u32>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub bark_subtitle: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub bark_image: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub bark_markdown: Option<bool>,
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn notification_config_has_34_keys() {
        let value = serde_json::to_value(NotificationConfig::default()).unwrap();
        assert_eq!(value.as_object().map(|map| map.len()), Some(34));
    }

    #[test]
    fn missing_keys_read_as_the_defaults() {
        let parsed: NotificationConfig = serde_json::from_str(r#"{"sound_volume": 10}"#).unwrap();
        assert_eq!(parsed.sound_volume, 10);
        assert_eq!(parsed.web_timeout, 5000);
        assert_eq!(parsed.bark_url_template, "{base_url}/?task_id={task_id}");
    }

    #[test]
    fn a_config_answer_with_null_option_lists_reads_them_as_empty() {
        // The oracle writes exactly this for a task that was made without options.
        let parsed: ConfigResponse = serde_json::from_str(
            r#"{"has_content": true, "prompt": "p", "predefined_options": null, "predefined_options_defaults": null}"#,
        )
        .unwrap();
        assert!(parsed.has_content);
        assert!(parsed.predefined_options.is_empty());
        assert!(parsed.predefined_options_defaults.is_empty());
        let kept: ConfigResponse = serde_json::from_str(
            r#"{"predefined_options": ["a"], "predefined_options_defaults": [true]}"#,
        )
        .unwrap();
        assert_eq!(kept.predefined_options, ["a"]);
        assert_eq!(kept.predefined_options_defaults, [true]);
    }

    #[test]
    fn empty_answer_parses_as_the_default() {
        let parsed: ConfigResponse = serde_json::from_str("{}").unwrap();
        assert_eq!(parsed, ConfigResponse::default());
        let prompts: FeedbackPromptsResponse = serde_json::from_str("{}").unwrap();
        assert_eq!(prompts, FeedbackPromptsResponse::default());
    }

    #[test]
    fn defaults_of_a_reset_become_prompts() {
        let prompts = FeedbackPrompts::from(FeedbackDefaults::default());
        assert_eq!(prompts, FeedbackPrompts::default());
    }

    #[test]
    fn update_bodies_send_only_what_changed() {
        let update = NotificationConfigUpdate {
            sound_volume: Some(20),
            bark_is_archive: Some("never".into()),
            ..Default::default()
        };
        assert_eq!(
            serde_json::to_string(&update).unwrap(),
            r#"{"soundVolume":20,"barkIsArchive":"never"}"#
        );
        let feedback = FeedbackConfigUpdate {
            resubmit_followups: Some(vec![]),
            ..Default::default()
        };
        assert_eq!(
            serde_json::to_string(&feedback).unwrap(),
            r#"{"resubmit_followups":[]}"#
        );
    }
}

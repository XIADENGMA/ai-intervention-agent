//! `POST /api/test-bark`: send one test push with the values typed into the settings page,
//! saved or not.
//!
//! The push goes through a provider of its own that is closed when the answer is known. The
//! settings of the process are not read, except the address of the Web UI for the click link.

use std::sync::Arc;

use axum::extract::{Extension, State};
use axum::http::StatusCode;
use axum::response::Response;
use serde_json::{Map, Value, json};

use crate::clock::Clock;
use crate::config::NotificationConfig;
use crate::i18n::get_locale_message;
use crate::notify::bark_options::{
    BARK_IS_ARCHIVE_DEFAULT, BARK_LEVEL_DEFAULT, BARK_VOLUME_DEFAULT, OPTION_KEYS, default_option,
    normalize_option, unusable_option_fields,
};
use crate::notify::models::{NotificationEvent, NotificationTrigger, NotificationType};
use crate::notify::providers::bark::BarkNotificationProvider;
use crate::notify::providers::{NotificationProvider, ProviderError};
use crate::notify::pyjson::truthy;
use crate::notify::pyrepr::str_value;
use crate::notify::settings::SettingsHandle;
use crate::pycompat::strip;
use crate::web::body::{RequiredJsonObject, fields_that_are_not_text, invalid_value_response};
use crate::web::environ::RequestFacts;
use crate::web::errors;
use crate::web::state::AppState;

use super::base_url::resolve_external_base_url;
use super::helpers::request_language;

const DEFAULT_BARK_URL: &str = "https://api.day.app/push";
const DEFAULT_URL_TEMPLATE: &str = "{base_url}/?task_id={task_id}";
/// The task that the click link of a test push names. No such task exists.
const TEST_TASK_ID: &str = "test-task-id";
/// What the click link of a test push ends with, so that the page can tell it from a real one.
const TEST_SENTINEL: &str = "aiia_test=1";
/// The most characters of the server's reason that the answer repeats.
const DETAIL_CHARS: usize = 300;

/// Why a request is turned away before anything is sent.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Refusal {
    /// Values that cannot be used: a field that is no text, a Bark option that cannot be read.
    InvalidFields(Vec<String>),
    /// The device key is empty or only blanks.
    DeviceKeyEmpty,
}

impl Refusal {
    pub fn response(&self, lang: &str) -> Response {
        match self {
            Self::InvalidFields(fields) => invalid_value_response(fields, lang),
            Self::DeviceKeyEmpty => errors::json(
                StatusCode::BAD_REQUEST,
                &json!({
                    "status": "error",
                    "message": get_locale_message("notify.deviceKeyEmpty", lang, &[]),
                }),
            ),
        }
    }
}

/// The text of a field that is text or `null`. `null` is Python's `None`, which the provider
/// reads as empty.
fn text_of(value: Option<&Value>, default: &str) -> String {
    match value {
        None => default.to_owned(),
        Some(Value::String(text)) => text.clone(),
        Some(_) => String::new(),
    }
}

/// `str(value or "").strip()` for the click template. A value that is false in Python is empty.
fn template_of(value: Option<&Value>) -> String {
    let text = match value {
        None => DEFAULT_URL_TEMPLATE.to_owned(),
        Some(value) if truthy(value) => str_value(value),
        Some(_) => String::new(),
    };
    strip(&text).to_owned()
}

/// The click template of a test push, ending with the sentinel that the page looks for.
pub fn test_template(template: &str) -> String {
    if template.is_empty() || template.contains("aiia_test=") {
        return template.to_owned();
    }
    let separator = if template.contains('?') { '&' } else { '?' };
    format!("{template}{separator}{TEST_SENTINEL}")
}

fn set_option(config: &mut NotificationConfig, key: &str, value: &Value) {
    let text = || value.as_str().unwrap_or_default().to_owned();
    match key {
        "bark_level" => config.bark_level = value.as_str().unwrap_or(BARK_LEVEL_DEFAULT).to_owned(),
        "bark_volume" => config.bark_volume = value.as_i64().unwrap_or(BARK_VOLUME_DEFAULT),
        "bark_sound" => config.bark_sound = text(),
        "bark_call" => config.bark_call = value.as_bool().unwrap_or_default(),
        "bark_group" => config.bark_group = text(),
        "bark_is_archive" => {
            config.bark_is_archive = value.as_str().unwrap_or(BARK_IS_ARCHIVE_DEFAULT).to_owned();
        }
        "bark_ttl" => config.bark_ttl = value.as_i64().unwrap_or_default(),
        "bark_subtitle" => config.bark_subtitle = text(),
        "bark_image" => config.bark_image = text(),
        "bark_markdown" => config.bark_markdown = value.as_bool().unwrap_or_default(),
        "bark_retract" => config.bark_retract = value.as_bool().unwrap_or_default(),
        _ => {}
    }
}

/// The settings that the test runs with: what the page typed, the Bark options read the way the
/// settings file reads them, and nothing else from the process.
pub fn provider_config(data: &Map<String, Value>) -> Result<NotificationConfig, Refusal> {
    let url = data.get("bark_url");
    let key = data.get("bark_device_key");
    let icon = data.get("bark_icon");
    let action = data.get("bark_action");

    let mut unusable = fields_that_are_not_text(&[
        ("bark_url", url),
        ("bark_device_key", key),
        ("bark_icon", icon),
        ("bark_action", action),
    ]);
    let options: Map<String, Value> = OPTION_KEYS
        .iter()
        .map(|name| {
            let given = data.get(*name).cloned().unwrap_or(Value::Null);
            ((*name).to_owned(), given)
        })
        .collect();
    unusable.extend(unusable_option_fields(&options));
    if !unusable.is_empty() {
        tracing::warn!(fields = ?unusable, "a Bark test request was refused: a value cannot be used");
        return Err(Refusal::InvalidFields(unusable));
    }

    let device_key = strip(&text_of(key, "")).to_owned();
    if device_key.is_empty() {
        return Err(Refusal::DeviceKeyEmpty);
    }

    let mut config = NotificationConfig {
        bark_enabled: true,
        bark_url: text_of(url, DEFAULT_BARK_URL),
        bark_device_key: device_key,
        bark_icon: text_of(icon, ""),
        bark_action: text_of(action, "none"),
        bark_url_template: test_template(&template_of(data.get("bark_url_template"))),
        ..NotificationConfig::default()
    };
    for key in OPTION_KEYS {
        let given = match data.get(key) {
            Some(value) => value.clone(),
            None => default_option(key).unwrap_or(Value::Null),
        };
        if let Some(value) = normalize_option(key, &given) {
            set_option(&mut config, key, &value);
        }
    }
    Ok(config)
}

/// The event of the test push. `base_url` is the address of the Web UI, empty when unknown.
pub fn test_event(base_url: &str, lang: &str, now_seconds: f64) -> NotificationEvent {
    let mut event = NotificationEvent::new(
        format!("test_bark_{}", now_seconds as i64),
        get_locale_message("notify.barkTestTitle", lang, &[]),
        get_locale_message("notify.barkTestBody", lang, &[]),
        NotificationTrigger::Immediate,
        now_seconds,
    );
    event.types = vec![NotificationType::Bark];
    event.metadata.insert("test".to_owned(), Value::Bool(true));
    event
        .metadata
        .insert("task_id".to_owned(), Value::from(TEST_TASK_ID));
    if !base_url.is_empty() {
        event
            .metadata
            .insert("base_url".to_owned(), Value::from(base_url));
    }
    event
}

/// Send `event` through a provider that lives for this one push. What the provider writes into
/// the metadata is applied to `event`, where the answer reads it.
pub async fn send_test(
    config: NotificationConfig,
    event: &mut NotificationEvent,
    clock: Arc<dyn Clock>,
) -> Result<bool, ProviderError> {
    let provider = BarkNotificationProvider::new(SettingsHandle::new(config), clock);
    let sent = provider.send(event).await;
    provider.close();
    let delivery = sent?;
    for (key, value) in delivery.metadata {
        event.metadata.insert(key, value);
    }
    Ok(delivery.ok)
}

/// The answer to a push that was tried. A reason from the server is repeated, with its status.
/// A failure that left no reason points at the settings.
pub fn answer(sent: bool, metadata: &Map<String, Value>, lang: &str) -> Response {
    if sent {
        return errors::json(
            StatusCode::OK,
            &json!({
                "status": "success",
                "message": get_locale_message("notify.testSuccess", lang, &[]),
            }),
        );
    }
    let message = match metadata.get("bark_error") {
        Some(Value::Object(error)) if error.get("detail").is_some_and(truthy) => {
            let detail: String = str_value(&error["detail"])
                .chars()
                .take(DETAIL_CHARS)
                .collect();
            let hint = match error.get("status_code") {
                Some(code) if truthy(code) => format!("(HTTP {}) ", str_value(code)),
                _ => String::new(),
            };
            get_locale_message(
                "notify.sendFailedDetail",
                lang,
                &[("detail", &format!("{hint}{detail}"))],
            )
        }
        _ => get_locale_message("notify.sendFailedConfig", lang, &[]),
    };
    failure(&message)
}

fn failure(message: &str) -> Response {
    errors::json(
        StatusCode::INTERNAL_SERVER_ERROR,
        &json!({"status": "error", "message": message}),
    )
}

pub(super) async fn test_bark(
    State(state): State<AppState>,
    Extension(facts): Extension<RequestFacts>,
    RequiredJsonObject(data): RequiredJsonObject,
) -> Response {
    let lang = request_language(&state, &facts);
    let config = match provider_config(&data) {
        Ok(config) => config,
        Err(refusal) => return refusal.response(lang),
    };
    let base_url = resolve_external_base_url(&state.config.snapshot());
    let mut event = test_event(&base_url, lang, state.clock.unix_seconds());
    match send_test(config, &mut event, Arc::clone(&state.clock)).await {
        Ok(sent) => answer(sent, &event.metadata, lang),
        Err(error) => {
            tracing::error!(%error, "the Bark test push failed");
            failure(&get_locale_message("notify.testFailed", lang, &[]))
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn body(value: Value) -> Map<String, Value> {
        match value {
            Value::Object(map) => map,
            other => panic!("not an object: {other}"),
        }
    }

    #[test]
    fn the_sentinel_joins_the_template_with_the_right_separator() {
        assert_eq!(
            test_template("{base_url}/?task_id={task_id}"),
            "{base_url}/?task_id={task_id}&aiia_test=1"
        );
        assert_eq!(
            test_template("{base_url}/open"),
            "{base_url}/open?aiia_test=1"
        );
    }

    #[test]
    fn a_template_that_has_the_sentinel_or_is_empty_stays() {
        assert_eq!(test_template(""), "");
        assert_eq!(
            test_template("{base_url}/?aiia_test=0"),
            "{base_url}/?aiia_test=0"
        );
    }

    #[test]
    fn a_template_that_is_not_text_is_read_as_python_prints_it() {
        let config = provider_config(&body(json!({
            "bark_device_key": "key", "bark_url_template": 5
        })))
        .expect("the request is usable");
        assert_eq!(config.bark_url_template, "5?aiia_test=1");
        let config = provider_config(&body(json!({
            "bark_device_key": "key", "bark_url_template": 0
        })))
        .expect("the request is usable");
        assert_eq!(config.bark_url_template, "");
    }

    #[test]
    fn a_missing_template_is_the_default_and_a_null_one_is_empty() {
        let missing = provider_config(&body(json!({"bark_device_key": "key"})))
            .expect("the request is usable");
        assert_eq!(
            missing.bark_url_template,
            "{base_url}/?task_id={task_id}&aiia_test=1"
        );
        let null = provider_config(&body(json!({
            "bark_device_key": "key", "bark_url_template": null
        })))
        .expect("the request is usable");
        assert_eq!(null.bark_url_template, "");
    }

    #[test]
    fn the_defaults_fill_what_the_page_left_out() {
        let config = provider_config(&body(json!({"bark_device_key": " key "})))
            .expect("the request is usable");
        assert!(config.bark_enabled);
        assert_eq!(config.bark_url, "https://api.day.app/push");
        assert_eq!(config.bark_device_key, "key");
        assert_eq!(config.bark_action, "none");
        assert_eq!(config.bark_level, "default");
        assert_eq!(config.bark_volume, 5);
    }

    #[test]
    fn a_null_address_is_empty_so_that_nothing_can_be_sent() {
        let config = provider_config(&body(json!({
            "bark_device_key": "key", "bark_url": null
        })))
        .expect("the request is usable");
        assert_eq!(config.bark_url, "");
    }

    #[test]
    fn the_options_are_read_as_the_settings_file_reads_them() {
        let config = provider_config(&body(json!({
            "bark_device_key": "key",
            "bark_level": " Critical ",
            "bark_volume": "7",
            "bark_call": "on",
            "bark_is_archive": "ALWAYS",
            "bark_ttl": 12.9,
            "bark_group": "g",
            "bark_markdown": 1,
        })))
        .expect("the request is usable");
        assert_eq!(config.bark_level, "critical");
        assert_eq!(config.bark_volume, 7);
        assert!(config.bark_call);
        assert_eq!(config.bark_is_archive, "always");
        assert_eq!(config.bark_ttl, 12);
        assert_eq!(config.bark_group, "g");
        assert!(config.bark_markdown);
    }

    #[test]
    fn fields_that_are_not_text_and_options_that_cannot_be_read_are_named_together() {
        let refusal = provider_config(&body(json!({
            "bark_device_key": 5,
            "bark_icon": [],
            "bark_level": "loud",
            "bark_volume": "x",
        })))
        .expect_err("the request is refused");
        assert_eq!(
            refusal,
            Refusal::InvalidFields(vec![
                "bark_device_key".into(),
                "bark_icon".into(),
                "bark_level".into(),
                "bark_volume".into(),
            ])
        );
    }

    #[test]
    fn a_key_of_blanks_is_an_empty_key() {
        for key in ["", "   ", "\u{3000}", "\t\n"] {
            let refusal = provider_config(&body(json!({"bark_device_key": key})))
                .expect_err("the request is refused");
            assert_eq!(refusal, Refusal::DeviceKeyEmpty);
        }
        let refusal = provider_config(&body(json!({"bark_device_key": null})))
            .expect_err("the request is refused");
        assert_eq!(refusal, Refusal::DeviceKeyEmpty);
        let refusal = provider_config(&body(json!({}))).expect_err("the request is refused");
        assert_eq!(refusal, Refusal::DeviceKeyEmpty);
    }

    #[test]
    fn the_event_names_the_test_task_and_the_base_url_when_there_is_one() {
        let event = test_event("http://ai.local:8080", "en", 1_700_000_000.9);
        assert_eq!(event.id, "test_bark_1700000000");
        assert_eq!(event.types, vec![NotificationType::Bark]);
        assert_eq!(
            Value::Object(event.metadata),
            json!({"test": true, "task_id": "test-task-id", "base_url": "http://ai.local:8080"})
        );
        let bare = test_event("", "en", 1.0);
        assert_eq!(
            Value::Object(bare.metadata),
            json!({"test": true, "task_id": "test-task-id"})
        );
    }

    async fn message_of(response: Response) -> (StatusCode, Value) {
        let status = response.status();
        let bytes = axum::body::to_bytes(response.into_body(), usize::MAX)
            .await
            .expect("the body is readable");
        (status, serde_json::from_slice(&bytes).expect("JSON"))
    }

    #[tokio::test]
    async fn a_reason_from_the_server_is_repeated_with_its_status() {
        let metadata = body(json!({"bark_error": {"status_code": 401, "detail": "bad key"}}));
        let (status, json) = message_of(answer(false, &metadata, "en")).await;
        assert_eq!(status, StatusCode::INTERNAL_SERVER_ERROR);
        assert_eq!(json["status"], "error");
        let text = json["message"].as_str().unwrap_or_default();
        assert!(text.contains("(HTTP 401) bad key"), "{text}");
    }

    #[tokio::test]
    async fn a_reason_without_a_status_has_no_hint() {
        let metadata = body(json!({"bark_error": {"detail": "slow"}}));
        let (_, json) = message_of(answer(false, &metadata, "en")).await;
        let text = json["message"].as_str().unwrap_or_default();
        assert!(text.contains("slow") && !text.contains("HTTP"), "{text}");
    }

    #[tokio::test]
    async fn a_reason_is_cut_to_three_hundred_characters() {
        let metadata = body(json!({"bark_error": {"detail": "é".repeat(500)}}));
        let (_, json) = message_of(answer(false, &metadata, "en")).await;
        let text = json["message"].as_str().unwrap_or_default();
        assert_eq!(text.matches('é').count(), 300);
    }

    #[tokio::test]
    async fn a_failure_without_a_reason_points_at_the_settings() {
        let generic = get_locale_message("notify.sendFailedConfig", "en", &[]);
        for metadata in [
            body(json!({})),
            body(json!({"bark_error": {"detail": ""}})),
            body(json!({"bark_error": {"status_code": 500}})),
            body(json!({"bark_error": "text"})),
        ] {
            let (status, json) = message_of(answer(false, &metadata, "en")).await;
            assert_eq!(status, StatusCode::INTERNAL_SERVER_ERROR);
            assert_eq!(json["message"], generic);
        }
    }

    #[tokio::test]
    async fn success_is_a_200() {
        let (status, json) = message_of(answer(true, &Map::new(), "en")).await;
        assert_eq!(status, StatusCode::OK);
        assert_eq!(json["status"], "success");
    }
}

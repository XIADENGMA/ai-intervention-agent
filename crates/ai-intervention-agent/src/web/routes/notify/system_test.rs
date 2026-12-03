//! `POST /api/system/notifications/test`: the self-test of the notification channels.
//!
//! Ops and monitoring call it. It answers one question: would a notification go out now, with
//! the settings in force? Each call that finds a channel on really sends one, so it is limited
//! to six a minute.

use std::sync::Arc;

use axum::extract::State;
use axum::http::StatusCode;
use axum::response::Response;
use serde_json::{Map, Value, json};

use crate::config::NotificationConfig;
use crate::logging::{Zone, format_timestamp};
use crate::notify::manager::NotificationRequest;
use crate::notify::models::NotificationType;
use crate::notify::pyjson::truthy;
use crate::notify::pyrepr::{repr_str, str_value};
use crate::pycompat::strip;
use crate::web::body::OptionalJsonObject;
use crate::web::errors;
use crate::web::state::AppState;

use super::helpers::refresh_settings;

/// The values of `provider`, sorted, as Python prints the set in the refusal.
const PROVIDER_NAMES: &str = "['all', 'bark', 'sound', 'system', 'web']";
const DEFAULT_TITLE: &str = "System self-test";

/// The channels in the order that `provider = "all"` sends to them.
const CHANNELS: [(&str, NotificationType); 4] = [
    ("bark", NotificationType::Bark),
    ("web", NotificationType::Web),
    ("sound", NotificationType::Sound),
    ("system", NotificationType::System),
];

/// `str(value or default).strip()`: a value that is false in Python takes the default.
fn text_or(value: Option<&Value>, default: &str) -> String {
    let text = match value {
        Some(value) if truthy(value) => str_value(value),
        _ => default.to_owned(),
    };
    strip(&text).to_owned()
}

/// The channel the caller asked for: `all` when the key is missing or false, else the text
/// lower-cased. `Err` holds the 400 message for a name that is none of the channels.
pub fn read_provider(data: &Map<String, Value>) -> Result<String, String> {
    let provider = text_or(data.get("provider"), "all").to_lowercase();
    if provider == "all" || CHANNELS.iter().any(|(name, _)| *name == provider) {
        Ok(provider)
    } else {
        Err(format!(
            "provider 必须是 {PROVIDER_NAMES} 之一，当前传入 {}",
            repr_str(&provider)
        ))
    }
}

/// The channels to send to: the one asked for, or every one for `all`, as far as the settings
/// turn them on. Sound also needs `sound_mute` off.
pub fn chosen_channels(config: &NotificationConfig, provider: &str) -> Vec<NotificationType> {
    let on = |name: &str| match name {
        "bark" => config.bark_enabled,
        "web" => config.web_enabled,
        "sound" => config.sound_enabled && !config.sound_mute,
        _ => config.system_enabled,
    };
    CHANNELS
        .iter()
        .filter(|(name, _)| (provider == "all" || provider == *name) && on(name))
        .map(|(_, kind)| *kind)
        .collect()
}

/// The title and the text of the test notification. A custom one is trimmed, and a blank one
/// is the default. The default text carries the local time of the request.
pub fn read_texts(data: &Map<String, Value>, now_text: &str) -> (String, String) {
    let title = match text_or(data.get("title"), DEFAULT_TITLE) {
        title if title.is_empty() => DEFAULT_TITLE.to_owned(),
        title => title,
    };
    let default_message = format!(
        "System notification self-test triggered at {now_text} via /api/system/notifications/test"
    );
    let message = match text_or(data.get("message"), &default_message) {
        message if message.is_empty() => default_message,
        message => message,
    };
    (title, message)
}

/// The local time as `%Y-%m-%d %H:%M:%S`: the time stamp of a log line without its milliseconds.
fn local_time_text(unix_seconds: f64) -> String {
    format_timestamp(unix_seconds, Zone::Local)
        .chars()
        .take(19)
        .collect()
}

const DISABLED: &str = "通知功能在 config 中被禁用（notification.enabled=false）";
const NO_CHANNEL: &str = "没有可触发的 provider；请检查 notification.{bark|web|sound|system}_enabled，声音通道还要看 notification.sound_mute";

/// What the self-test comes to once the settings are known.
#[derive(Debug)]
pub enum Plan {
    /// The `provider` names no channel. The message is the answer of the 400.
    Invalid(String),
    /// Nothing goes out. The message says why.
    Refused(&'static str),
    Send {
        request: NotificationRequest,
        /// The values of the channels in `request.types`, as the answer lists them.
        dispatched: Vec<&'static str>,
    },
}

/// Decide what to do with a request. `settings` is asked for after the `provider` is accepted,
/// because that is when Python reads the settings file again. `now_text` is the local time that
/// the default text names.
pub fn plan(
    data: &Map<String, Value>,
    settings: impl FnOnce() -> Arc<NotificationConfig>,
    now_text: &str,
) -> Plan {
    let provider = match read_provider(data) {
        Ok(provider) => provider,
        Err(message) => return Plan::Invalid(message),
    };
    let config = settings();
    if !config.enabled {
        return Plan::Refused(DISABLED);
    }
    let types = chosen_channels(&config, &provider);
    if types.is_empty() {
        return Plan::Refused(NO_CHANNEL);
    }
    let (title, message) = read_texts(data, now_text);
    let dispatched = types.iter().map(|kind| kind.as_str()).collect();
    let mut request = NotificationRequest::new(title, message).priority_text("normal");
    request.types = Some(types);
    request.metadata = Map::from_iter([
        ("r141_self_test".to_owned(), Value::Bool(true)),
        ("provider_param".to_owned(), Value::from(provider)),
    ]);
    Plan::Send {
        request,
        dispatched,
    }
}

/// The 400 for a `provider` that names no channel.
pub fn invalid(message: &str) -> Response {
    errors::json(
        StatusCode::BAD_REQUEST,
        &json!({
            "success": false,
            "error": "invalid_provider",
            "message": message,
        }),
    )
}

/// The 200 for a test that sends nothing.
pub fn refused(message: &str) -> Response {
    errors::json(
        StatusCode::OK,
        &json!({
            "success": false,
            "event_id": "",
            "providers_dispatched": [],
            "message": message,
        }),
    )
}

/// The 200 for a test that was handed to the manager. An empty id means that the manager sent
/// nothing, and the answer says success all the same.
pub fn sent(event_id: &str, dispatched: &[&str]) -> Response {
    errors::json(
        StatusCode::OK,
        &json!({
            "success": true,
            "event_id": event_id,
            "providers_dispatched": dispatched,
            "message": format!(
                "已触发 self-test 到 {} 个 provider；投递结果请查看 /api/system/health 的 checks.notification 字段",
                dispatched.len()
            ),
        }),
    )
}

pub(super) async fn system_notifications_test(
    State(state): State<AppState>,
    OptionalJsonObject(data): OptionalJsonObject,
) -> Response {
    let current_settings = || {
        refresh_settings(&state);
        state.notifier.config()
    };
    let now_text = local_time_text(state.clock.unix_seconds());
    match plan(&data, current_settings, &now_text) {
        Plan::Invalid(message) => invalid(&message),
        Plan::Refused(message) => refused(message),
        Plan::Send {
            request,
            dispatched,
        } => {
            let event_id = state.notifier.send_notification(request).await;
            tracing::info!(
                event_id = %event_id,
                types = ?dispatched,
                "System notification self-test"
            );
            sent(&event_id, &dispatched)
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
    fn a_missing_or_false_provider_is_all() {
        for data in [
            json!({}),
            json!({"provider": null}),
            json!({"provider": ""}),
            json!({"provider": 0}),
        ] {
            assert_eq!(read_provider(&body(data)).as_deref(), Ok("all"));
        }
    }

    #[test]
    fn a_provider_is_trimmed_and_lower_cased() {
        assert_eq!(
            read_provider(&body(json!({"provider": " BARK "}))).as_deref(),
            Ok("bark")
        );
    }

    #[test]
    fn a_provider_that_is_none_of_them_is_named_in_python_notation() {
        assert_eq!(
            read_provider(&body(json!({"provider": "Weibo"}))),
            Err(
                "provider 必须是 ['all', 'bark', 'sound', 'system', 'web'] 之一，当前传入 'weibo'"
                    .to_owned()
            )
        );
        assert_eq!(
            read_provider(&body(json!({"provider": ["x"]}))),
            Err("provider 必须是 ['all', 'bark', 'sound', 'system', 'web'] 之一，当前传入 \"['x']\"".to_owned())
        );
    }

    fn config(edit: impl FnOnce(&mut NotificationConfig)) -> NotificationConfig {
        let mut config = NotificationConfig {
            web_enabled: false,
            sound_enabled: false,
            system_enabled: false,
            bark_enabled: false,
            ..NotificationConfig::default()
        };
        edit(&mut config);
        config
    }

    #[test]
    fn all_sends_to_every_channel_that_is_on_in_a_fixed_order() {
        let config = config(|c| {
            c.system_enabled = true;
            c.bark_enabled = true;
            c.web_enabled = true;
        });
        assert_eq!(
            chosen_channels(&config, "all"),
            [
                NotificationType::Bark,
                NotificationType::Web,
                NotificationType::System
            ]
        );
    }

    #[test]
    fn one_channel_is_sent_to_only_when_it_is_on() {
        let config = config(|c| c.web_enabled = true);
        assert_eq!(chosen_channels(&config, "web"), [NotificationType::Web]);
        assert!(chosen_channels(&config, "bark").is_empty());
    }

    #[test]
    fn sound_also_needs_the_mute_off() {
        let muted = config(|c| {
            c.sound_enabled = true;
            c.sound_mute = true;
        });
        assert!(chosen_channels(&muted, "sound").is_empty());
        assert!(chosen_channels(&muted, "all").is_empty());
        let loud = config(|c| c.sound_enabled = true);
        assert_eq!(chosen_channels(&loud, "sound"), [NotificationType::Sound]);
    }

    #[test]
    fn the_default_texts_name_the_time() {
        let (title, message) = read_texts(&body(json!({})), "2026-12-03 10:11:12");
        assert_eq!(title, "System self-test");
        assert_eq!(
            message,
            "System notification self-test triggered at 2026-12-03 10:11:12 via /api/system/notifications/test"
        );
    }

    #[test]
    fn custom_texts_are_trimmed_and_blank_ones_are_the_default() {
        let (title, message) =
            read_texts(&body(json!({"title": "  Hi  ", "message": " there "})), "t");
        assert_eq!((title.as_str(), message.as_str()), ("Hi", "there"));
        let (title, message) = read_texts(&body(json!({"title": "   ", "message": "\n"})), "t");
        assert_eq!(title, "System self-test");
        assert!(message.starts_with("System notification self-test triggered at t"));
    }

    #[test]
    fn texts_that_are_not_text_are_printed_as_python_prints_them() {
        let (title, message) = read_texts(&body(json!({"title": 12, "message": [1, "a"]})), "t");
        assert_eq!((title.as_str(), message.as_str()), ("12", "[1, 'a']"));
    }

    #[test]
    fn the_local_time_is_the_clock_of_the_machine_cut_to_the_second() {
        use chrono::TimeZone as _;

        let expected = chrono::Local
            .timestamp_opt(1_700_000_000, 0)
            .single()
            .expect("the time exists in the zone of the machine")
            .format("%Y-%m-%d %H:%M:%S")
            .to_string();
        assert_eq!(local_time_text(1_700_000_000.987), expected);
    }

    fn settings(config: NotificationConfig) -> impl FnOnce() -> Arc<NotificationConfig> {
        move || Arc::new(config)
    }

    #[test]
    fn a_provider_that_is_refused_does_not_ask_for_the_settings() {
        let refused = plan(
            &body(json!({"provider": "x"})),
            || panic!("the settings were read"),
            "t",
        );
        assert!(matches!(refused, Plan::Invalid(_)));
    }

    #[test]
    fn the_global_switch_wins_over_the_channels() {
        let off = config(|c| {
            c.enabled = false;
            c.bark_enabled = true;
        });
        let refused = plan(&body(json!({})), settings(off), "t");
        assert!(matches!(refused, Plan::Refused(DISABLED)));
    }

    #[test]
    fn no_channel_that_is_on_is_a_refusal() {
        let refused = plan(&body(json!({})), settings(config(|_| {})), "t");
        assert!(matches!(refused, Plan::Refused(NO_CHANNEL)));
    }

    #[test]
    fn a_test_carries_the_marks_of_a_self_test() {
        let on = config(|c| c.bark_enabled = true);
        let data = body(json!({"provider": "Bark", "title": " T "}));
        let Plan::Send {
            request,
            dispatched,
        } = plan(&data, settings(on), "now")
        else {
            panic!("the test was not sent");
        };
        assert_eq!(dispatched, ["bark"]);
        assert_eq!(request.title, "T");
        assert_eq!(request.types, Some(vec![NotificationType::Bark]));
        assert_eq!(
            Value::Object(request.metadata),
            json!({"r141_self_test": true, "provider_param": "bark"})
        );
    }

    async fn answer_of(response: Response) -> (StatusCode, Value) {
        let status = response.status();
        let bytes = axum::body::to_bytes(response.into_body(), usize::MAX)
            .await
            .expect("the body is readable");
        (status, serde_json::from_slice(&bytes).expect("JSON"))
    }

    #[tokio::test]
    async fn an_empty_event_id_is_still_a_success() {
        let (status, json) = answer_of(sent("", &["web", "sound"])).await;
        assert_eq!(status, StatusCode::OK);
        assert_eq!(json["success"], true);
        assert_eq!(json["event_id"], "");
        assert_eq!(json["providers_dispatched"], json!(["web", "sound"]));
        assert!(
            json["message"]
                .as_str()
                .unwrap_or_default()
                .contains("2 个 provider")
        );
    }

    #[tokio::test]
    async fn a_refusal_names_no_event_and_no_channel() {
        let (status, json) = answer_of(refused(DISABLED)).await;
        assert_eq!(status, StatusCode::OK);
        assert_eq!(json["success"], false);
        assert_eq!(json["event_id"], "");
        assert_eq!(json["providers_dispatched"], json!([]));
    }

    #[tokio::test]
    async fn a_bad_provider_is_a_400_with_a_machine_readable_error() {
        let (status, json) = answer_of(invalid("m")).await;
        assert_eq!(status, StatusCode::BAD_REQUEST);
        assert_eq!(json["error"], "invalid_provider");
        assert_eq!(json["success"], false);
    }
}

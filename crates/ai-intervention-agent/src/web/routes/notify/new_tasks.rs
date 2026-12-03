//! `POST /api/notify-new-tasks`: push a Bark notification for new tasks.
//!
//! The MCP process calls it, behind the token wall. The page no longer does.

use std::sync::Arc;

use axum::extract::{Extension, State};
use axum::http::StatusCode;
use axum::response::Response;
use serde_json::{Map, Value, json};

use crate::config::NotificationConfig;
use crate::i18n::get_locale_message;
use crate::notify::manager::NotificationRequest;
use crate::notify::models::NotificationType;
use crate::notify::pyrepr::str_value;
use crate::web::body::RequiredJsonObject;
use crate::web::environ::RequestFacts;
use crate::web::errors;
use crate::web::state::AppState;

use super::helpers::{refresh_settings, request_language};

/// The most task ids that a request is read for.
const TASK_ID_LIMIT: usize = 50;
/// The most characters of one task id.
const TASK_ID_CHARS: usize = 200;
const TITLE: &str = "AI Intervention Agent";
/// Past this a float no longer fits `i128`, and Python's `int()` is no use to a message anyway.
const WHOLE_LIMIT: f64 = 1.0e38;

/// `count` after Python's `int()`.
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum Count {
    Whole(i128),
    /// A float of 1e38 or more. Python keeps every digit. A JSON number cannot, so it stays a
    /// float in the metadata, and the message prints its exact digits.
    Huge(f64),
}

impl Count {
    fn is_positive(self) -> bool {
        match self {
            Self::Whole(count) => count > 0,
            Self::Huge(count) => count > 0.0,
        }
    }

    fn is_one(self) -> bool {
        self == Self::Whole(1)
    }

    /// `str(count)`.
    pub fn text(self) -> String {
        match self {
            Self::Whole(count) => count.to_string(),
            Self::Huge(count) => format!("{count:.0}"),
        }
    }

    fn to_value(self) -> Value {
        match self {
            Self::Whole(count) => i64::try_from(count)
                .map(Value::from)
                .or_else(|_| u64::try_from(count).map(Value::from))
                .unwrap_or_else(|_| Value::from(count as f64)),
            Self::Huge(count) => Value::from(count),
        }
    }
}

/// `int(raw)` for a number, which a boolean is too. Anything else, and a float that `int()`
/// refuses (NaN, infinity), counts as 0.
fn read_count(raw: Option<&Value>) -> Count {
    match raw {
        Some(Value::Bool(flag)) => Count::Whole(i128::from(*flag)),
        Some(Value::Number(number)) => {
            if let Some(whole) = number.as_i64() {
                return Count::Whole(i128::from(whole));
            }
            if let Some(whole) = number.as_u64() {
                return Count::Whole(i128::from(whole));
            }
            let float = number.as_f64().unwrap_or(0.0);
            if !float.is_finite() {
                Count::Whole(0)
            } else if float.abs() < WHOLE_LIMIT {
                Count::Whole(float.trunc() as i128)
            } else {
                Count::Huge(float.trunc())
            }
        }
        _ => Count::Whole(0),
    }
}

/// The task ids of a request, from `taskIds` or, when the key is absent, `task_ids`.
///
/// Only the first 50 entries are looked at. `null` and empty entries are dropped, the others
/// become text, cut to 200 characters. A key that is present and `null` does not fall back.
pub fn read_task_ids(data: &Map<String, Value>) -> Vec<String> {
    let raw = match data.get("taskIds") {
        Some(value) => Some(value),
        None => data.get("task_ids"),
    };
    let Some(Value::Array(items)) = raw else {
        return Vec::new();
    };
    items
        .iter()
        .take(TASK_ID_LIMIT)
        .filter(|item| !item.is_null())
        .map(str_value)
        .filter(|text| !text.is_empty())
        .map(|text| text.chars().take(TASK_ID_CHARS).collect())
        .collect()
}

/// The tasks a request announces.
#[derive(Debug, Clone, PartialEq)]
pub struct NewTasks {
    pub task_ids: Vec<String>,
    pub count: Count,
}

impl NewTasks {
    /// A count that is missing, no number or not above zero is the number of task ids.
    pub fn from_body(data: &Map<String, Value>) -> Self {
        let task_ids = read_task_ids(data);
        let mut count = read_count(data.get("count"));
        if !count.is_positive() {
            count = Count::Whole(task_ids.len() as i128);
        }
        Self { task_ids, count }
    }

    /// Whether there is anything to announce.
    pub fn is_empty(&self) -> bool {
        !self.count.is_positive()
    }

    /// The text of the push. One task is named. Several are counted. The words are Chinese
    /// whatever the language of the page.
    pub fn message(&self) -> String {
        match self.task_ids.first() {
            Some(first) if self.count.is_one() => format!("有新提问：{first}"),
            _ => format!("收到 {} 条新提问", self.count.text()),
        }
    }

    /// The notification that goes to Bark and nowhere else.
    pub fn request(&self) -> NotificationRequest {
        let mut request = NotificationRequest::new(TITLE, self.message()).priority_text("normal");
        request.types = Some(vec![NotificationType::Bark]);
        request.metadata = Map::from_iter([
            ("source".to_owned(), json!("web_ui")),
            ("event".to_owned(), json!("new_tasks")),
            ("count".to_owned(), self.count.to_value()),
            ("task_ids".to_owned(), json!(self.task_ids)),
        ]);
        request
    }
}

/// The message key of the reason why Bark cannot be used now, or `None` when it can.
pub fn skip_reason(config: &NotificationConfig) -> Option<&'static str> {
    if !config.enabled {
        Some("notify.globalOff")
    } else if !config.bark_enabled {
        Some("notify.barkDisabled")
    } else if config.bark_device_key.is_empty() {
        Some("notify.barkKeyEmpty")
    } else {
        None
    }
}

/// What a request comes to.
#[derive(Debug)]
pub enum Plan {
    /// Nothing is sent. The key names the reason in the message catalogue.
    Skip(&'static str),
    Send(NotificationRequest),
}

/// Decide what to do with a request. `settings` is asked for only when there is something to
/// announce, because that is when Python reads the settings file again.
pub fn plan(data: &Map<String, Value>, settings: impl FnOnce() -> Arc<NotificationConfig>) -> Plan {
    let tasks = NewTasks::from_body(data);
    if tasks.is_empty() {
        return Plan::Skip("notify.countZero");
    }
    match skip_reason(&settings()) {
        Some(reason) => Plan::Skip(reason),
        None => Plan::Send(tasks.request()),
    }
}

pub fn skipped(key: &str, lang: &str) -> Response {
    errors::json(
        StatusCode::OK,
        &json!({"status": "skipped", "message": get_locale_message(key, lang, &[])}),
    )
}

/// The answer once the manager has been asked. An empty id means that it sent nothing.
pub fn answer(event_id: &str, lang: &str) -> Response {
    if event_id.is_empty() {
        return skipped("notify.notTriggered", lang);
    }
    errors::json(
        StatusCode::OK,
        &json!({"status": "success", "event_id": event_id}),
    )
}

pub(super) async fn notify_new_tasks(
    State(state): State<AppState>,
    Extension(facts): Extension<RequestFacts>,
    RequiredJsonObject(data): RequiredJsonObject,
) -> Response {
    let lang = request_language(&state, &facts);
    let current_settings = || {
        refresh_settings(&state);
        state.notifier.config()
    };
    match plan(&data, current_settings) {
        Plan::Skip(key) => skipped(key, lang),
        Plan::Send(request) => answer(&state.notifier.send_notification(request).await, lang),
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
    fn a_boolean_count_is_a_number() {
        let tasks = NewTasks::from_body(&body(json!({"count": true})));
        assert_eq!(tasks.count, Count::Whole(1));
        assert!(NewTasks::from_body(&body(json!({"count": false}))).is_empty());
    }

    #[test]
    fn a_float_count_is_cut_towards_zero() {
        assert_eq!(read_count(Some(&json!(2.7))), Count::Whole(2));
        assert_eq!(read_count(Some(&json!(-2.7))), Count::Whole(-2));
    }

    #[test]
    fn a_count_that_is_no_number_is_zero() {
        for raw in [json!("3"), json!(null), json!([3]), json!({"n": 3})] {
            assert_eq!(read_count(Some(&raw)), Count::Whole(0));
        }
        assert_eq!(read_count(None), Count::Whole(0));
    }

    #[test]
    fn a_count_above_zero_wins_over_the_ids() {
        let tasks = NewTasks::from_body(&body(json!({"count": 3, "taskIds": ["a"]})));
        assert_eq!(tasks.count, Count::Whole(3));
        assert_eq!(tasks.message(), "收到 3 条新提问");
    }

    #[test]
    fn a_count_of_zero_or_less_is_the_number_of_ids() {
        let tasks = NewTasks::from_body(&body(json!({"count": -4, "taskIds": ["a", "b"]})));
        assert_eq!(tasks.count, Count::Whole(2));
    }

    #[test]
    fn a_huge_float_count_prints_every_digit_python_would() {
        let tasks = NewTasks::from_body(&body(json!({"count": 1e300})));
        assert_eq!(tasks.count, Count::Huge(1e300));
        let text = tasks.message();
        assert!(text.starts_with("收到 1000000000000000052504760255204420248704"));
        assert_eq!(text.chars().filter(char::is_ascii_digit).count(), 301);
    }

    #[test]
    fn one_task_is_named() {
        let tasks = NewTasks::from_body(&body(json!({"taskIds": ["task-1"]})));
        assert_eq!(tasks.message(), "有新提问：task-1");
    }

    #[test]
    fn a_count_of_one_with_no_ids_is_counted() {
        let tasks = NewTasks::from_body(&body(json!({"count": 1})));
        assert_eq!(tasks.message(), "收到 1 条新提问");
    }

    #[test]
    fn task_ids_are_text_cut_and_filtered() {
        let long = "é".repeat(250);
        let ids = read_task_ids(&body(json!({
            "taskIds": [null, "", "a", 7, 1.5, true, [1, "x"], {"k": null}, long]
        })));
        assert_eq!(ids.len(), 7);
        assert_eq!(
            ids[..6],
            ["a", "7", "1.5", "True", "[1, 'x']", "{'k': None}"]
        );
        assert_eq!(ids[6].chars().count(), 200);
    }

    #[test]
    fn only_the_first_fifty_entries_are_read() {
        let mut items = vec![json!(null); 49];
        items.extend([json!("kept"), json!("late")]);
        let ids = read_task_ids(&body(json!({ "taskIds": items })));
        assert_eq!(ids, ["kept"]);
    }

    #[test]
    fn the_legacy_key_is_read_only_when_the_new_one_is_absent() {
        let legacy = body(json!({"task_ids": ["old"]}));
        assert_eq!(read_task_ids(&legacy), ["old"]);
        let both = body(json!({"taskIds": ["new"], "task_ids": ["old"]}));
        assert_eq!(read_task_ids(&both), ["new"]);
        let null = body(json!({"taskIds": null, "task_ids": ["old"]}));
        assert!(read_task_ids(&null).is_empty());
        let text = body(json!({"taskIds": "old"}));
        assert!(read_task_ids(&text).is_empty());
    }

    #[test]
    fn the_request_goes_to_bark_alone_with_the_counts_in_the_metadata() {
        let tasks = NewTasks::from_body(&body(json!({"count": 2, "taskIds": ["a", "b"]})));
        let request = tasks.request();
        assert_eq!(request.title, "AI Intervention Agent");
        assert_eq!(request.types, Some(vec![NotificationType::Bark]));
        assert_eq!(
            Value::Object(request.metadata),
            json!({"source": "web_ui", "event": "new_tasks", "count": 2, "task_ids": ["a", "b"]})
        );
    }

    #[test]
    fn the_first_reason_to_skip_wins() {
        let config = |enabled, bark_enabled, key: &str| NotificationConfig {
            enabled,
            bark_enabled,
            bark_device_key: key.to_owned(),
            ..NotificationConfig::default()
        };
        assert_eq!(
            skip_reason(&config(false, false, "")),
            Some("notify.globalOff")
        );
        assert_eq!(
            skip_reason(&config(true, false, "")),
            Some("notify.barkDisabled")
        );
        assert_eq!(
            skip_reason(&config(true, true, "")),
            Some("notify.barkKeyEmpty")
        );
        assert_eq!(skip_reason(&config(true, true, "key")), None);
    }

    fn ready() -> Arc<NotificationConfig> {
        Arc::new(NotificationConfig {
            bark_enabled: true,
            bark_device_key: "key".to_owned(),
            ..NotificationConfig::default()
        })
    }

    #[test]
    fn the_settings_are_asked_for_only_when_there_is_something_to_announce() {
        let nothing = plan(&body(json!({"count": 0})), || {
            panic!("the settings were read")
        });
        assert!(matches!(nothing, Plan::Skip("notify.countZero")));
        let off = plan(&body(json!({"count": 1})), || {
            Arc::new(NotificationConfig::default())
        });
        assert!(matches!(off, Plan::Skip("notify.barkDisabled")));
        let go = plan(&body(json!({"taskIds": ["a"]})), ready);
        assert!(matches!(go, Plan::Send(_)));
    }

    async fn answer_of(response: Response) -> (StatusCode, Value) {
        let status = response.status();
        let bytes = axum::body::to_bytes(response.into_body(), usize::MAX)
            .await
            .expect("the body is readable");
        (status, serde_json::from_slice(&bytes).expect("JSON"))
    }

    #[tokio::test]
    async fn an_event_id_is_reported_and_an_empty_one_is_skipped() {
        let (status, json) = answer_of(answer("evt-1", "en")).await;
        assert_eq!(status, StatusCode::OK);
        assert_eq!(json, json!({"status": "success", "event_id": "evt-1"}));
        let (status, json) = answer_of(answer("", "en")).await;
        assert_eq!(status, StatusCode::OK);
        assert_eq!(json["status"], "skipped");
    }
}

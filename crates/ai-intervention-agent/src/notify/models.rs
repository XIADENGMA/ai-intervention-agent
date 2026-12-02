//! The notification event and the enums it uses. Port of `notification_models.py`.
//!
//! An event says what to tell the user, through which channels, and how often it may be tried
//! again. The manager decides what to do with it. The channels read it and write their result
//! into its metadata.

use serde::Serialize;
use serde_json::{Map, Value};

use super::pyint::int_from_value;

/// The ways to reach the user.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum NotificationType {
    /// A browser notification. The server only records it for the page to pick up.
    Web,
    Sound,
    /// A push to the Bark app on an iPhone.
    Bark,
    /// A notification of the operating system.
    System,
}

impl NotificationType {
    /// Every member, in the order of the Python enum.
    pub const ALL: [Self; 4] = [Self::Web, Self::Sound, Self::Bark, Self::System];

    /// The value of the Python enum member, which is also the name in the JSON.
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Web => "web",
            Self::Sound => "sound",
            Self::Bark => "bark",
            Self::System => "system",
        }
    }

    /// `NotificationType(text)`. `None` is Python's `ValueError`.
    pub fn from_value(text: &str) -> Option<Self> {
        Self::ALL.into_iter().find(|kind| kind.as_str() == text)
    }
}

/// When a notification is sent. The manager only sends `Immediate` and `Delayed` events. The
/// other three are queued and never trigger a send.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum NotificationTrigger {
    Immediate,
    Delayed,
    Repeat,
    FeedbackReceived,
    Error,
}

impl NotificationTrigger {
    pub const ALL: [Self; 5] = [
        Self::Immediate,
        Self::Delayed,
        Self::Repeat,
        Self::FeedbackReceived,
        Self::Error,
    ];

    pub fn as_str(self) -> &'static str {
        match self {
            Self::Immediate => "immediate",
            Self::Delayed => "delayed",
            Self::Repeat => "repeat",
            Self::FeedbackReceived => "feedback_received",
            Self::Error => "error",
        }
    }

    pub fn from_value(text: &str) -> Option<Self> {
        Self::ALL.into_iter().find(|kind| kind.as_str() == text)
    }
}

/// Stored on the event, never read by the send path: it changes no routing, fallback or
/// throttling.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum NotificationPriority {
    Low,
    Normal,
    High,
    Urgent,
}

impl NotificationPriority {
    pub const ALL: [Self; 4] = [Self::Low, Self::Normal, Self::High, Self::Urgent];

    pub fn as_str(self) -> &'static str {
        match self {
            Self::Low => "low",
            Self::Normal => "normal",
            Self::High => "high",
            Self::Urgent => "urgent",
        }
    }

    pub fn from_value(text: &str) -> Option<Self> {
        Self::ALL.into_iter().find(|kind| kind.as_str() == text)
    }
}

/// The most that `retry_count` and `max_retries` can hold.
pub const RETRY_LIMIT: i64 = 100;
const MAX_RETRIES_DEFAULT: i64 = 3;

/// The value that `retry_count` takes for `value`. A value that `int()` cannot read, and
/// `null`, give 0. The result is cut to 0 to 100.
pub fn clamp_retry_count(value: &Value) -> i64 {
    int_from_value(value).unwrap_or(0).clamp(0, RETRY_LIMIT)
}

/// The value that `max_retries` takes for `value`. A value that `int()` cannot read, and
/// `null`, give 3. The result is cut to 0 to 100.
pub fn clamp_max_retries(value: &Value) -> i64 {
    int_from_value(value)
        .unwrap_or(MAX_RETRIES_DEFAULT)
        .clamp(0, RETRY_LIMIT)
}

/// One notification: title, message, channels, trigger and retry bookkeeping.
///
/// The fields are in the order of the Python model, which is the order of the JSON that the
/// in-flight file holds. The retry counters are private because every write to them goes
/// through the clamp, as `validate_assignment` does in Python.
#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct NotificationEvent {
    pub id: String,
    pub title: String,
    pub message: String,
    pub trigger: NotificationTrigger,
    pub types: Vec<NotificationType>,
    /// Caller data for the channels. The channels also write their results here.
    pub metadata: Map<String, Value>,
    /// Unix seconds when the event was made.
    pub timestamp: f64,
    retry_count: i64,
    max_retries: i64,
    pub priority: NotificationPriority,
    pub source: Option<String>,
    pub dedupe_key: Option<String>,
}

impl NotificationEvent {
    /// An event with the Python defaults: no channels, empty metadata, no retry made, three
    /// allowed, normal priority.
    pub fn new(
        id: impl Into<String>,
        title: impl Into<String>,
        message: impl Into<String>,
        trigger: NotificationTrigger,
        timestamp: f64,
    ) -> Self {
        Self {
            id: id.into(),
            title: title.into(),
            message: message.into(),
            trigger,
            types: Vec::new(),
            metadata: Map::new(),
            timestamp,
            retry_count: 0,
            max_retries: MAX_RETRIES_DEFAULT,
            priority: NotificationPriority::Normal,
            source: None,
            dedupe_key: None,
        }
    }

    /// How many retries were made.
    pub fn retry_count(&self) -> i64 {
        self.retry_count
    }

    /// How many retries are allowed.
    pub fn max_retries(&self) -> i64 {
        self.max_retries
    }

    pub fn set_retry_count(&mut self, value: &Value) {
        self.retry_count = clamp_retry_count(value);
    }

    pub fn set_max_retries(&mut self, value: &Value) {
        self.max_retries = clamp_max_retries(value);
    }

    /// `model_dump(mode="json")`: what the in-flight file stores for the event.
    pub fn to_json(&self) -> Value {
        serde_json::to_value(self).unwrap_or(Value::Null)
    }
}

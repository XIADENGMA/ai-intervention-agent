//! The four events of the task stream and what the page does with each of them.
//!
//! The page never reads the payload of `task_changed` and `gap_warning`: either event only says
//! that the list must be read again. `config_changed` carries an optional hint for the toast.

use serde_json::Value;

use crate::js;
use crate::live::ReadReason;

/// Where the page opens the task stream.
pub const EVENTS_PATH: &str = "/api/events";

/// The toast text when the language file has no words for the event and the server sent none.
pub const CONFIG_CHANGED_FALLBACK: &str =
    "The config file changed. Refresh the page to see the latest content.";

/// The language key of the toast text. A lookup that fails returns the key itself.
pub const CONFIG_CHANGED_KEY: &str = "status.configChangedReload";

/// How long a toast for a config change is held back after this page saved the config itself.
pub const ECHO_WINDOW_DEFAULT_MS: f64 = 5_000.0;

/// An event name that the page has a listener for.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum StreamEvent {
    TaskChanged,
    GapWarning,
    ConfigChanged,
    Heartbeat,
}

/// A list read that an event asks for, and how long to wait first. A read that waits is merged
/// with the next one that is asked for, so a burst of events costs one read.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct PlannedRead {
    pub reason: ReadReason,
    pub delay_ms: u64,
}

/// The list read that follows a stream that has just opened. The stream only carries what happens
/// from now on, and the replay behind `last_event_id` cannot be trusted (a restarted server
/// numbers its events from 1 again), so what happened before is read from the list.
pub const READ_AFTER_OPEN: PlannedRead = PlannedRead {
    reason: ReadReason::SseOpen,
    delay_ms: 0,
};

impl StreamEvent {
    pub fn from_name(name: &str) -> Option<Self> {
        match name {
            "task_changed" => Some(Self::TaskChanged),
            "gap_warning" => Some(Self::GapWarning),
            "config_changed" => Some(Self::ConfigChanged),
            "heartbeat" => Some(Self::Heartbeat),
            _ => None,
        }
    }

    pub const fn name(self) -> &'static str {
        match self {
            Self::TaskChanged => "task_changed",
            Self::GapWarning => "gap_warning",
            Self::ConfigChanged => "config_changed",
            Self::Heartbeat => "heartbeat",
        }
    }

    /// The read this event asks for. A change waits 80 ms so that a burst is read once. A gap
    /// means that events were lost, so the list is read at once.
    pub const fn planned_read(self) -> Option<PlannedRead> {
        match self {
            Self::TaskChanged => Some(PlannedRead {
                reason: ReadReason::Sse,
                delay_ms: 80,
            }),
            Self::GapWarning => Some(PlannedRead {
                reason: ReadReason::SseGap,
                delay_ms: 0,
            }),
            Self::ConfigChanged | Self::Heartbeat => None,
        }
    }
}

/// The address of the stream: with the id of the last event that this page saw, so that the
/// server may replay what came between.
pub fn events_url(last_event_id: Option<&str>) -> String {
    match last_event_id {
        Some(id) if !id.is_empty() => {
            format!(
                "{EVENTS_PATH}?last_event_id={}",
                js::encode_uri_component(id)
            )
        }
        _ => EVENTS_PATH.to_owned(),
    }
}

/// The id to keep after an event or a message of another tab carried `incoming`. The larger
/// number wins. An id that is not a number replaces the old one, and so does any id when the old
/// one is not a number, because a restarted server may count from 1 again with its own scheme.
pub fn merge_last_event_id(current: Option<&str>, incoming: &str) -> Option<String> {
    let current = current.filter(|id| !id.is_empty());
    if incoming.is_empty() {
        return current.map(str::to_owned);
    }
    let next = js::string_to_number(incoming);
    let previous = current.map_or(f64::NAN, js::string_to_number);
    if !next.is_finite() || !previous.is_finite() || next >= previous {
        Some(incoming.to_owned())
    } else {
        current.map(str::to_owned)
    }
}

/// The text of the toast for a `config_changed` event. `translated` is what the language lookup
/// of [`CONFIG_CHANGED_KEY`] returned. The hint of the server is shown only when the language
/// file has no words of its own, so a translated page stays in its language.
pub fn config_changed_hint(translated: &str, data: &str) -> String {
    let own = if translated.is_empty() || translated == CONFIG_CHANGED_KEY {
        CONFIG_CHANGED_FALLBACK
    } else {
        translated
    };
    if own != CONFIG_CHANGED_FALLBACK {
        return own.to_owned();
    }
    let text = if data.is_empty() { "{}" } else { data };
    let hint = serde_json::from_str::<Value>(text)
        .ok()
        .and_then(|detail| {
            detail
                .get("hint")
                .and_then(Value::as_str)
                .map(str::to_owned)
        })
        .filter(|hint| !hint.is_empty());
    hint.unwrap_or_else(|| own.to_owned())
}

/// The end of the window in which a `config_changed` toast is held back, after the page asked
/// for a window of `ms` (5 s when it gave no usable number). A window never gets shorter.
pub fn extend_echo_window(until_ms: f64, now_ms: i64, ms: Option<f64>) -> f64 {
    let duration = match ms {
        Some(ms) if ms > 0.0 => ms,
        _ => ECHO_WINDOW_DEFAULT_MS,
    };
    let until = now_ms as f64 + duration;
    if until > until_ms { until } else { until_ms }
}

/// Whether the window is open at `now_ms`. An end of 0 means that no window was ever opened.
pub fn echo_window_is_open(until_ms: f64, now_ms: i64) -> bool {
    until_ms != 0.0 && (now_ms as f64) < until_ms
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_task_change_waits_and_a_gap_does_not() {
        assert_eq!(
            StreamEvent::TaskChanged.planned_read(),
            Some(PlannedRead {
                reason: ReadReason::Sse,
                delay_ms: 80
            })
        );
        assert_eq!(
            StreamEvent::GapWarning.planned_read(),
            Some(PlannedRead {
                reason: ReadReason::SseGap,
                delay_ms: 0
            })
        );
        assert_eq!(StreamEvent::Heartbeat.planned_read(), None);
        assert_eq!(StreamEvent::ConfigChanged.planned_read(), None);
    }

    #[test]
    fn only_the_four_names_are_events() {
        for name in ["task_changed", "gap_warning", "config_changed", "heartbeat"] {
            let event = StreamEvent::from_name(name).expect("a known name");
            assert_eq!(event.name(), name);
        }
        assert_eq!(StreamEvent::from_name("log_level_changed"), None);
        assert_eq!(StreamEvent::from_name("Task_Changed"), None);
    }

    #[test]
    fn the_address_carries_the_last_id_encoded() {
        assert_eq!(events_url(None), "/api/events");
        assert_eq!(events_url(Some("")), "/api/events");
        assert_eq!(events_url(Some("17")), "/api/events?last_event_id=17");
        assert_eq!(
            events_url(Some("a b&c=é")),
            "/api/events?last_event_id=a%20b%26c%3D%C3%A9"
        );
    }

    #[test]
    fn the_larger_id_wins_and_a_word_replaces() {
        assert_eq!(merge_last_event_id(Some("5"), "7").as_deref(), Some("7"));
        assert_eq!(merge_last_event_id(Some("7"), "5").as_deref(), Some("7"));
        assert_eq!(merge_last_event_id(Some("7"), "7").as_deref(), Some("7"));
        assert_eq!(
            merge_last_event_id(Some("7"), "abc").as_deref(),
            Some("abc")
        );
        assert_eq!(merge_last_event_id(Some("abc"), "3").as_deref(), Some("3"));
        assert_eq!(merge_last_event_id(None, "3").as_deref(), Some("3"));
        assert_eq!(merge_last_event_id(Some("7"), "").as_deref(), Some("7"));
        assert_eq!(merge_last_event_id(None, ""), None);
    }

    #[test]
    fn the_id_is_read_as_the_engine_reads_a_number() {
        assert_eq!(
            merge_last_event_id(Some("10"), "0x9").as_deref(),
            Some("10")
        );
        assert_eq!(
            merge_last_event_id(Some("10"), " 9 ").as_deref(),
            Some("10")
        );
        assert_eq!(
            merge_last_event_id(Some("10"), "1e2").as_deref(),
            Some("1e2")
        );
    }

    #[test]
    fn the_hint_comes_from_the_language_file_first() {
        let data = r#"{"hint":"from the server"}"#;
        assert_eq!(config_changed_hint("Neu laden", data), "Neu laden");
        assert_eq!(
            config_changed_hint(CONFIG_CHANGED_KEY, data),
            "from the server"
        );
        assert_eq!(config_changed_hint("", data), "from the server");
    }

    #[test]
    fn the_fallback_stays_when_the_server_sends_no_usable_hint() {
        for data in [
            "",
            "{}",
            "not json",
            "null",
            "[]",
            r#"{"hint":""}"#,
            r#"{"hint":3}"#,
        ] {
            assert_eq!(
                config_changed_hint(CONFIG_CHANGED_KEY, data),
                CONFIG_CHANGED_FALLBACK,
                "{data}"
            );
        }
    }

    #[test]
    fn the_window_opens_for_five_seconds_by_default_and_never_shrinks() {
        assert_eq!(extend_echo_window(0.0, 1_000, None), 6_000.0);
        assert_eq!(extend_echo_window(0.0, 1_000, Some(0.0)), 6_000.0);
        assert_eq!(extend_echo_window(0.0, 1_000, Some(-5.0)), 6_000.0);
        assert_eq!(extend_echo_window(0.0, 1_000, Some(2_000.0)), 3_000.0);
        assert_eq!(extend_echo_window(9_000.0, 1_000, Some(2_000.0)), 9_000.0);
    }

    #[test]
    fn the_window_is_closed_at_its_end() {
        assert!(!echo_window_is_open(0.0, 10));
        assert!(echo_window_is_open(100.0, 99));
        assert!(!echo_window_is_open(100.0, 100));
    }
}

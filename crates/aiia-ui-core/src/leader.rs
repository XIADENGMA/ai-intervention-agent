//! Which tab of the browser holds the task stream.
//!
//! Every tab of a browser profile that shows the page joins one channel. One of them, the leader,
//! holds the stream and tells the others about each event. The rest read their lists when told.
//! This module holds the rules and the messages. The state and the timers are in
//! [`crate::live`].

use std::cmp::Ordering;

use serde::Serialize;
use serde_json::{Map, Value};

use crate::js;

/// The name of the channel that the tabs share.
pub const CHANNEL_NAME: &str = "aiia:sse:v1";
/// How long a tab that has just joined waits for a leader to speak before it takes over.
pub const ELECTION_DELAY_MS: u64 = 160;
/// How long after the last word of a leader the other tabs call it gone.
pub const LEADER_STALE_MS: i64 = 5_000;
/// How often the leader says that it is still there.
pub const LEADER_HEARTBEAT_MS: u64 = 2_000;
/// How often a follower looks for a leader that fell silent.
pub const WATCHDOG_MS: u64 = 2_500;
/// The wait before a new election after a leader said that it is leaving.
pub const LEADER_GONE_ELECTION_MS: u64 = 50;

/// The id of a tab on the channel (`_makeSseSharedClientId`): `tab-`, the time in base 36, a dash,
/// and the first 8 digits of a random fraction in base 36. `random` is a number in `[0, 1)`. The
/// page draws it once, when it starts, and keeps the id for as long as it lives.
pub fn make_client_id(now_ms: i64, random: f64) -> String {
    format!(
        "tab-{}-{}",
        js::integer_to_base36(now_ms),
        js::fraction_base36_digits(random, 8)
    )
}

/// The timer delay of an election. A request for 0 ms gets the standard wait, as the page's
/// `delay || 160` does. The watchdog relies on it.
pub const fn election_delay_ms(requested_ms: u64) -> u64 {
    if requested_ms == 0 {
        ELECTION_DELAY_MS
    } else {
        requested_ms
    }
}

/// An election stands down when a leader spoke less than [`LEADER_STALE_MS`] ago.
pub fn leader_is_fresh(leader_id: Option<&str>, seen_at_ms: i64, now_ms: i64) -> bool {
    leader_id.is_some() && now_ms - seen_at_ms < LEADER_STALE_MS
}

/// The watchdog of a follower calls the leader gone when there is none, or when it last spoke more
/// than [`LEADER_STALE_MS`] ago. A clock that was set back makes `now_ms - seen_at_ms` negative,
/// and the leader then lives until the clock has caught up.
pub fn leader_is_lost(leader_id: Option<&str>, seen_at_ms: i64, now_ms: i64) -> bool {
    leader_id.is_none() || now_ms - seen_at_ms > LEADER_STALE_MS
}

/// What a leader does when it hears another tab claim the lead.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Contest {
    /// The other id is the lower one: give up the stream.
    StepDown,
    /// The own id is the lower one: say again that this tab leads.
    Defend,
}

/// The lower id wins, compared as the page compares strings: by UTF-16 code unit.
pub fn contest(other_id: &str, own_id: &str) -> Contest {
    if js::compare_utf16(other_id, own_id) == Ordering::Less {
        Contest::StepDown
    } else {
        Contest::Defend
    }
}

/// The kind of a message on the channel.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum Kind {
    /// A tab has joined and asks the leader to speak.
    Hello,
    /// The leader claims or repeats the lead.
    Leader,
    /// The leader's stream has opened.
    Open,
    /// The leader leaves.
    LeaderGone,
    /// The leader passes on one event of the stream.
    Event,
    /// The leader's stream failed.
    Error,
}

impl Kind {
    fn from_name(name: &str) -> Option<Self> {
        match name {
            "hello" => Some(Self::Hello),
            "leader" => Some(Self::Leader),
            "open" => Some(Self::Open),
            "leader_gone" => Some(Self::LeaderGone),
            "event" => Some(Self::Event),
            "error" => Some(Self::Error),
            _ => None,
        }
    }
}

/// A message that this tab sends. The keys are the ones the other tabs read, with the same names
/// that the page of the old version used, so that tabs of both versions can share one channel
/// during an update.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Post {
    pub kind: Kind,
    pub client_id: String,
    pub ts: i64,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub last_event_id: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub leader_id: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub event_type: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub data: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub event_last_event_id: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub reconnect_in_ms: Option<u64>,
}

impl Post {
    pub fn new(kind: Kind, client_id: &str, ts: i64, last_event_id: Option<&str>) -> Self {
        Self {
            kind,
            client_id: client_id.to_owned(),
            ts,
            last_event_id: last_event_id.filter(|id| !id.is_empty()).map(str::to_owned),
            leader_id: None,
            event_type: None,
            data: None,
            event_last_event_id: None,
            reconnect_in_ms: None,
        }
    }

    pub fn with_leader(mut self, leader_id: &str) -> Self {
        self.leader_id = Some(leader_id.to_owned());
        self
    }

    pub fn with_event(mut self, event_type: &str, data: &str) -> Self {
        self.event_type = Some(event_type.to_owned());
        self.data = Some(data.to_owned());
        self
    }

    pub fn with_event_last_event_id(mut self, id: &str) -> Self {
        self.event_last_event_id = Some(id.to_owned());
        self
    }

    pub fn with_reconnect_in(mut self, delay_ms: u64) -> Self {
        self.reconnect_in_ms = Some(delay_ms);
        self
    }
}

/// `String(map[key] || "")`: the value as text when it is truthy, and an empty text otherwise.
fn text_or_empty(map: &Map<String, Value>, key: &str) -> String {
    match map.get(key) {
        Some(value) if js::truthy(value) => js::to_js_string(value),
        _ => String::new(),
    }
}

/// `typeof map[key] === "string" ? map[key] : ""`.
fn string_or_empty(map: &Map<String, Value>, key: &str) -> String {
    map.get(key)
        .and_then(Value::as_str)
        .unwrap_or_default()
        .to_owned()
}

/// A message from another tab, read the way the page reads it: leniently, because any script of
/// the same origin may post to the channel. The fields hold the text that the page makes of each
/// key, and an empty text when the key is missing or false.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Incoming {
    pub kind: Option<Kind>,
    /// The id that the message names as the leader: `leaderId` when it has one, else the sender.
    pub leader_id: String,
    /// `leaderId` alone, for the message that says a leader is gone.
    pub named_leader_id: String,
    /// The sender's last event id, or empty.
    pub last_event_id: String,
    pub event_type: String,
    pub data: String,
    /// The id of the event that the message passes on, or empty.
    pub event_last_event_id: String,
}

impl Incoming {
    /// Read one message. `None` means that the page ignores it: it is not an object, or it comes
    /// from this tab itself.
    pub fn parse(message: &Value, own_id: &str) -> Option<Self> {
        // An array passes the page's type test and then has no kind that the page knows.
        let Value::Object(map) = message else {
            return None;
        };
        if map.get("clientId").is_some_and(js::truthy) && text_or_empty(map, "clientId") == own_id {
            return None;
        }
        let kind = Kind::from_name(&text_or_empty(map, "kind"));
        let named_leader_id = text_or_empty(map, "leaderId");
        // A leader id that is truthy is used even when it prints as nothing, like `[]`.
        let leader_id = if map.get("leaderId").is_some_and(js::truthy) {
            named_leader_id.clone()
        } else {
            text_or_empty(map, "clientId")
        };
        let last_event_id = string_or_empty(map, "lastEventId");
        let event_last_event_id = match map.get("eventLastEventId") {
            Some(Value::String(id)) => id.clone(),
            _ => last_event_id.clone(),
        };
        Some(Self {
            kind,
            leader_id,
            named_leader_id,
            last_event_id,
            event_type: text_or_empty(map, "eventType"),
            data: string_or_empty(map, "data"),
            event_last_event_id,
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn a_request_for_no_wait_gets_the_standard_wait() {
        assert_eq!(election_delay_ms(0), 160);
        assert_eq!(election_delay_ms(50), 50);
        assert_eq!(election_delay_ms(160), 160);
    }

    #[test]
    fn a_leader_is_fresh_until_five_seconds_have_passed() {
        assert!(leader_is_fresh(Some("a"), 1_000, 5_999));
        assert!(!leader_is_fresh(Some("a"), 1_000, 6_000));
        assert!(!leader_is_fresh(None, 1_000, 1_001));
        assert!(leader_is_fresh(Some("a"), 9_000, 1_000));
    }

    #[test]
    fn a_leader_is_lost_only_after_five_seconds_and_a_moment() {
        assert!(!leader_is_lost(Some("a"), 1_000, 6_000));
        assert!(leader_is_lost(Some("a"), 1_000, 6_001));
        assert!(leader_is_lost(None, 0, 0));
        assert!(!leader_is_lost(Some("a"), 9_000, 1_000));
    }

    #[test]
    fn the_lower_id_wins_by_code_unit() {
        assert_eq!(contest("tab-a", "tab-b"), Contest::StepDown);
        assert_eq!(contest("tab-b", "tab-a"), Contest::Defend);
        assert_eq!(contest("tab-9", "tab-10"), Contest::Defend);
        assert_eq!(contest("\u{ff5e}", "\u{1f600}"), Contest::Defend);
        assert_eq!(contest("\u{1f600}", "\u{ff5e}"), Contest::StepDown);
    }

    #[test]
    fn a_client_id_is_the_time_and_eight_digits_in_base_36() {
        // Each pair is what the page's expression answers:
        // `"tab-" + now.toString(36) + "-" + random.toString(36).slice(2, 10)`.
        let cases = [
            (1_764_700_000_000, 0.5, "tab-miowtekg-i"),
            (1_764_700_000_000, 0.123_456_789, "tab-miowtekg-4fzzzxjy"),
            (
                1_764_700_000_123,
                0.987_654_321_987,
                "tab-miowtenv-zk00026b",
            ),
            (
                1_764_700_000_000,
                0.999_999_999_999,
                "tab-miowtekg-zzzzzzzx",
            ),
            (36, 1e-7, "tab-10-000061oe"),
            (0, 0.0, "tab-0-"),
        ];
        for (now_ms, random, want) in cases {
            assert_eq!(make_client_id(now_ms, random), want, "{now_ms} {random}");
        }
    }

    #[test]
    fn a_post_writes_the_keys_of_the_old_page() {
        let post = Post::new(Kind::Event, "tab-a", 5, Some("7"))
            .with_event("task_changed", "{}")
            .with_event_last_event_id("7");
        assert_eq!(
            serde_json::to_value(&post).expect("a post is plain data"),
            json!({
                "kind": "event",
                "clientId": "tab-a",
                "ts": 5,
                "lastEventId": "7",
                "eventType": "task_changed",
                "data": "{}",
                "eventLastEventId": "7"
            })
        );
        let bare = Post::new(Kind::Hello, "tab-a", 5, None);
        assert_eq!(
            serde_json::to_value(&bare).expect("a post is plain data"),
            json!({"kind": "hello", "clientId": "tab-a", "ts": 5})
        );
    }

    #[test]
    fn a_message_of_this_tab_is_ignored() {
        assert_eq!(
            Incoming::parse(&json!({"kind": "hello", "clientId": "tab-a"}), "tab-a"),
            None
        );
        assert!(Incoming::parse(&json!({"kind": "hello", "clientId": "tab-b"}), "tab-a").is_some());
    }

    #[test]
    fn what_is_not_an_object_is_ignored() {
        for message in [
            json!(null),
            json!(0),
            json!(""),
            json!("hello"),
            json!(true),
        ] {
            assert_eq!(Incoming::parse(&message, "tab-a"), None, "{message}");
        }
    }

    #[test]
    fn an_array_says_nothing_that_the_page_understands() {
        assert_eq!(Incoming::parse(&json!([1, 2]), "tab-a"), None);
    }

    #[test]
    fn a_leader_id_that_is_true_but_prints_as_nothing_is_used_as_it_is() {
        let parsed = Incoming::parse(
            &json!({"kind": "leader", "clientId": "tab-b", "leaderId": []}),
            "tab-a",
        )
        .expect("an object");
        assert_eq!(parsed.leader_id, "");
    }

    #[test]
    fn the_leader_is_the_named_one_or_else_the_sender() {
        let named = Incoming::parse(
            &json!({"kind": "leader", "clientId": "tab-b", "leaderId": "tab-c"}),
            "tab-a",
        )
        .expect("an object");
        assert_eq!(named.leader_id, "tab-c");
        let sender = Incoming::parse(&json!({"kind": "leader", "clientId": "tab-b"}), "tab-a")
            .expect("an object");
        assert_eq!(sender.leader_id, "tab-b");
        let number =
            Incoming::parse(&json!({"kind": "leader", "leaderId": 7}), "tab-a").expect("an object");
        assert_eq!(number.leader_id, "7");
        let zero =
            Incoming::parse(&json!({"kind": "leader", "leaderId": 0}), "tab-a").expect("an object");
        assert_eq!(zero.leader_id, "");
    }

    #[test]
    fn the_event_id_of_an_event_falls_back_to_the_sender_id() {
        let both = Incoming::parse(
            &json!({"kind": "event", "eventLastEventId": "3", "lastEventId": "9"}),
            "tab-a",
        )
        .expect("an object");
        assert_eq!(both.event_last_event_id, "3");
        let only_sender = Incoming::parse(&json!({"kind": "event", "lastEventId": "9"}), "tab-a")
            .expect("an object");
        assert_eq!(only_sender.event_last_event_id, "9");
        let wrong_type = Incoming::parse(
            &json!({"kind": "event", "eventLastEventId": 3, "lastEventId": "9"}),
            "tab-a",
        )
        .expect("an object");
        assert_eq!(wrong_type.event_last_event_id, "9");
    }

    #[test]
    fn a_kind_that_is_not_known_is_none() {
        let unknown = Incoming::parse(&json!({"kind": "shout"}), "tab-a").expect("an object");
        assert_eq!(unknown.kind, None);
        let number = Incoming::parse(&json!({"kind": 1}), "tab-a").expect("an object");
        assert_eq!(number.kind, None);
    }
}

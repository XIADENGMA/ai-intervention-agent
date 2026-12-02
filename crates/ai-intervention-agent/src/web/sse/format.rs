//! The text of the event stream: the payloads that the bus writes itself and the frames.
//!
//! Python builds the fixed payloads by hand, so that an idle connection never walks the JSON
//! encoder, and it writes the frames inline in the generator of `/api/events`. These functions
//! give the same bytes. The payload of an event that a caller emits goes through
//! `json.dumps(data, ensure_ascii=False)`, whose default separators are `", "` and `": "`. The
//! three fixed payloads have no spaces.

use serde_json::Value;

use crate::config::pyjson;
use crate::config::pyrepr::py_truthy;

/// The first thing on every stream, a comment that clients ignore. A WSGI server sends the head
/// with the first chunk, so without it a client on a quiet bus heard nothing for 25 seconds.
pub const CONNECTED_FRAME: &str = ": connected\n\n";

/// The text of an empty payload (`_SSE_EMPTY_JSON`).
pub const EMPTY_JSON: &str = "{}";

/// The name that a frame gets when its event has none (`or "message"`).
const DEFAULT_EVENT_NAME: &str = "message";

/// `_format_sse_heartbeat_payload(now_unix)`: the whole seconds of the wall clock.
///
/// `int()` cuts toward zero. A value that is not a finite number is the error path of Python,
/// which answers `{}`. A float is written with all its digits, as the `int` of a big float is.
pub fn heartbeat_payload(now_unix: f64) -> String {
    if !now_unix.is_finite() {
        return EMPTY_JSON.to_owned();
    }
    let whole = now_unix.trunc();
    if whole == 0.0 {
        return r#"{"ts_unix":0}"#.to_owned();
    }
    format!(r#"{{"ts_unix":{whole:.0}}}"#)
}

/// `_format_sse_gap_warning_payload(after_id)`.
pub fn gap_warning_payload(after_id: i64) -> String {
    format!(r#"{{"reason":"history_evicted","after_id":{after_id}}}"#)
}

/// `_format_sse_oversize_drop_payload(...)`. Only the name of the dropped event is free text, so
/// only that goes through the JSON encoder. The branch that returns `None` when the encoder
/// fails has no counterpart: a Rust string always encodes.
pub fn oversize_drop_payload(
    original_event_type: &str,
    size_bytes: usize,
    limit_bytes: usize,
) -> String {
    let name = pyjson::dumps(&Value::String(original_event_type.to_owned()), false);
    format!(
        r#"{{"original_event_type":{name},"size_bytes":{size_bytes},"limit_bytes":{limit_bytes}}}"#
    )
}

/// `_serialize_sse_payload(data)`: the text that goes after `data:`.
///
/// Every falsy payload is an empty object, as `data or {}` has it: `None`, `False`, zero, an
/// empty string, list or object. The branch where the encoder raises has no counterpart.
pub fn serialize_payload(data: &Value) -> String {
    if py_truthy(data) {
        pyjson::dumps(data, false)
    } else {
        EMPTY_JSON.to_owned()
    }
}

/// `_sse_serialized_utf8_exceeds_limit(serialized, limit)`: whether the text is longer than
/// `limit` bytes of UTF-8, and the count that goes into the notice.
///
/// A text of at most a quarter of the limit in characters cannot exceed it, and then the count is
/// of characters. Near the limit the count is of bytes.
pub fn utf8_exceeds_limit(serialized: &str, limit: usize) -> (bool, usize) {
    let char_count = serialized.chars().count();
    if char_count.saturating_mul(4) <= limit {
        return (false, char_count);
    }
    if serialized.is_ascii() {
        return (char_count > limit, char_count);
    }
    let byte_count = serialized.len();
    (byte_count > limit, byte_count)
}

/// The frame of a heartbeat.
pub fn heartbeat_frame(payload: &str) -> String {
    format!("event: heartbeat\ndata: {payload}\n\n")
}

/// The frame of an event. An id above zero gets an `id:` line, and the gap warning, which has
/// id -1, does not. An empty name is `message`.
pub fn event_frame(id: i64, event_type: &str, serialized: &str) -> String {
    let name = if event_type.is_empty() {
        DEFAULT_EVENT_NAME
    } else {
        event_type
    };
    if id > 0 {
        format!("id: {id}\nevent: {name}\ndata: {serialized}\n\n")
    } else {
        format!("event: {name}\ndata: {serialized}\n\n")
    }
}

#[cfg(test)]
mod tests {
    use serde_json::json;

    use super::*;

    #[test]
    fn the_heartbeat_is_the_whole_seconds() {
        assert_eq!(
            heartbeat_payload(1_700_000_000.9),
            r#"{"ts_unix":1700000000}"#
        );
        assert_eq!(heartbeat_payload(-1.9), r#"{"ts_unix":-1}"#);
        assert_eq!(heartbeat_payload(-0.5), r#"{"ts_unix":0}"#);
        assert_eq!(heartbeat_payload(f64::NAN), "{}");
        assert_eq!(heartbeat_payload(f64::INFINITY), "{}");
    }

    #[test]
    fn a_huge_float_keeps_every_digit() {
        assert_eq!(
            heartbeat_payload(1e22),
            r#"{"ts_unix":10000000000000000000000}"#
        );
    }

    #[test]
    fn the_fixed_payloads_have_no_spaces() {
        assert_eq!(
            gap_warning_payload(3),
            r#"{"reason":"history_evicted","after_id":3}"#
        );
        assert_eq!(
            oversize_drop_payload("task_changed", 300_000, 262_144),
            r#"{"original_event_type":"task_changed","size_bytes":300000,"limit_bytes":262144}"#
        );
        assert_eq!(
            oversize_drop_payload("a\"b\u{e9}", 1, 2),
            "{\"original_event_type\":\"a\\\"b\u{e9}\",\"size_bytes\":1,\"limit_bytes\":2}"
        );
    }

    #[test]
    fn a_falsy_payload_is_an_empty_object() {
        for falsy in [
            json!(null),
            json!(false),
            json!(0),
            json!(0.0),
            json!(""),
            json!([]),
            json!({}),
        ] {
            assert_eq!(serialize_payload(&falsy), "{}", "{falsy}");
        }
        assert_eq!(serialize_payload(&json!(true)), "true");
        assert_eq!(
            serialize_payload(&json!({"a": 1, "b": ["\u{e9}"]})),
            "{\"a\": 1, \"b\": [\"\u{e9}\"]}"
        );
    }

    #[test]
    fn the_limit_counts_bytes_only_near_the_limit() {
        assert_eq!(utf8_exceeds_limit("abc", 12), (false, 3));
        assert_eq!(utf8_exceeds_limit("abc", 11), (false, 3));
        assert_eq!(utf8_exceeds_limit("abcd", 3), (true, 4));
        assert_eq!(utf8_exceeds_limit("abc", 3), (false, 3));
        // Two characters of three bytes: six bytes, so a limit of 5 is exceeded and 6 is not.
        assert_eq!(utf8_exceeds_limit("\u{4e2d}\u{6587}", 5), (true, 6));
        assert_eq!(utf8_exceeds_limit("\u{4e2d}\u{6587}", 6), (false, 6));
        // Eight characters cannot pass 32 bytes, so the count stays a count of characters.
        assert_eq!(utf8_exceeds_limit("\u{1f600}\u{1f600}", 8), (false, 2));
    }

    #[test]
    fn a_frame_has_an_id_line_only_for_a_positive_id() {
        assert_eq!(
            event_frame(7, "task_changed", "{}"),
            "id: 7\nevent: task_changed\ndata: {}\n\n"
        );
        assert_eq!(
            event_frame(-1, "gap_warning", "{}"),
            "event: gap_warning\ndata: {}\n\n"
        );
        assert_eq!(event_frame(0, "x", "{}"), "event: x\ndata: {}\n\n");
        assert_eq!(
            event_frame(2, "", "{}"),
            "id: 2\nevent: message\ndata: {}\n\n"
        );
        assert_eq!(
            heartbeat_frame(r#"{"ts_unix":1}"#),
            "event: heartbeat\ndata: {\"ts_unix\":1}\n\n"
        );
    }
}

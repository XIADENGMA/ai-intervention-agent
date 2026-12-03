//! JSON as the Python server read and wrote it.
//!
//! Port of `text_safety.py` and the JSON parts of `web_ui_routes/_request_body.py`.
//!
//! A request body is read by [`loads_bounded`]. It decodes the bytes the way `json.loads` does
//! (BOM and UTF-16 or UTF-32 included), replaces every lone surrogate by U+FFFD, refuses a
//! document that nests containers more than [`MAX_JSON_NESTING`] deep, and refuses what
//! `serde_json` cannot hold. Decision D1: `NaN`, `Infinity` and integers over 64 bits are
//! invalid JSON here. Python accepted them.
//!
//! A Rust `String` cannot hold a lone surrogate. Text that may carry one (JSON escapes, UTF-16,
//! the `surrogatepass` form of UTF-8) is therefore cleaned while it is read, not afterwards.
//! [`clean_code_points`] is the same cleaning for code point lists, and
//! [`scrub_lone_surrogates_in_json_text`] is the part that works on JSON text. Form and query
//! text arrives as bytes that are decoded with replacement, so it never holds a surrogate.

use std::borrow::Cow;

use serde_json::{Map, Value};

use crate::pycompat;

/// Most containers (objects and arrays) a request document may nest. The first-party client
/// nests five deep.
pub const MAX_JSON_NESTING: usize = 32;

/// What replaces a lone surrogate.
pub const REPLACEMENT_CHARACTER: char = '\u{fffd}';

/// Why a body is not accepted as JSON. The caller answers `invalid_json` for every one of them.
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub enum JsonError {
    /// The bytes are not text in the encoding they announce.
    #[error("the body is not valid text in its encoding")]
    Encoding,
    /// A leading U+FEFF in text that is already decoded.
    #[error("unexpected UTF-8 BOM")]
    Bom,
    /// The text is not JSON.
    #[error("not valid JSON: {0}")]
    Syntax(String),
    /// Decision D1: an integer that fits neither `i64` nor `u64`.
    #[error("integer does not fit in 64 bits")]
    BigInteger,
    /// More than [`MAX_JSON_NESTING`] containers inside each other.
    #[error("JSON document nested deeper than {MAX_JSON_NESTING} levels")]
    TooDeep,
}

// ---------------------------------------------------------------------------------- decoding

/// The encoding that `json.detect_encoding` picks for a body.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Encoding {
    Utf8,
    Utf8Sig,
    Utf16,
    Utf16Be,
    Utf16Le,
    Utf32,
    Utf32Be,
    Utf32Le,
}

fn detect_encoding(b: &[u8]) -> Encoding {
    if b.starts_with(&[0, 0, 0xfe, 0xff]) || b.starts_with(&[0xff, 0xfe, 0, 0]) {
        return Encoding::Utf32;
    }
    if b.starts_with(&[0xfe, 0xff]) || b.starts_with(&[0xff, 0xfe]) {
        return Encoding::Utf16;
    }
    if b.starts_with(&[0xef, 0xbb, 0xbf]) {
        return Encoding::Utf8Sig;
    }
    if b.len() >= 4 {
        if b[0] == 0 {
            return if b[1] != 0 {
                Encoding::Utf16Be
            } else {
                Encoding::Utf32Be
            };
        }
        if b[1] == 0 {
            return if b[2] != 0 || b[3] != 0 {
                Encoding::Utf16Le
            } else {
                Encoding::Utf32Le
            };
        }
    } else if b.len() == 2 {
        if b[0] == 0 {
            return Encoding::Utf16Be;
        }
        if b[1] == 0 {
            return Encoding::Utf16Le;
        }
    }
    Encoding::Utf8
}

/// `bytes.decode(detect_encoding(bytes), "surrogatepass")`, with every surrogate already
/// replaced by U+FFFD. A byte sequence that the codec refuses gives [`JsonError::Encoding`].
pub fn decode_json_bytes(bytes: &[u8]) -> Result<String, JsonError> {
    match detect_encoding(bytes) {
        Encoding::Utf8 => decode_utf8_surrogatepass(bytes),
        Encoding::Utf8Sig => decode_utf8_surrogatepass(&bytes[3..]),
        Encoding::Utf16 => {
            let big = bytes.starts_with(&[0xfe, 0xff]);
            decode_utf16(&bytes[2..], big)
        }
        Encoding::Utf16Be => decode_utf16(bytes, true),
        Encoding::Utf16Le => decode_utf16(bytes, false),
        Encoding::Utf32 => {
            let big = bytes.starts_with(&[0, 0, 0xfe, 0xff]);
            decode_utf32(&bytes[4..], big)
        }
        Encoding::Utf32Be => decode_utf32(bytes, true),
        Encoding::Utf32Le => decode_utf32(bytes, false),
    }
}

/// UTF-8 where the three-byte form of a surrogate (`ED A0 80` to `ED BF BF`) is allowed, as
/// Python's `surrogatepass` does. Each such sequence becomes one U+FFFD. Every other
/// malformed sequence is an error.
fn decode_utf8_surrogatepass(bytes: &[u8]) -> Result<String, JsonError> {
    let mut out = String::with_capacity(bytes.len());
    let mut rest = bytes;
    loop {
        match std::str::from_utf8(rest) {
            Ok(text) => {
                out.push_str(text);
                return Ok(out);
            }
            Err(err) => {
                let good = err.valid_up_to();
                // `valid_up_to` marks a prefix that is valid UTF-8.
                out.push_str(std::str::from_utf8(&rest[..good]).map_err(|_| JsonError::Encoding)?);
                let bad = &rest[good..];
                let is_surrogate = bad.len() >= 3
                    && bad[0] == 0xed
                    && (0xa0..=0xbf).contains(&bad[1])
                    && (0x80..=0xbf).contains(&bad[2]);
                if !is_surrogate {
                    return Err(JsonError::Encoding);
                }
                out.push(REPLACEMENT_CHARACTER);
                rest = &bad[3..];
            }
        }
    }
}

fn decode_utf16(bytes: &[u8], big: bool) -> Result<String, JsonError> {
    if !bytes.len().is_multiple_of(2) {
        return Err(JsonError::Encoding);
    }
    let units: Vec<u16> = bytes
        .chunks_exact(2)
        .map(|c| {
            if big {
                u16::from_be_bytes([c[0], c[1]])
            } else {
                u16::from_le_bytes([c[0], c[1]])
            }
        })
        .collect();
    Ok(char::decode_utf16(units)
        .map(|r| r.unwrap_or(REPLACEMENT_CHARACTER))
        .collect())
}

fn decode_utf32(bytes: &[u8], big: bool) -> Result<String, JsonError> {
    if !bytes.len().is_multiple_of(4) {
        return Err(JsonError::Encoding);
    }
    let mut out = String::with_capacity(bytes.len() / 4);
    for c in bytes.chunks_exact(4) {
        let word = [c[0], c[1], c[2], c[3]];
        let point = if big {
            u32::from_be_bytes(word)
        } else {
            u32::from_le_bytes(word)
        };
        if point > 0x10_ffff {
            return Err(JsonError::Encoding);
        }
        out.push(char::from_u32(point).unwrap_or(REPLACEMENT_CHARACTER));
    }
    Ok(out)
}

/// A Python string, as code points, with every lone surrogate replaced by U+FFFD.
/// `scrub_lone_surrogates` on a `str`. A point above U+10FFFF cannot be in a Python string,
/// so it is not handled specially: it becomes U+FFFD as well.
pub fn clean_code_points(points: &[u32]) -> String {
    points
        .iter()
        .map(|&p| match char::from_u32(p) {
            Some(c) => c,
            None => REPLACEMENT_CHARACTER,
        })
        .collect()
}

// ------------------------------------------------------------------------------ the text pass

/// The two jobs that must happen before `serde_json` sees the text:
///
/// * a `\uD800` to `\uDFFF` escape that is not half of a valid pair becomes `\ufffd` (the
///   scanner of `json.loads` makes a lone surrogate of it, and `scrub_lone_surrogates` makes it
///   U+FFFD afterwards);
/// * an integer literal that fits neither `i64` nor `u64` is refused (decision D1);
/// * the integer literal `-0` becomes `0`, which is what Python reads (`serde_json` makes -0.0).
///
/// Nothing else changes. A text that is not JSON at all passes through and fails in the parser.
pub fn scrub_lone_surrogates_in_json_text(text: &str) -> Result<Cow<'_, str>, JsonError> {
    let bytes = text.as_bytes();
    let mut out: Option<Vec<u8>> = None;
    let mut copied_to = 0;
    let mut i = 0;
    let mut in_string = false;
    while i < bytes.len() {
        let b = bytes[i];
        if in_string {
            match b {
                b'"' => {
                    in_string = false;
                    i += 1;
                }
                b'\\' => {
                    if bytes.get(i + 1) == Some(&b'u')
                        && let Some(unit) = hex4(bytes, i + 2)
                    {
                        let pair_low = (0xd800..0xdc00).contains(&unit)
                            && bytes.get(i + 6) == Some(&b'\\')
                            && bytes.get(i + 7) == Some(&b'u')
                            && hex4(bytes, i + 8)
                                .is_some_and(|low| (0xdc00..0xe000).contains(&low));
                        if pair_low {
                            i += 12;
                        } else if (0xd800..0xe000).contains(&unit) {
                            let buf = out.get_or_insert_with(Vec::new);
                            buf.extend_from_slice(&bytes[copied_to..i]);
                            buf.extend_from_slice(b"\\ufffd");
                            i += 6;
                            copied_to = i;
                        } else {
                            i += 6;
                        }
                    } else {
                        i += 2;
                    }
                }
                _ => i += 1,
            }
        } else if b == b'"' {
            in_string = true;
            i += 1;
        } else if b == b'-' || b.is_ascii_digit() {
            let start = i;
            while i < bytes.len()
                && matches!(bytes[i], b'0'..=b'9' | b'-' | b'+' | b'.' | b'e' | b'E')
            {
                i += 1;
            }
            let token = &bytes[start..i];
            if !token.iter().any(|c| matches!(c, b'.' | b'e' | b'E')) {
                if integer_overflows_64_bits(token) {
                    return Err(JsonError::BigInteger);
                }
                if token == b"-0" {
                    // Python reads `-0` as the integer 0. `serde_json` reads it as -0.0.
                    let buf = out.get_or_insert_with(Vec::new);
                    buf.extend_from_slice(&bytes[copied_to..start]);
                    buf.push(b'0');
                    copied_to = i;
                }
            }
        } else {
            i += 1;
        }
    }
    match out {
        None => Ok(Cow::Borrowed(text)),
        Some(mut buf) => {
            buf.extend_from_slice(&bytes[copied_to..]);
            // Only ASCII escapes were replaced by ASCII, so the text is still UTF-8.
            String::from_utf8(buf)
                .map(Cow::Owned)
                .map_err(|_| JsonError::Encoding)
        }
    }
}

/// The value of the four hex digits at `at`, or `None` when they are not four hex digits.
fn hex4(bytes: &[u8], at: usize) -> Option<u32> {
    let digits = bytes.get(at..at + 4)?;
    digits.iter().try_fold(0u32, |acc, &d| {
        char::from(d).to_digit(16).map(|v| acc * 16 + v)
    })
}

/// Does the integer literal `token` (`-?[0-9]+`, maybe with a stray sign) not fit `i64` or `u64`?
fn integer_overflows_64_bits(token: &[u8]) -> bool {
    let (negative, digits) = match token.split_first() {
        Some((b'-', rest)) => (true, rest),
        _ => (false, token),
    };
    if digits.is_empty() || !digits.iter().all(u8::is_ascii_digit) {
        return false;
    }
    let trimmed = {
        let first = digits
            .iter()
            .position(|&d| d != b'0')
            .unwrap_or(digits.len());
        &digits[first..]
    };
    if trimmed.is_empty() {
        return false;
    }
    if trimmed.len() > 20 {
        return true;
    }
    let Ok(text) = std::str::from_utf8(trimmed) else {
        return false;
    };
    let Ok(magnitude) = text.parse::<u128>() else {
        return true;
    };
    if negative {
        magnitude > 1u128 << 63
    } else {
        magnitude > u128::from(u64::MAX)
    }
}

// ------------------------------------------------------------------------------------ loading

/// Read untrusted JSON bytes: `loads_bounded` of the Python server.
pub fn loads_bounded(bytes: &[u8]) -> Result<Value, JsonError> {
    let text = decode_json_bytes(bytes)?;
    parse_text(&text)
}

/// Read untrusted JSON text, such as the JSON string inside a form field.
pub fn loads_bounded_str(text: &str) -> Result<Value, JsonError> {
    if text.starts_with('\u{feff}') {
        return Err(JsonError::Bom);
    }
    parse_text(text)
}

fn parse_text(text: &str) -> Result<Value, JsonError> {
    let cleaned = scrub_lone_surrogates_in_json_text(text)?;
    let value: Value = serde_json::from_str(&cleaned).map_err(|e| {
        let reason = e.to_string();
        // serde_json gives up at 128 levels with a message of its own. Python reports a document
        // that its parser cannot follow as nested too deep, so this reader does the same.
        if reason.starts_with("recursion limit exceeded") {
            JsonError::TooDeep
        } else {
            JsonError::Syntax(reason)
        }
    })?;
    if json_nesting_exceeds(&value, MAX_JSON_NESTING) {
        return Err(JsonError::TooDeep);
    }
    Ok(value)
}

/// Does `value` nest more than `limit` containers? A scalar is 0 levels, `[]` is 1.
///
/// The walk keeps an explicit stack of iterators, so its memory follows the depth and not the
/// width, and it stops at the first excess.
pub fn json_nesting_exceeds(value: &Value, limit: usize) -> bool {
    enum Walk<'a> {
        Items(std::slice::Iter<'a, Value>),
        Fields(serde_json::map::Values<'a>),
    }
    fn walk(value: &Value) -> Option<Walk<'_>> {
        match value {
            Value::Array(items) => Some(Walk::Items(items.iter())),
            Value::Object(map) => Some(Walk::Fields(map.values())),
            _ => None,
        }
    }
    let Some(first) = walk(value) else {
        return false;
    };
    if limit < 1 {
        return true;
    }
    let mut stack = vec![first];
    while let Some(top) = stack.last_mut() {
        let next = match top {
            Walk::Items(it) => it.next(),
            Walk::Fields(it) => it.next(),
        };
        match next {
            None => {
                stack.pop();
            }
            Some(child) => {
                if let Some(inner) = walk(child) {
                    if stack.len() >= limit {
                        return true;
                    }
                    stack.push(inner);
                }
            }
        }
    }
    false
}

// ------------------------------------------------------------------------------------ writing

/// A JSON value as Flask's `jsonify` writes it: keys sorted, no spaces, non-ASCII as `\uXXXX`,
/// and one line feed at the end.
pub fn flask_json(value: &Value) -> String {
    let mut out = String::new();
    write_value(&mut out, value);
    out.push('\n');
    out
}

fn write_value(out: &mut String, value: &Value) {
    match value {
        Value::Null => out.push_str("null"),
        Value::Bool(true) => out.push_str("true"),
        Value::Bool(false) => out.push_str("false"),
        Value::Number(n) => {
            if let Some(f) = n.as_f64().filter(|_| n.is_f64()) {
                out.push_str(&pycompat::float_repr(f));
            } else {
                out.push_str(&n.to_string());
            }
        }
        Value::String(s) => write_string(out, s),
        Value::Array(items) => {
            out.push('[');
            for (i, item) in items.iter().enumerate() {
                if i > 0 {
                    out.push(',');
                }
                write_value(out, item);
            }
            out.push(']');
        }
        Value::Object(map) => {
            out.push('{');
            let mut keys: Vec<&String> = map.keys().collect();
            keys.sort();
            for (i, key) in keys.into_iter().enumerate() {
                if i > 0 {
                    out.push(',');
                }
                write_string(out, key);
                out.push(':');
                if let Some(v) = map.get(key.as_str()) {
                    write_value(out, v);
                }
            }
            out.push('}');
        }
    }
}

fn write_string(out: &mut String, text: &str) {
    use std::fmt::Write as _;
    out.push('"');
    for c in text.chars() {
        match c {
            '"' => out.push_str("\\\""),
            '\\' => out.push_str("\\\\"),
            '\n' => out.push_str("\\n"),
            '\r' => out.push_str("\\r"),
            '\t' => out.push_str("\\t"),
            '\u{8}' => out.push_str("\\b"),
            '\u{c}' => out.push_str("\\f"),
            ' '..='~' => out.push(c),
            c => {
                let mut units = [0u16; 2];
                for unit in c.encode_utf16(&mut units) {
                    let _ = write!(out, "\\u{unit:04x}");
                }
            }
        }
    }
    out.push('"');
}

/// An object with the entries of `pairs`, in order. A small helper for error bodies.
pub fn object<const N: usize>(pairs: [(&str, Value); N]) -> Value {
    let mut map = Map::new();
    for (key, value) in pairs {
        map.insert(key.to_owned(), value);
    }
    Value::Object(map)
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn a_lone_escape_becomes_the_replacement_character() {
        let got = loads_bounded(br#"{"a\ud800b": "x\udc00y"}"#).expect("parses");
        assert_eq!(got, json!({"a\u{fffd}b": "x\u{fffd}y"}));
    }

    #[test]
    fn a_valid_pair_is_one_character() {
        let got = loads_bounded(br#""\ud83d\ude00""#).expect("parses");
        assert_eq!(got, json!("\u{1f600}"));
    }

    #[test]
    fn a_high_surrogate_before_another_escape_stays_lone() {
        let got = loads_bounded(br#""\ud800\u0041""#).expect("parses");
        assert_eq!(got, json!("\u{fffd}A"));
    }

    #[test]
    fn an_escaped_backslash_is_not_an_escape() {
        let got = loads_bounded(br#""\\ud800""#).expect("parses");
        assert_eq!(got, json!("\\ud800"));
    }

    #[test]
    fn keys_that_collide_after_cleaning_keep_the_first_place_and_the_last_value() {
        let got = loads_bounded(br#"{"\ud800": 1, "k": 2, "\ud801": 3}"#).expect("parses");
        let keys: Vec<&String> = got.as_object().expect("object").keys().collect();
        assert_eq!(keys, ["\u{fffd}", "k"]);
        assert_eq!(got["\u{fffd}"], json!(3));
    }

    #[test]
    fn nan_infinity_and_big_integers_are_refused() {
        for body in [
            &b"NaN"[..],
            b"[Infinity]",
            b"-Infinity",
            b"18446744073709551616",
            b"-9223372036854775809",
            b"[1, 123456789012345678901234567890]",
        ] {
            assert!(loads_bounded(body).is_err(), "{body:?}");
        }
        assert_eq!(
            loads_bounded(b"18446744073709551615").expect("u64"),
            json!(18_446_744_073_709_551_615u64)
        );
        assert_eq!(
            loads_bounded(b"-9223372036854775808").expect("i64"),
            json!(i64::MIN)
        );
    }

    #[test]
    fn nesting_up_to_the_limit_passes() {
        let ok = format!("{}{}", "[".repeat(32), "]".repeat(32));
        assert!(loads_bounded(ok.as_bytes()).is_ok());
        let deep = format!("{}{}", "[".repeat(33), "]".repeat(33));
        assert_eq!(loads_bounded(deep.as_bytes()), Err(JsonError::TooDeep));
    }

    #[test]
    fn a_document_deeper_than_the_parser_follows_is_too_deep_and_not_a_syntax_error() {
        // `tests/test_lone_surrogates_r845.py::TestLoadsBounded`: Python turns the
        // `RecursionError` of its own parser into the same refusal.
        for depth in [129, 200, 3_000_000] {
            let deep = format!("{}{}", "[".repeat(depth), "]".repeat(depth));
            assert_eq!(loads_bounded_str(&deep), Err(JsonError::TooDeep), "{depth}");
        }
        assert!(matches!(
            loads_bounded_str("[1, 2"),
            Err(JsonError::Syntax(_))
        ));
    }

    #[test]
    fn utf8_surrogate_bytes_are_cleaned_and_other_bad_bytes_are_refused() {
        let got = loads_bounded(b"\"a\xed\xa0\x80b\"").expect("parses");
        assert_eq!(got, json!("a\u{fffd}b"));
        assert_eq!(loads_bounded(b"\"\xff\""), Err(JsonError::Encoding));
    }

    #[test]
    fn a_bom_and_utf16_bodies_are_read_as_json_loads_reads_them() {
        assert_eq!(loads_bounded(b"\xef\xbb\xbf[1]").expect("sig"), json!([1]));
        let utf16le: Vec<u8> = "[1]".encode_utf16().flat_map(u16::to_le_bytes).collect();
        assert_eq!(loads_bounded(&utf16le).expect("utf-16-le"), json!([1]));
        assert_eq!(loads_bounded_str("\u{feff}[1]"), Err(JsonError::Bom));
    }

    #[test]
    fn flask_json_sorts_keys_and_escapes_non_ascii() {
        let value = json!({"b": 1, "a": ["é", "\u{1f600}", 1.5, null]});
        assert_eq!(
            flask_json(&value),
            "{\"a\":[\"\\u00e9\",\"\\ud83d\\ude00\",1.5,null],\"b\":1}\n"
        );
    }
}

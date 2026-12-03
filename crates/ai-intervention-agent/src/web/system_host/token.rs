//! The API token: how a new one is made, the stamp that goes with it, and its age.

use base64::Engine as _;
use base64::engine::general_purpose::URL_SAFE_NO_PAD;
use serde_json::{Map, Value};

use crate::clock::Clock;
use crate::tasks::pydatetime::PyDateTime;

/// The random bytes in a new token: `secrets.token_urlsafe(32)`.
pub const API_TOKEN_BYTES: usize = 32;

/// The system cannot give random bytes.
#[derive(Debug, Clone, Copy, PartialEq, Eq, thiserror::Error)]
#[error("the operating system random source failed")]
pub struct RandomError;

/// `secrets.token_urlsafe` of these bytes: URL-safe base64 without padding. 32 bytes give 43
/// characters of `A-Z a-z 0-9 - _`.
pub fn token_urlsafe(bytes: &[u8]) -> String {
    URL_SAFE_NO_PAD.encode(bytes)
}

/// `secrets.token_urlsafe(32)`.
pub fn new_api_token() -> Result<String, RandomError> {
    let mut bytes = [0_u8; API_TOKEN_BYTES];
    getrandom::fill(&mut bytes).map_err(|_| RandomError)?;
    Ok(token_urlsafe(&bytes))
}

/// `datetime.now(UTC).isoformat().replace("+00:00", "Z")`: the time of a rotation. The fraction
/// shows only when it is not zero.
pub fn rotated_at_now(clock: &dyn Clock) -> String {
    PyDateTime::now_utc(clock)
        .isoformat()
        .replace("+00:00", "Z")
}

/// `_compute_age_seconds_from_iso`: whole seconds from the time in `rotated_at` to `now`.
///
/// `None` when the value is no text, is empty, is no ISO 8601 time, has no time zone, or lies in
/// the future by a second or more. A time less than a second ahead rounds to an age of zero,
/// because Python cuts the seconds toward zero.
pub fn compute_age_seconds_from_iso(rotated_at: &Value, now: &PyDateTime) -> Option<i64> {
    let Value::String(text) = rotated_at else {
        return None;
    };
    if text.is_empty() {
        return None;
    }
    let rotated = PyDateTime::from_isoformat(&text.replace('Z', "+00:00")).ok()?;
    let age = now.seconds_since(&rotated)?.trunc() as i64;
    (age >= 0).then_some(age)
}

/// `_safe_token_age_seconds` on a `network_security` section that was read already: `None`
/// when there is no token of 16 characters or more.
pub fn safe_token_age_seconds(
    network_security: &Map<String, Value>,
    now: &PyDateTime,
) -> Option<i64> {
    let has_token = matches!(
        network_security.get("api_token"),
        Some(Value::String(token)) if token.chars().count() >= 16
    );
    if !has_token {
        return None;
    }
    compute_age_seconds_from_iso(
        network_security
            .get("api_token_rotated_at")
            .unwrap_or(&Value::String(String::new())),
        now,
    )
}

#[cfg(test)]
mod tests {
    use serde_json::json;

    use super::*;
    use crate::clock::ManualClock;

    fn at(text: &str) -> PyDateTime {
        PyDateTime::from_isoformat(text).expect("a valid time")
    }

    #[test]
    fn thirty_two_bytes_make_forty_three_characters_without_padding() {
        let token = token_urlsafe(&[0xfb; API_TOKEN_BYTES]);
        assert_eq!(token.len(), 43);
        assert!(!token.contains('='));
        assert!(
            token
                .chars()
                .all(|c| c.is_ascii_alphanumeric() || c == '-' || c == '_')
        );
        // The characters that standard base64 writes as `+` and `/`.
        assert_eq!(token_urlsafe(&[0xfb, 0xff, 0xbf]), "-_-_");
    }

    #[test]
    fn two_new_tokens_differ_and_have_the_shape() {
        let (first, second) = (
            new_api_token().expect("random"),
            new_api_token().expect("random"),
        );
        assert_ne!(first, second);
        for token in [first, second] {
            assert_eq!(token.len(), 43);
            assert!(
                token
                    .chars()
                    .all(|c| c.is_ascii_alphanumeric() || c == '-' || c == '_')
            );
        }
    }

    #[test]
    fn the_stamp_ends_in_z_and_shows_the_fraction_only_when_there_is_one() {
        let whole = ManualClock::new(1_700_000_000.0);
        assert_eq!(rotated_at_now(&whole), "2023-11-14T22:13:20Z");
        let fraction = ManualClock::new(1_700_000_000.25);
        assert_eq!(rotated_at_now(&fraction), "2023-11-14T22:13:20.250000Z");
    }

    #[test]
    fn the_age_cuts_toward_zero_and_refuses_the_future() {
        let now = at("2026-01-15T00:00:10.500000+00:00");
        let age = |value: Value| compute_age_seconds_from_iso(&value, &now);
        assert_eq!(age(json!("2026-01-15T00:00:00Z")), Some(10));
        assert_eq!(age(json!("2026-01-15T00:00:10.900000Z")), Some(0));
        assert_eq!(age(json!("2026-01-15T00:00:11.600000Z")), None);
        assert_eq!(age(json!("2026-01-15T01:00:00+01:00")), Some(10));
        // No time zone, no text, no time: no age.
        assert_eq!(age(json!("2026-01-15T00:00:00")), None);
        assert_eq!(age(json!("")), None);
        assert_eq!(age(json!(5)), None);
        assert_eq!(age(Value::Null), None);
        assert_eq!(age(json!("yesterday")), None);
    }

    #[test]
    fn a_token_that_is_too_short_has_no_age() {
        let now = at("2026-01-15T00:01:00+00:00");
        let section = |token: &str| -> Map<String, Value> {
            let mut map = Map::new();
            map.insert("api_token".to_owned(), json!(token));
            map.insert(
                "api_token_rotated_at".to_owned(),
                json!("2026-01-15T00:00:00Z"),
            );
            map
        };
        assert_eq!(
            safe_token_age_seconds(&section("0123456789abcdef"), &now),
            Some(60)
        );
        assert_eq!(
            safe_token_age_seconds(&section("0123456789abcde"), &now),
            None
        );
        assert_eq!(safe_token_age_seconds(&Map::new(), &now), None);
    }
}

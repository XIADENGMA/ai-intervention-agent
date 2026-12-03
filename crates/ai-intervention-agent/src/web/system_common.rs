//! What the `/api/system/*` routes share: who may see the details of this computer, the age of
//! the API token, and the facts about the process that health and metrics report.
//!
//! Port of the helpers at the top and in the middle of `web_ui_routes/system.py`. The two halves
//! of that file (observability and host actions) both need the first two groups, so they live
//! here and not in a route module.

use crate::clock::Clock;
use crate::process_meta::{self, BuildInfo};
use crate::tasks::pydatetime::PyDateTime;

use super::auth::{MIN_TOKEN_LENGTH, extract_presented_token, token_matches};
use super::environ::{RequestFacts, RequestView};
use super::guard::configured_api_token;
use super::state::AppState;

/// The version that the process reports, and the one of `Cargo.toml`.
const VERSION: &str = env!("CARGO_PKG_VERSION");

/// `_resolve_loopback_ips`. It is a list of names and not the test of the access list: an
/// address such as `127.0.0.2` is loopback to the access list and is not in this list.
const LOOPBACK_NAMES: [&str; 4] = ["127.0.0.1", "::1", "localhost", "::ffff:127.0.0.1"];

/// `_is_loopback_request`: the visitor is on this computer. A visitor that a proxy on this
/// computer did not name is not.
pub fn is_loopback_request(facts: &RequestFacts) -> bool {
    !facts.visitor_is_hidden && LOOPBACK_NAMES.contains(&facts.client_ip.as_str())
}

/// `_is_api_token_authorized`: the request shows the configured API token, in `Authorization:
/// Bearer` or in `X-API-Token`. A token that is not set, or is shorter than 16 characters,
/// authorizes nobody.
pub fn is_api_token_authorized(state: &AppState, view: &RequestView) -> bool {
    let presented =
        extract_presented_token(view.header("authorization"), view.header("x-api-token"));
    token_matches(&configured_api_token(state), &presented)
}

/// `_is_authorized`: this computer, or a request with the API token. The token adds to this
/// computer and does not replace it, so a wrong token from this computer still passes.
pub fn is_authorized(state: &AppState, facts: &RequestFacts) -> bool {
    is_loopback_request(facts) || is_api_token_authorized(state, &facts.view)
}

/// `round(value, digits)` of Python: the exact binary value, rounded half to even to a decimal
/// with `digits` places, and then the double that is nearest to that decimal.
///
/// `format!("{:.3}")` is not the same: it decides a tie on the shortest decimal text. The value
/// `0.0005` is a little above the tie and rounds up in both, but `0.125` is exactly a tie, and
/// Python gives `0.12` for two digits. The scaled value is a whole number divided by a power
/// of two, so the rounding is done on whole numbers. The last step matters for values near
/// `1e15`, where the double has fewer places than the decimal: dividing two doubles rounds a
/// second time, and the text of the decimal does not. The sign and the zero of a small negative
/// value stay, as in Python (`round(-0.0004, 3)` is `-0.0`).
pub fn round_digits(value: f64, digits: u32) -> f64 {
    if !value.is_finite() || value == 0.0 {
        return value;
    }
    round_magnitude(value.abs(), digits).copysign(value)
}

fn round_magnitude(value: f64, digits: u32) -> f64 {
    let bits = value.to_bits();
    let biased = i32::try_from((bits >> 52) & 0x7ff).unwrap_or(0);
    let fraction = bits & ((1u64 << 52) - 1);
    let (mantissa, exponent) = if biased == 0 {
        (fraction, -1074)
    } else {
        (fraction | (1u64 << 52), biased - 1075)
    };
    if exponent >= 0 {
        return value;
    }
    let scale = 10u128.pow(digits);
    let scaled = u128::from(mantissa) * scale;
    let shift = exponent.unsigned_abs();
    let rounded = if shift >= 128 {
        0
    } else {
        let quotient = scaled >> shift;
        let remainder = scaled & ((1u128 << shift) - 1);
        let half = 1u128 << (shift - 1);
        match remainder.cmp(&half) {
            std::cmp::Ordering::Less => quotient,
            std::cmp::Ordering::Greater => quotient + 1,
            std::cmp::Ordering::Equal => quotient + (quotient & 1),
        }
    };
    let places = digits as usize;
    let whole = rounded / scale;
    let text = if places == 0 {
        whole.to_string()
    } else {
        format!("{whole}.{:0places$}", rounded % scale)
    };
    // The text is a plain decimal, so the parse cannot fail. The value is the fallback.
    text.parse().unwrap_or(value)
}

/// `_safe_uptime_seconds`: the seconds since the process started, to three decimals. `now` is the
/// wall time of the state's clock and `started` the wall time of the start.
pub fn uptime_seconds(now: f64, started: f64) -> f64 {
    round_digits(now - started, 3)
}

/// `_compute_age_seconds_from_iso`: the whole seconds from an ISO 8601 stamp to now.
///
/// `None` for an empty text, a text that `datetime.fromisoformat` refuses (after every `Z` was
/// turned into `+00:00`), a stamp with no UTC offset, which Python cannot subtract from an aware
/// time, and a stamp in the future. A stamp less than one second ahead counts as age zero,
/// because Python cuts the difference toward zero.
pub fn compute_age_seconds_from_iso(rotated_at: &str, clock: &dyn Clock) -> Option<i64> {
    if rotated_at.is_empty() {
        return None;
    }
    let rotated = PyDateTime::from_isoformat(&rotated_at.replace('Z', "+00:00")).ok()?;
    let seconds = PyDateTime::now_utc(clock).seconds_since(&rotated)?;
    // `int()` cuts toward zero, and a float that is out of range cannot come from a stamp.
    let age = seconds as i64;
    (age >= 0).then_some(age)
}

/// `_safe_token_age_seconds`: the age of the API token in whole seconds, from
/// `network_security.api_token_rotated_at`. `None` when no token is set, or when the stamp gives
/// no age. It is the `age_seconds` of `GET /api/system/api-token-info` too.
pub fn safe_token_age_seconds(state: &AppState) -> Option<i64> {
    let config = state.config.snapshot();
    let security = &config.network_security;
    if security.api_token.chars().count() < MIN_TOKEN_LENGTH {
        return None;
    }
    compute_age_seconds_from_iso(&security.api_token_rotated_at, state.clock.as_ref())
}

/// `_safe_project_version`.
pub fn project_version() -> Option<String> {
    (!VERSION.is_empty()).then(|| VERSION.to_owned())
}

/// `_safe_build_info`.
pub fn build_info() -> BuildInfo {
    process_meta::resolve_build_info()
}

/// `_safe_config_file_path`: where the configuration is read from, or `None` when the state holds
/// a configuration that has no file.
pub fn config_file_path(state: &AppState) -> Option<String> {
    state
        .config
        .path()
        .map(|path| path.to_string_lossy().into_owned())
        .filter(|path| !path.is_empty())
}

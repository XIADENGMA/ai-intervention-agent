//! `GET /api/time`: the wall clock and the monotonic clock of the server, in milliseconds.
//!
//! The page lines its countdowns up with the server by these two numbers, so that a clock that
//! runs fast or slow in the browser does not shift them.

use axum::Router;
use axum::extract::State;
use axum::http::StatusCode;
use axum::response::Response;
use serde_json::json;

use super::get;
use crate::web::errors;
use crate::web::limiter::Policy;
use crate::web::state::AppState;

pub fn routes() -> Router<AppState> {
    Router::new().route("/api/time", get(server_time, Policy::Default))
}

/// `get_server_clock`: `int(seconds * 1000)` for each reading. The product is a float that is cut
/// toward zero, so 1.001 seconds give 1000 milliseconds, as in Python.
///
/// The monotonic reading counts from the start of the process. Python counts from an instant that
/// the operating system picks, usually the boot. The page only compares two readings of it.
pub fn server_clock(unix_seconds: f64, monotonic_seconds: f64) -> (i64, i64) {
    (
        (unix_seconds * 1000.0) as i64,
        (monotonic_seconds * 1000.0) as i64,
    )
}

async fn server_time(State(state): State<AppState>) -> Response {
    let (time_ms, monotonic_ms) =
        server_clock(state.clock.unix_seconds(), state.clock.monotonic_seconds());
    errors::json(
        StatusCode::OK,
        &json!({ "time_ms": time_ms, "monotonic_ms": monotonic_ms }),
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_product_is_cut_toward_zero_like_int_of_a_float() {
        let cases: [(f64, f64, (i64, i64)); 5] = [
            (1.001, 0.0, (1000, 0)),
            (1.7e9, 12.3456, (1_700_000_000_000, 12345)),
            (1_700_000_000.123_9, 0.9999, (1_700_000_000_123, 999)),
            (0.0, 0.0005, (0, 0)),
            (2.675, 4.35, (2675, 4350)),
        ];
        for (unix, monotonic, want) in cases {
            assert_eq!(server_clock(unix, monotonic), want, "{unix} {monotonic}");
        }
    }
}

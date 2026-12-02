//! The time at the start of a log line: `2026-12-02 10:15:30,123`.

use chrono::{DateTime, Datelike, FixedOffset, Local, NaiveDateTime, Timelike, Utc};

/// The zone a log line shows its time in.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Zone {
    /// The zone of the machine, which is what Python's `datetime.now()` and `time.localtime()`
    /// use.
    Local,
    /// A fixed offset east of UTC, in seconds. Tests use it so that they do not depend on the
    /// machine.
    Fixed(i32),
}

/// `YYYY-MM-DD HH:MM:SS,mmm` for a Unix time in seconds. The milliseconds are cut, not rounded,
/// as in loguru's `SSS` and in the standard library's `asctime`.
pub fn format_timestamp(unix_seconds: f64, zone: Zone) -> String {
    let utc = DateTime::<Utc>::from_timestamp_micros(unix_micros(unix_seconds))
        .unwrap_or(DateTime::UNIX_EPOCH);
    let local: NaiveDateTime = match zone {
        Zone::Local => utc.with_timezone(&Local).naive_local(),
        Zone::Fixed(seconds) => match FixedOffset::east_opt(seconds) {
            Some(offset) => utc.with_timezone(&offset).naive_local(),
            None => utc.naive_utc(),
        },
    };
    format!(
        "{:04}-{:02}-{:02} {:02}:{:02}:{:02},{:03}",
        local.year(),
        local.month(),
        local.day(),
        local.hour(),
        local.minute(),
        local.second(),
        local.nanosecond() / 1_000_000,
    )
}

/// Whole microseconds since the epoch, the way CPython's `datetime.fromtimestamp` takes them
/// from a float: the fraction is rounded on its own. Rounding the whole product instead would
/// be off by a microsecond now and then, because a double has about a quarter of a microsecond
/// of resolution at today's time, and that shows when it moves a line across a millisecond.
/// CPython rounds a tie to the even microsecond. That cannot show in milliseconds, so this does
/// not copy it.
fn unix_micros(seconds: f64) -> i64 {
    let micros = (seconds.fract() * 1_000_000.0).round();
    (seconds.trunc() as i64)
        .saturating_mul(1_000_000)
        .saturating_add(micros as i64)
}

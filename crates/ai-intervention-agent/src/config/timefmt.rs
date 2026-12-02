//! Date and time text for file names and exports, from a second count of the injected clock.
//!
//! Python formatted these with the local time zone. The Rust code has no time zone database,
//! so the text is UTC.

/// The UTC date and time of a count of seconds since 1970-01-01: year, month, day, hour,
/// minute, second.
fn civil(unix_seconds: f64) -> (i64, i64, i64, i64, i64, i64) {
    let total = unix_seconds.floor() as i64;
    let days = total.div_euclid(86_400);
    let rest = total.rem_euclid(86_400);
    // Days to a calendar date, for the proleptic Gregorian calendar (H. Hinnant).
    let shifted = days + 719_468;
    let era = shifted.div_euclid(146_097);
    let day_of_era = shifted.rem_euclid(146_097);
    let year_of_era =
        (day_of_era - day_of_era / 1460 + day_of_era / 36_524 - day_of_era / 146_096) / 365;
    let day_of_year = day_of_era - (365 * year_of_era + year_of_era / 4 - year_of_era / 100);
    let month_index = (5 * day_of_year + 2) / 153;
    let day = day_of_year - (153 * month_index + 2) / 5 + 1;
    let month = if month_index < 10 {
        month_index + 3
    } else {
        month_index - 9
    };
    let year = year_of_era + era * 400 + i64::from(month <= 2);
    (year, month, day, rest / 3600, rest % 3600 / 60, rest % 60)
}

/// `YYYYMMDDTHHMMSS`, the stamp in the name of a retired left-over config file, which is
/// `<name>.migrated-<stamp>`.
pub fn compact_utc(unix_seconds: f64) -> String {
    let (year, month, day, hour, minute, second) = civil(unix_seconds);
    format!("{year:04}{month:02}{day:02}T{hour:02}{minute:02}{second:02}")
}

/// `YYYY-MM-DD HH:MM:SS`, the `exported_at` of an export.
pub fn export_stamp(unix_seconds: f64) -> String {
    let (year, month, day, hour, minute, second) = civil(unix_seconds);
    format!("{year:04}-{month:02}-{day:02} {hour:02}:{minute:02}:{second:02}")
}

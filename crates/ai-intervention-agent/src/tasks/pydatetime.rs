//! Python's `datetime`, for the timestamps that the task queue stores and compares.
//!
//! A snapshot file holds `created_at` and `saved_at` as `datetime.isoformat()` text. Restore
//! reads them with `datetime.fromisoformat()`, which accepts many more forms than it writes.
//! This module copies the parser of CPython 3.13 (`Modules/_datetimemodule.c`), the writer, the
//! rounding of `datetime.fromtimestamp()` and the exact `timedelta.total_seconds()`. Only fixed
//! UTC offsets exist here, because `fromisoformat` builds no other kind.

use std::fmt;

use crate::clock::Clock;

const MICROS_PER_SECOND: i64 = 1_000_000;
const MICROS_PER_DAY: i64 = 86_400 * MICROS_PER_SECOND;
/// The proleptic Gregorian ordinal of 1970-01-01, where 0001-01-01 is day 1.
const EPOCH_ORDINAL: i64 = 719_163;
const MIN_YEAR: i32 = 1;
const MAX_YEAR: i32 = 9999;

/// A Python `datetime` with microsecond resolution, naive or with a fixed UTC offset.
///
/// Equality compares the fields, not the instant: two aware values at one instant with
/// different offsets are unequal. Use [`PyDateTime::utc_micros`] to compare instants.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct PyDateTime {
    year: i32,
    month: u8,
    day: u8,
    hour: u8,
    minute: u8,
    second: u8,
    microsecond: u32,
    offset_micros: Option<i64>,
}

/// `datetime.fromisoformat` refused the text.
#[derive(Debug, Clone, Copy, PartialEq, Eq, thiserror::Error)]
#[error("Invalid isoformat string")]
pub struct IsoFormatError;

/// `datetime.fromtimestamp` refused the number: it is not finite or lies outside years 1 to 9999.
#[derive(Debug, Clone, Copy, PartialEq, Eq, thiserror::Error)]
#[error("timestamp out of range for datetime")]
pub struct TimestampError;

impl PyDateTime {
    /// Checks the fields as the `datetime` constructor does. `date` is year, month and day.
    /// `time` is hour, minute, second and microsecond. `offset_micros` must lie strictly between
    /// minus and plus 24 hours, as `timezone()` demands.
    pub fn new(
        (year, month, day): (i32, u32, u32),
        (hour, minute, second, microsecond): (u32, u32, u32, u32),
        offset_micros: Option<i64>,
    ) -> Option<Self> {
        if !(MIN_YEAR..=MAX_YEAR).contains(&year)
            || !(1..=12).contains(&month)
            || day < 1
            || day > days_in_month(year, month)
            || hour > 23
            || minute > 59
            || second > 59
            || microsecond > 999_999
        {
            return None;
        }
        if offset_micros.is_some_and(|offset| offset.abs() >= MICROS_PER_DAY) {
            return None;
        }
        Some(Self {
            year,
            month: month as u8,
            day: day as u8,
            hour: hour as u8,
            minute: minute as u8,
            second: second as u8,
            microsecond,
            offset_micros,
        })
    }

    /// `datetime.now(UTC)` for a clock that a test can move. The clock read goes through
    /// [`PyDateTime::from_unix_seconds_utc`], so it rounds as `fromtimestamp` does.
    pub fn now_utc(clock: &dyn Clock) -> Self {
        Self::from_unix_seconds_utc(clock.unix_seconds()).unwrap_or(Self::UNIX_EPOCH)
    }

    /// 1970-01-01T00:00:00+00:00.
    pub const UNIX_EPOCH: Self = Self {
        year: 1970,
        month: 1,
        day: 1,
        hour: 0,
        minute: 0,
        second: 0,
        microsecond: 0,
        offset_micros: Some(0),
    };

    /// `datetime.fromtimestamp(seconds, UTC)`. The fraction rounds half to even at the
    /// microsecond, as `_PyTime_ObjectToTimeval` does.
    pub fn from_unix_seconds_utc(seconds: f64) -> Result<Self, TimestampError> {
        if seconds.is_nan() {
            return Err(TimestampError);
        }
        let mut whole = seconds.trunc();
        let mut micros = round_half_even((seconds - whole) * 1e6);
        if micros >= 1e6 {
            micros -= 1e6;
            whole += 1.0;
        } else if micros < 0.0 {
            micros += 1e6;
            whole -= 1.0;
        }
        // `-(i64::MIN as f64)` is 2^63. A plain `<= i64::MAX as f64` would let 2^63 through.
        if !(i64::MIN as f64 <= whole && whole < -(i64::MIN as f64)) {
            return Err(TimestampError);
        }
        let whole = whole as i64;
        let days = whole.div_euclid(86_400);
        let time_of_day = whole.rem_euclid(86_400);
        let (year, month, day) = civil_from_days(days);
        let year = i32::try_from(year).map_err(|_| TimestampError)?;
        Self::new(
            (year, month, day),
            (
                (time_of_day / 3600) as u32,
                (time_of_day % 3600 / 60) as u32,
                (time_of_day % 60) as u32,
                micros as u32,
            ),
            Some(0),
        )
        .ok_or(TimestampError)
    }

    /// `datetime.fromisoformat(text)` as CPython 3.13 runs it.
    pub fn from_isoformat(text: &str) -> Result<Self, IsoFormatError> {
        // All valid ISO 8601 strings are at least seven characters long.
        if text.chars().count() < 7 {
            return Err(IsoFormatError);
        }
        let bytes = Bytes(text.as_bytes());
        let len = bytes.0.len();
        let separator = find_datetime_separator(&bytes);

        let (year, month, day) = parse_isoformat_date(&bytes, separator as usize)?;
        let mut time = TimeParts::default();
        let mut offset_micros = None;
        if (len as isize) > separator {
            let mut p = separator as usize;
            p += match bytes.at(p) {
                lead if lead & 0x80 == 0 => 1,
                lead => match lead & 0xf0 {
                    0xe0 => 3,
                    0xf0 => 4,
                    _ => 2,
                },
            };
            let remaining = len.saturating_sub(p);
            (time, offset_micros) = parse_isoformat_time(&bytes, p, remaining)?;
        }
        Self::new(
            (year, month as u32, day as u32),
            (
                time.hour as u32,
                time.minute as u32,
                time.second as u32,
                time.micro as u32,
            ),
            offset_micros,
        )
        .ok_or(IsoFormatError)
    }

    /// `datetime.isoformat()`: microseconds only when they are not zero, the offset only when
    /// the value is aware.
    pub fn isoformat(&self) -> String {
        let mut text = format!(
            "{:04}-{:02}-{:02}T{:02}:{:02}:{:02}",
            self.year, self.month, self.day, self.hour, self.minute, self.second
        );
        if self.microsecond != 0 {
            text.push_str(&format!(".{:06}", self.microsecond));
        }
        if let Some(offset) = self.offset_micros {
            let sign = if offset < 0 { '-' } else { '+' };
            let offset = offset.unsigned_abs();
            let micros = offset % MICROS_PER_SECOND as u64;
            let seconds_total = offset / MICROS_PER_SECOND as u64;
            let (hours, minutes, seconds) = (
                seconds_total / 3600,
                seconds_total % 3600 / 60,
                seconds_total % 60,
            );
            text.push_str(&format!("{sign}{hours:02}:{minutes:02}"));
            if micros != 0 {
                text.push_str(&format!(":{seconds:02}.{micros:06}"));
            } else if seconds != 0 {
                text.push_str(&format!(":{seconds:02}"));
            }
        }
        text
    }

    /// The same moment as aware UTC. A naive value is read as UTC, as `_as_utc` does in
    /// `task_queue.py`. An aware value keeps its offset.
    pub fn as_utc(self) -> Self {
        match self.offset_micros {
            Some(_) => self,
            None => Self {
                offset_micros: Some(0),
                ..self
            },
        }
    }

    pub fn is_aware(&self) -> bool {
        self.offset_micros.is_some()
    }

    /// Microseconds from 1970-01-01T00:00:00Z. `None` for a naive value, which names no instant.
    pub fn utc_micros(&self) -> Option<i64> {
        self.offset_micros.map(|offset| self.wall_micros() - offset)
    }

    /// `datetime.timestamp()` of an aware value. `None` for a naive one, which Python would read
    /// as local time.
    pub fn timestamp(&self) -> Option<f64> {
        self.utc_micros().map(micros_to_seconds)
    }

    /// `(self - earlier).total_seconds()`. `None` when one value is naive and the other aware,
    /// where Python raises `TypeError`.
    pub fn seconds_since(&self, earlier: &Self) -> Option<f64> {
        let micros = match (self.utc_micros(), earlier.utc_micros()) {
            (Some(later), Some(earlier)) => later - earlier,
            (None, None) => self.wall_micros() - earlier.wall_micros(),
            _ => return None,
        };
        Some(micros_to_seconds(micros))
    }

    /// The value as `strftime("%Y%m%dT%H%M%SZ")` writes it. It is meant for UTC values.
    pub fn compact_stamp(&self) -> String {
        format!(
            "{:04}{:02}{:02}T{:02}{:02}{:02}Z",
            self.year, self.month, self.day, self.hour, self.minute, self.second
        )
    }

    pub fn year(&self) -> i32 {
        self.year
    }

    pub fn month(&self) -> u32 {
        u32::from(self.month)
    }

    pub fn day(&self) -> u32 {
        u32::from(self.day)
    }

    pub fn hour(&self) -> u32 {
        u32::from(self.hour)
    }

    pub fn minute(&self) -> u32 {
        u32::from(self.minute)
    }

    pub fn second(&self) -> u32 {
        u32::from(self.second)
    }

    pub fn microsecond(&self) -> u32 {
        self.microsecond
    }

    /// The UTC offset in microseconds, or `None` for a naive value.
    pub fn utc_offset_micros(&self) -> Option<i64> {
        self.offset_micros
    }

    fn wall_micros(&self) -> i64 {
        let days = days_from_civil(
            i64::from(self.year),
            u32::from(self.month),
            u32::from(self.day),
        );
        let seconds =
            i64::from(self.hour) * 3600 + i64::from(self.minute) * 60 + i64::from(self.second);
        days * MICROS_PER_DAY + seconds * MICROS_PER_SECOND + i64::from(self.microsecond)
    }
}

impl fmt::Display for PyDateTime {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(&self.isoformat())
    }
}

/// `timedelta.total_seconds()` for a count of microseconds. Python divides two integers, which
/// rounds once and correctly. Parsing the decimal text rounds once and correctly too.
/// Dividing two floats would round twice for counts above 2^53 (dates after 2255).
pub fn micros_to_seconds(micros: i64) -> f64 {
    let sign = if micros < 0 { "-" } else { "" };
    let magnitude = micros.unsigned_abs();
    let text = format!(
        "{sign}{}.{:06}",
        magnitude / MICROS_PER_SECOND as u64,
        magnitude % MICROS_PER_SECOND as u64
    );
    text.parse().unwrap_or(f64::NAN)
}

fn round_half_even(value: f64) -> f64 {
    let rounded = value.round();
    if (value - rounded).abs() == 0.5 {
        2.0 * (value / 2.0).round()
    } else {
        rounded
    }
}

fn is_leap(year: i32) -> bool {
    year % 4 == 0 && (year % 100 != 0 || year % 400 == 0)
}

fn days_in_month(year: i32, month: u32) -> u32 {
    match month {
        2 if is_leap(year) => 29,
        2 => 28,
        4 | 6 | 9 | 11 => 30,
        _ => 31,
    }
}

/// Days from 1970-01-01 to the given proleptic Gregorian date (Hinnant's algorithm).
fn days_from_civil(year: i64, month: u32, day: u32) -> i64 {
    let year = if month <= 2 { year - 1 } else { year };
    let era = year.div_euclid(400);
    let year_of_era = year.rem_euclid(400);
    let shifted_month = i64::from((month + 9) % 12);
    let day_of_year = (153 * shifted_month + 2) / 5 + i64::from(day) - 1;
    let day_of_era = year_of_era * 365 + year_of_era / 4 - year_of_era / 100 + day_of_year;
    era * 146_097 + day_of_era - 719_468
}

/// The inverse of [`days_from_civil`].
fn civil_from_days(days: i64) -> (i64, u32, u32) {
    let shifted = days + 719_468;
    let era = shifted.div_euclid(146_097);
    let day_of_era = shifted.rem_euclid(146_097);
    let year_of_era =
        (day_of_era - day_of_era / 1460 + day_of_era / 36_524 - day_of_era / 146_096) / 365;
    let day_of_year = day_of_era - (365 * year_of_era + year_of_era / 4 - year_of_era / 100);
    let shifted_month = (5 * day_of_year + 2) / 153;
    let day = (day_of_year - (153 * shifted_month + 2) / 5 + 1) as u32;
    let month = if shifted_month < 10 {
        shifted_month + 3
    } else {
        shifted_month - 9
    } as u32;
    let year = year_of_era + era * 400 + i64::from(month <= 2);
    (year, month, day)
}

fn ordinal(year: i32, month: u32, day: u32) -> i64 {
    days_from_civil(i64::from(year), month, day) + EPOCH_ORDINAL
}

/// Monday is 0.
fn weekday(year: i32, month: u32, day: u32) -> i64 {
    (ordinal(year, month, day) + 6) % 7
}

fn iso_week1_monday(year: i32) -> i64 {
    let first_day = ordinal(year, 1, 1);
    let first_weekday = (first_day + 6) % 7;
    let monday = first_day - first_weekday;
    if first_weekday > 3 {
        monday + 7
    } else {
        monday
    }
}

/// `iso_to_ymd` of CPython: an ISO year, week and weekday to a calendar date.
fn iso_to_ymd(iso_year: i32, iso_week: i32, iso_day: i32) -> Option<(i32, i32, i32)> {
    if !(MIN_YEAR..=MAX_YEAR).contains(&iso_year) {
        return None;
    }
    if iso_week <= 0 || iso_week >= 53 {
        let mut out_of_range = true;
        if iso_week == 53 {
            let first_weekday = weekday(iso_year, 1, 1);
            if first_weekday == 3 || (first_weekday == 2 && is_leap(iso_year)) {
                out_of_range = false;
            }
        }
        if out_of_range {
            return None;
        }
    }
    if iso_day <= 0 || iso_day >= 8 {
        return None;
    }
    let offset = i64::from(iso_week - 1) * 7 + i64::from(iso_day) - 1;
    let (year, month, day) = civil_from_days(iso_week1_monday(iso_year) + offset - EPOCH_ORDINAL);
    Some((i32::try_from(year).ok()?, month as i32, day as i32))
}

/// The UTF-8 bytes of the text. A read past the end gives NUL, like the terminator that the C
/// code relies on.
struct Bytes<'a>(&'a [u8]);

impl Bytes<'_> {
    fn at(&self, index: usize) -> u8 {
        self.0.get(index).copied().unwrap_or(0)
    }
}

#[derive(Debug, Default, Clone, Copy)]
struct TimeParts {
    hour: i32,
    minute: i32,
    second: i32,
    micro: i32,
}

fn is_digit(byte: u8) -> bool {
    byte.is_ascii_digit()
}

fn parse_digits(bytes: &Bytes<'_>, mut pos: usize, count: usize, out: &mut i32) -> Option<usize> {
    for _ in 0..count {
        let byte = bytes.at(pos);
        pos += 1;
        if !is_digit(byte) {
            return None;
        }
        *out = *out * 10 + i32::from(byte - b'0');
    }
    Some(pos)
}

/// Where the date ends and the one-character separator starts. A negative result means the text
/// cannot be a date.
fn find_datetime_separator(bytes: &Bytes<'_>) -> isize {
    let len = bytes.0.len();
    if len == 7 {
        return 7;
    }
    if bytes.at(4) == b'-' {
        if bytes.at(5) == b'W' {
            if len < 8 {
                return -1;
            }
            if len > 8 && bytes.at(8) == b'-' {
                if len == 9 {
                    return -1;
                }
                if len > 10 && is_digit(bytes.at(10)) {
                    return 8;
                }
                return 10;
            }
            return 8;
        }
        return 10;
    }
    if bytes.at(4) == b'W' {
        let mut index = 7;
        while index < len && is_digit(bytes.at(index)) {
            index += 1;
        }
        if index < 9 {
            return index as isize;
        }
        return if index % 2 == 0 { 7 } else { 8 };
    }
    8
}

fn parse_isoformat_date(
    bytes: &Bytes<'_>,
    date_len: usize,
) -> Result<(i32, i32, i32), IsoFormatError> {
    let (mut year, mut month, mut day) = (0, 0, 0);
    let mut p = parse_digits(bytes, 0, 4, &mut year).ok_or(IsoFormatError)?;
    let uses_separator = bytes.at(p) == b'-';
    if uses_separator {
        p += 1;
    }
    if bytes.at(p) == b'W' {
        p += 1;
        let (mut week, mut weekday) = (0, 0);
        p = parse_digits(bytes, p, 2, &mut week).ok_or(IsoFormatError)?;
        if p < date_len {
            if uses_separator {
                let separator = bytes.at(p);
                p += 1;
                if separator != b'-' {
                    return Err(IsoFormatError);
                }
            }
            parse_digits(bytes, p, 1, &mut weekday).ok_or(IsoFormatError)?;
        } else {
            weekday = 1;
        }
        return iso_to_ymd(year, week, weekday).ok_or(IsoFormatError);
    }
    p = parse_digits(bytes, p, 2, &mut month).ok_or(IsoFormatError)?;
    if uses_separator {
        let separator = bytes.at(p);
        p += 1;
        if separator != b'-' {
            return Err(IsoFormatError);
        }
    }
    parse_digits(bytes, p, 2, &mut day).ok_or(IsoFormatError)?;
    Ok((year, month, day))
}

/// Parses `HH[:?MM[:?SS[{.,}fff[fff]]]]` between `start` and `end`. The result is negative for
/// a failure, 1 when the text stops at a character other than the terminator, else 0. The
/// caller decides what a 1 means.
fn parse_hh_mm_ss_ff(bytes: &Bytes<'_>, start: usize, end: usize, parts: &mut TimeParts) -> i32 {
    *parts = TimeParts::default();
    let mut p = start;
    let mut has_separator = true;
    let mut index = 0;
    while index < 3 {
        let slot = match index {
            0 => &mut parts.hour,
            1 => &mut parts.minute,
            _ => &mut parts.second,
        };
        match parse_digits(bytes, p, 2, slot) {
            Some(next) => p = next,
            None => return -3,
        }
        let c = bytes.at(p);
        p += 1;
        if index == 0 {
            has_separator = c == b':';
        }
        if c == b'.' || c == b',' {
            if p >= end {
                return -3;
            }
            break;
        } else if p >= end {
            return i32::from(c != 0);
        } else if has_separator && c == b':' {
            index += 1;
            continue;
        } else if !has_separator {
            p -= 1;
        } else {
            return -4;
        }
        index += 1;
    }

    let remaining = end.saturating_sub(p);
    let to_parse = remaining.min(6);
    let mut micro = 0;
    match parse_digits(bytes, p, to_parse, &mut micro) {
        Some(next) => p = next,
        None => return -3,
    }
    const CORRECTION: [i32; 5] = [100_000, 10_000, 1_000, 100, 10];
    if (1..6).contains(&to_parse) {
        micro *= CORRECTION[to_parse - 1];
    }
    parts.micro = micro;
    while is_digit(bytes.at(p)) {
        p += 1;
    }
    i32::from(bytes.at(p) != 0)
}

/// The time and the UTC offset that follow the separator. The offset is `None` for a naive
/// text.
fn parse_isoformat_time(
    bytes: &Bytes<'_>,
    start: usize,
    len: usize,
) -> Result<(TimeParts, Option<i64>), IsoFormatError> {
    let end = start + len;
    let mut tz_pos = start;
    loop {
        if matches!(bytes.at(tz_pos), b'Z' | b'+' | b'-') {
            break;
        }
        tz_pos += 1;
        if tz_pos >= end {
            break;
        }
    }

    let mut parts = TimeParts::default();
    let status = parse_hh_mm_ss_ff(bytes, start, tz_pos, &mut parts);
    if status < 0 {
        return Err(IsoFormatError);
    }
    if tz_pos == end {
        return if status == 1 {
            Err(IsoFormatError)
        } else {
            Ok((parts, None))
        };
    }
    if bytes.at(tz_pos) == b'Z' {
        return if bytes.at(tz_pos + 1) != 0 {
            Err(IsoFormatError)
        } else {
            Ok((parts, Some(0)))
        };
    }

    let sign: i64 = if bytes.at(tz_pos) == b'-' { -1 } else { 1 };
    let mut zone = TimeParts::default();
    if parse_hh_mm_ss_ff(bytes, tz_pos + 1, end, &mut zone) != 0 {
        return Err(IsoFormatError);
    }
    let seconds =
        i64::from(zone.hour) * 3600 + i64::from(zone.minute) * 60 + i64::from(zone.second);
    let offset = sign * (seconds * MICROS_PER_SECOND + i64::from(zone.micro));
    Ok((parts, Some(offset)))
}

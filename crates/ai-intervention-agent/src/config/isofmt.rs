//! Whether Python's `datetime.fromisoformat(text)` accepts a text.
//!
//! The setting `api_token_rotated_at` is kept as written, and only its validity counts. The
//! rules are those of the C module of CPython 3.13: a date as `YYYY-MM-DD`, `YYYYMMDD` or an
//! ISO week, any one character as the separator, a time as `HH[:MM[:SS[.ffffff]]]` with or
//! without colons, and a time zone as `Z` or a signed offset of less than 24 hours. The code
//! reads bytes, as the C code does, and a byte past the end reads as NUL.

const MAX_ORDINAL: i64 = 3_652_059;

struct Bytes<'a>(&'a [u8]);

impl Bytes<'_> {
    fn at(&self, index: usize) -> u8 {
        self.0.get(index).copied().unwrap_or(0)
    }
}

/// `parse_digits`: exactly `count` ASCII digits from `at`. Returns the value and the next index.
fn digits(text: &Bytes<'_>, at: usize, count: usize) -> Option<(i64, usize)> {
    let mut value = 0_i64;
    for offset in 0..count {
        let byte = text.at(at + offset);
        if !byte.is_ascii_digit() {
            return None;
        }
        value = value * 10 + i64::from(byte - b'0');
    }
    Some((value, at + count))
}

fn is_leap(year: i64) -> bool {
    year % 4 == 0 && (year % 100 != 0 || year % 400 == 0)
}

fn days_in_month(year: i64, month: i64) -> i64 {
    match month {
        2 if is_leap(year) => 29,
        2 => 28,
        4 | 6 | 9 | 11 => 30,
        _ => 31,
    }
}

fn days_before_year(year: i64) -> i64 {
    let y = year - 1;
    y * 365 + y / 4 - y / 100 + y / 400
}

fn days_before_month(year: i64, month: i64) -> i64 {
    (1..month).map(|m| days_in_month(year, m)).sum()
}

/// The day number of a date, with 0001-01-01 as day 1.
fn ordinal(year: i64, month: i64, day: i64) -> i64 {
    days_before_year(year) + days_before_month(year, month) + day
}

/// The Monday that starts ISO week 1 of `year`, as a day number.
fn iso_week1_monday(year: i64) -> i64 {
    let first_day = ordinal(year, 1, 1);
    let first_weekday = (first_day + 6) % 7;
    let monday = first_day - first_weekday;
    if first_weekday > 3 {
        monday + 7
    } else {
        monday
    }
}

/// The date of an ISO year, week and weekday, as a day number, or `None` when it does not
/// exist.
fn iso_to_ordinal(year: i64, week: i64, day: i64) -> Option<i64> {
    if !(1..=9999).contains(&year) {
        return None;
    }
    if !(1..=52).contains(&week) {
        let long_year = {
            let first_weekday = (ordinal(year, 1, 1) + 6) % 7;
            first_weekday == 3 || (first_weekday == 2 && is_leap(year))
        };
        if week != 53 || !long_year {
            return None;
        }
    }
    if !(1..=7).contains(&day) {
        return None;
    }
    Some(iso_week1_monday(year) + (week - 1) * 7 + day - 1)
}

/// Where the date ends and the separator is. `None` is an invalid string.
fn separator_location(text: &Bytes<'_>, len: usize) -> Option<usize> {
    if len == 7 {
        return Some(7);
    }
    if text.at(4) == b'-' {
        if text.at(5) == b'W' {
            if len < 8 {
                return None;
            }
            if len > 8 && text.at(8) == b'-' {
                if len == 9 {
                    return None;
                }
                if len > 10 && text.at(10).is_ascii_digit() {
                    return Some(8);
                }
                return Some(10);
            }
            return Some(8);
        }
        return Some(10);
    }
    if text.at(4) == b'W' {
        let mut index = 7;
        while index < len && text.at(index).is_ascii_digit() {
            index += 1;
        }
        if index < 9 {
            return Some(index);
        }
        return Some(if index % 2 == 0 { 7 } else { 8 });
    }
    Some(8)
}

/// The date part, which ends at `len`. Returns year, month and day when they are valid.
fn parse_date(text: &Bytes<'_>, len: usize) -> Option<(i64, i64, i64)> {
    let (year, mut at) = digits(text, 0, 4)?;
    let uses_separator = text.at(at) == b'-';
    if uses_separator {
        at += 1;
    }
    if text.at(at) == b'W' {
        let (week, next) = digits(text, at + 1, 2)?;
        let mut next = next;
        let day = if next < len {
            if uses_separator {
                let separator = text.at(next);
                next += 1;
                if separator != b'-' {
                    return None;
                }
            }
            digits(text, next, 1)?.0
        } else {
            1
        };
        let ord = iso_to_ordinal(year, week, day)?;
        return (ord <= MAX_ORDINAL).then_some((year, 1, 1));
    }
    let (month, next) = digits(text, at, 2)?;
    let mut next = next;
    if uses_separator {
        let separator = text.at(next);
        next += 1;
        if separator != b'-' {
            return None;
        }
    }
    let (day, _) = digits(text, next, 2)?;
    ((1..=9999).contains(&year)
        && (1..=12).contains(&month)
        && day >= 1
        && day <= days_in_month(year, month))
    .then_some((year, month, day))
}

/// `parse_hh_mm_ss_ff` on `text[from..to]`. Returns the fields and whether more text follows
/// (1) or not (0), or `None` for a malformed time.
fn parse_hh_mm_ss_ff(text: &Bytes<'_>, from: usize, to: usize) -> Option<([i64; 3], i64, bool)> {
    let mut fields = [0_i64; 3];
    let mut at = from;
    let mut has_separator = true;
    for (index, field) in fields.iter_mut().enumerate() {
        let (value, next) = digits(text, at, 2)?;
        *field = value;
        at = next;
        let c = text.at(at);
        at += 1;
        if index == 0 {
            has_separator = c == b':';
        }
        if at >= to {
            // A fraction mark with no digit after it is an error, with a time zone or not.
            if c == b'.' || c == b',' {
                return None;
            }
            return Some((fields, 0, c != 0));
        } else if has_separator && c == b':' {
            continue;
        } else if c == b'.' || c == b',' {
            break;
        } else if !has_separator {
            at -= 1;
        } else {
            return None;
        }
    }
    // The loop ends here after a fraction mark, or after three fields. In the second case the
    // C code reads the fraction from whatever follows the seconds, and so does this code.
    let remains = to.saturating_sub(at);
    let to_parse = remains.min(6);
    let (mut micro, mut end) = digits(text, at, to_parse)?;
    if (1..6).contains(&to_parse) {
        const CORRECTION: [i64; 5] = [100_000, 10_000, 1000, 100, 10];
        micro *= CORRECTION[to_parse - 1];
    }
    while text.at(end).is_ascii_digit() {
        end += 1;
    }
    Some((fields, micro, text.at(end) != 0))
}

/// Parse the time and the time zone after the separator. `Some(true)` means a time zone was
/// given. The time of day is checked against the limits of `datetime`.
fn parse_time(text: &Bytes<'_>, start: usize, len: usize) -> Option<bool> {
    let end = len;
    let mut zone = start;
    loop {
        let byte = text.at(zone);
        if byte == b'Z' || byte == b'+' || byte == b'-' {
            break;
        }
        zone += 1;
        if zone >= end {
            break;
        }
    }
    let (fields, _micro, more) = parse_hh_mm_ss_ff(text, start, zone)?;
    if fields[0] > 23 || fields[1] > 59 || fields[2] > 59 {
        return None;
    }
    if zone == end {
        return if more { None } else { Some(false) };
    }
    if text.at(zone) == b'Z' {
        return if text.at(zone + 1) != 0 {
            None
        } else {
            Some(true)
        };
    }
    let sign: i64 = if text.at(zone) == b'-' { -1 } else { 1 };
    let (offset, micro, more) = parse_hh_mm_ss_ff(text, zone + 1, end)?;
    if more {
        return None;
    }
    let seconds = sign * (offset[0] * 3600 + offset[1] * 60 + offset[2]);
    let micros = sign * micro;
    let total = seconds * 1_000_000 + micros;
    let day = 86_400_000_000_i64;
    (total > -day && total < day).then_some(true)
}

/// `datetime.fromisoformat(text)` succeeds.
pub fn fromisoformat_is_valid(text: &str) -> bool {
    let bytes = Bytes(text.as_bytes());
    let len = text.len();
    if len < 7 {
        return false;
    }
    let Some(split) = separator_location(&bytes, len) else {
        return false;
    };
    if parse_date(&bytes, split).is_none() {
        return false;
    }
    if len <= split {
        return true;
    }
    let mut at = split;
    let first = bytes.at(at);
    at += if first & 0x80 == 0 {
        1
    } else {
        match first & 0xf0 {
            0xe0 => 3,
            0xf0 => 4,
            _ => 2,
        }
    };
    if at > len {
        return false;
    }
    parse_time(&bytes, at, len).is_some()
}

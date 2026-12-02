//! The HTTP rules behind `flask.send_file`: dates, entity tags, byte ranges and the conditional
//! request checks.
//!
//! This is a port of the parts of Werkzeug 3.2 (`werkzeug.http`, `werkzeug.sansio.http`,
//! `werkzeug.datastructures`) and of CPython's `email.utils` that the static routes reach. It copies
//! the odd cases too: a date with a two-digit year, an `If-Match: *` that always fails, a `Range`
//! header that is present but empty. Header values arrive as text where each byte is one character,
//! which is how WSGI hands them to Python. [`latin1`] makes that text.
//!
//! Instants are whole seconds since the epoch in UTC. Python holds a time zone aware date. Only
//! comparisons and the `Last-Modified` text come out of it, so the integer is enough.

use unicode_normalization::UnicodeNormalization;

use crate::pycompat;

/// The text of a header value with one character per byte, as WSGI gives it to Python.
pub fn latin1(bytes: &[u8]) -> String {
    bytes.iter().map(|&b| char::from(b)).collect()
}

// ---------------------------------------------------------------------------------------------
// Dates
// ---------------------------------------------------------------------------------------------

const DAY_NAMES: [&str; 7] = ["Mon", "Tue", "Wed", "Thu", "Fri", "Sat", "Sun"];
const MONTH_NAMES: [&str; 12] = [
    "Jan", "Feb", "Mar", "Apr", "May", "Jun", "Jul", "Aug", "Sep", "Oct", "Nov", "Dec",
];

/// `email.utils.formatdate(seconds, usegmt=True)`: `Wed, 02 Dec 2026 03:09:43 GMT`.
pub fn format_date(epoch: i64) -> String {
    let days = epoch.div_euclid(86_400);
    let secs = epoch.rem_euclid(86_400);
    let (year, month, day) = civil_from_days(days);
    // 1970-01-01 was a Thursday, and Monday is 0.
    let weekday = (days + 3).rem_euclid(7) as usize;
    format!(
        "{}, {:02} {} {:04} {:02}:{:02}:{:02} GMT",
        DAY_NAMES[weekday],
        day,
        MONTH_NAMES[(month - 1) as usize],
        year,
        secs / 3600,
        secs % 3600 / 60,
        secs % 60
    )
}

/// The civil date of a day count since 1970-01-01 (proleptic Gregorian calendar).
fn civil_from_days(days: i64) -> (i64, u32, u32) {
    let z = days + 719_468;
    let era = z.div_euclid(146_097);
    let doe = z.rem_euclid(146_097);
    let yoe = (doe - doe / 1460 + doe / 36_524 - doe / 146_096) / 365;
    let year = yoe + era * 400;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let day = doy - (153 * mp + 2) / 5 + 1;
    let month = if mp < 10 { mp + 3 } else { mp - 9 };
    let year = if month <= 2 { year + 1 } else { year };
    (year, month as u32, day as u32)
}

/// The day count since 1970-01-01 of a civil date.
fn days_from_civil(year: i64, month: u32, day: u32) -> i64 {
    let year = if month <= 2 { year - 1 } else { year };
    let era = year.div_euclid(400);
    let yoe = year.rem_euclid(400);
    let mp = (i64::from(month) + 9) % 12;
    let doy = (153 * mp + 2) / 5 + i64::from(day) - 1;
    let doe = yoe * 365 + yoe / 4 - yoe / 100 + doy;
    era * 146_097 + doe - 719_468
}

fn days_in_month(year: i128, month: u32) -> u32 {
    match month {
        1 | 3 | 5 | 7 | 8 | 10 | 12 => 31,
        4 | 6 | 9 | 11 => 30,
        _ => {
            if year % 4 == 0 && (year % 100 != 0 || year % 400 == 0) {
                29
            } else {
                28
            }
        }
    }
}

/// `werkzeug.http.parse_date`: the instant a date header names, or `None`.
///
/// It accepts what `email.utils.parsedate_to_datetime` accepts. A date without a usable time zone
/// counts as UTC. A value that is no date, or names a day that does not exist, gives `None`.
pub fn parse_date(value: &str) -> Option<i64> {
    let parsed = parsedate_tz(value)?;
    let year = parsed.year;
    // `datetime.datetime(...)` refuses a year or time of day out of range.
    if !(1..=9999).contains(&year)
        || parsed.day < 1
        || parsed.day > i128::from(days_in_month(year, parsed.month))
        || !(0..=23).contains(&parsed.hour)
        || !(0..=59).contains(&parsed.minute)
        || !(0..=59).contains(&parsed.second)
    {
        return None;
    }
    // `datetime.timezone` refuses an offset of a day or more.
    let offset = parsed.offset.unwrap_or(0);
    if offset.abs() >= 86_400 {
        return None;
    }
    let days = days_from_civil(year as i64, parsed.month, parsed.day as u32);
    let seconds =
        i128::from(days) * 86_400 + parsed.hour * 3600 + parsed.minute * 60 + parsed.second
            - offset;
    i64::try_from(seconds).ok()
}

struct ParsedDate {
    year: i128,
    month: u32,
    day: i128,
    hour: i128,
    minute: i128,
    second: i128,
    /// Seconds east of UTC. `None` when the zone is unknown or written `-0000`.
    offset: Option<i128>,
}

const MONTH_WORDS: [&str; 24] = [
    "jan",
    "feb",
    "mar",
    "apr",
    "may",
    "jun",
    "jul",
    "aug",
    "sep",
    "oct",
    "nov",
    "dec",
    "january",
    "february",
    "march",
    "april",
    "may",
    "june",
    "july",
    "august",
    "september",
    "october",
    "november",
    "december",
];

fn time_zone_offset(name: &str) -> Option<i128> {
    Some(match name {
        "UT" | "UTC" | "GMT" | "Z" => 0,
        "AST" => -400,
        "ADT" => -300,
        "EST" => -500,
        "EDT" => -400,
        "CST" => -600,
        "CDT" => -500,
        "MST" => -700,
        "MDT" => -600,
        "PST" => -800,
        "PDT" => -700,
        _ => return None,
    })
}

/// `str.isdigit` for a character that came from one header byte. In that range only the digits
/// and the superscripts `²`, `³` and `¹` count.
fn is_digit(c: char) -> bool {
    c.is_ascii_digit() || matches!(c, '\u{b2}' | '\u{b3}' | '\u{b9}')
}

/// `int(text)` for a token without surrounding white space: an optional sign, then digits that may
/// have single underscores between them. A value too large for 128 bits is held at the limit. Such
/// a number is out of range for every use here either way.
fn python_int(text: &str) -> Option<i128> {
    let (negative, digits) = match text.strip_prefix('-') {
        Some(rest) => (true, rest),
        None => (false, text.strip_prefix('+').unwrap_or(text)),
    };
    if digits.is_empty()
        || digits.starts_with('_')
        || digits.ends_with('_')
        || digits.contains("__")
    {
        return None;
    }
    let mut value: i128 = 0;
    for c in digits.chars().filter(|&c| c != '_') {
        let digit = c.to_digit(10)?;
        value = value.saturating_mul(10).saturating_add(i128::from(digit));
    }
    Some(if negative { -value } else { value })
}

/// `email._parseaddr._parsedate_tz`, as CPython 3.13 has it.
fn parsedate_tz(text: &str) -> Option<ParsedDate> {
    if text.is_empty() {
        return None;
    }
    let mut data: Vec<String> = pycompat::split_whitespace(text)
        .map(str::to_owned)
        .collect();
    if data.is_empty() {
        return None;
    }
    // The space after the comma that follows the day name is optional.
    let first_lower = data[0].to_lowercase();
    if data[0].ends_with(',') || DAY_NAMES.iter().any(|d| d.to_lowercase() == first_lower) {
        data.remove(0);
    } else if let Some(i) = data[0].rfind(',') {
        data[0] = data[0][i + 1..].to_owned();
    }
    // RFC 850 date: `Sunday, 06-Nov-94 08:49:37 GMT`.
    if data.len() == 3 {
        let stuff: Vec<String> = data[0].split('-').map(str::to_owned).collect();
        if stuff.len() == 3 {
            let rest = data.split_off(1);
            data = stuff;
            data.extend(rest);
        }
    }
    if data.len() == 4 {
        let s = data[3].clone();
        let sign = s.find('+').or_else(|| s.find('-'));
        match sign {
            Some(i) if i > 0 => {
                data.truncate(3);
                data.push(s[..i].to_owned());
                data.push(s[i..].to_owned());
            }
            _ => data.push(String::new()),
        }
    }
    if data.len() < 5 {
        return None;
    }
    data.truncate(5);
    let mut fields = data.into_iter();
    let (mut dd, mm, mut yy, mut tm, mut tz) = (
        fields.next()?,
        fields.next()?,
        fields.next()?,
        fields.next()?,
        fields.next()?,
    );
    if dd.is_empty() || mm.is_empty() || yy.is_empty() {
        return None;
    }
    let mut mm = mm.to_lowercase();
    if !MONTH_WORDS.contains(&mm.as_str()) {
        let swapped = dd.to_lowercase();
        dd = mm;
        mm = swapped;
        if !MONTH_WORDS.contains(&mm.as_str()) {
            return None;
        }
    }
    let mut month = MONTH_WORDS.iter().position(|w| *w == mm)? as u32 + 1;
    if month > 12 {
        month -= 12;
    }
    if dd.ends_with(',') {
        dd.pop();
    }
    if yy.find(':').is_some_and(|i| i > 0) {
        std::mem::swap(&mut yy, &mut tm);
    }
    if yy.ends_with(',') {
        yy.pop();
        if yy.is_empty() {
            return None;
        }
    }
    if !yy.chars().next().is_some_and(is_digit) {
        std::mem::swap(&mut yy, &mut tz);
    }
    if tm.ends_with(',') {
        tm.pop();
    }
    let parts: Vec<&str> = tm.split(':').collect();
    let (hh, mi, ss): (&str, &str, &str) = match parts.as_slice() {
        [h, m] => (*h, *m, "0"),
        [h, m, s] => (*h, *m, *s),
        [single] if single.contains('.') => {
            let dotted: Vec<&str> = single.split('.').collect();
            match dotted.as_slice() {
                [h, m] => (*h, *m, "0"),
                [h, m, s] => (*h, *m, *s),
                _ => return None,
            }
        }
        _ => return None,
    };
    let mut year = python_int(&yy)?;
    let day = python_int(&dd)?;
    let hour = python_int(hh)?;
    let minute = python_int(mi)?;
    let second = python_int(ss)?;
    // A two-digit year: 69 to 99 is the 1900s, 0 to 68 the 2000s.
    if year < 100 {
        year += if year > 68 { 1900 } else { 2000 };
    }
    let tz = tz.to_uppercase();
    let mut offset = match time_zone_offset(&tz) {
        Some(known) => Some(known),
        None => {
            let numeric = python_int(&tz);
            if numeric == Some(0) && tz.starts_with('-') {
                None
            } else {
                numeric
            }
        }
    };
    // `-0500` is five hours and no minutes: seconds east of UTC.
    if let Some(value) = offset
        && value != 0
    {
        let sign = if value < 0 { -1 } else { 1 };
        let magnitude = value.abs();
        offset = Some(sign * ((magnitude / 100) * 3600 + (magnitude % 100) * 60));
    }
    Some(ParsedDate {
        year,
        month,
        day,
        hour,
        minute,
        second,
        offset,
    })
}

// ---------------------------------------------------------------------------------------------
// Entity tags
// ---------------------------------------------------------------------------------------------

/// `werkzeug.datastructures.ETags`. An empty quoted tag (`""`) is kept as `None`, because Werkzeug
/// keeps it as `None`, and it still makes the set non-empty.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct ETags {
    star: bool,
    strong: Vec<Option<String>>,
    weak: Vec<Option<String>>,
}

impl ETags {
    /// `bool(etags)`: whether the header named anything at all.
    pub fn is_set(&self) -> bool {
        self.star || !self.strong.is_empty() || !self.weak.is_empty()
    }

    /// Whether the header was `*`.
    pub fn star(&self) -> bool {
        self.star
    }

    /// The strong tags as a set: each once, in order, and an empty quoted tag last.
    pub fn strong(&self) -> Vec<Option<String>> {
        unique_sorted(&self.strong)
    }

    /// The weak tags as a set, in the same order.
    pub fn weak(&self) -> Vec<Option<String>> {
        unique_sorted(&self.weak)
    }

    pub fn is_weak(&self, etag: &str) -> bool {
        self.weak.iter().any(|t| t.as_deref() == Some(etag))
    }

    pub fn is_strong(&self, etag: &str) -> bool {
        self.strong.iter().any(|t| t.as_deref() == Some(etag))
    }

    /// `etags.contains(etag)`: a star matches, otherwise only strong tags do.
    pub fn contains(&self, etag: &str) -> bool {
        self.star || self.is_strong(etag)
    }

    pub fn contains_weak(&self, etag: &str) -> bool {
        self.is_weak(etag) || self.contains(etag)
    }
}

fn unique_sorted(tags: &[Option<String>]) -> Vec<Option<String>> {
    let mut out: Vec<Option<String>> = Vec::new();
    for tag in tags {
        if !out.contains(tag) {
            out.push(tag.clone());
        }
    }
    // `None` sorts after every text.
    out.sort_by(|a, b| match (a, b) {
        (Some(a), Some(b)) => a.cmp(b),
        (Some(_), None) => std::cmp::Ordering::Less,
        (None, Some(_)) => std::cmp::Ordering::Greater,
        (None, None) => std::cmp::Ordering::Equal,
    });
    out
}

/// `werkzeug.http.parse_etags`.
pub fn parse_etags(value: Option<&str>) -> ETags {
    let Some(value) = value.filter(|v| !v.is_empty()) else {
        return ETags::default();
    };
    if value == "*" {
        return ETags {
            star: true,
            ..ETags::default()
        };
    }
    let mut tags = ETags::default();
    let mut pos = 0;
    loop {
        match etag_at(value, pos) {
            None => {
                // Skip what is not a tag, up to the next comma.
                match value[pos..].find(',') {
                    Some(offset) => pos += offset + 1,
                    None => break,
                }
            }
            Some(found) => {
                pos = found.end;
                if found.weak {
                    tags.weak.push(found.tag);
                } else {
                    tags.strong.push(found.tag);
                }
            }
        }
    }
    tags
}

struct FoundTag {
    weak: bool,
    tag: Option<String>,
    end: usize,
}

/// The match of Werkzeug's `_etag_re` at `pos`: optional blanks, an optional `W/`, a quoted tag or a
/// run of characters that are none of quote, blank or comma, optional blanks, then a comma or the
/// end of the text.
fn etag_at(value: &str, pos: usize) -> Option<FoundTag> {
    let bytes = value.as_bytes();
    let blank = |b: u8| b == b' ' || b == b'\t';
    let mut start = pos;
    while start < bytes.len() && blank(bytes[start]) {
        start += 1;
    }
    // The regex tries the `W/` marker first and falls back to none.
    let marker =
        bytes.len() >= start + 2 && matches!(bytes[start], b'W' | b'w') && bytes[start + 1] == b'/';
    let attempts: &[bool] = if marker { &[true, false] } else { &[false] };
    for &weak in attempts {
        let body = if weak { start + 2 } else { start };
        let (tag, mut end) = if bytes.get(body) == Some(&b'"') {
            let Some(close) = value[body + 1..].find('"') else {
                continue;
            };
            let inner = &value[body + 1..body + 1 + close];
            (
                (!inner.is_empty()).then(|| inner.to_owned()),
                body + 1 + close + 1,
            )
        } else {
            let mut end = body;
            while end < bytes.len() && !matches!(bytes[end], b'"' | b' ' | b'\t' | b',') {
                end += 1;
            }
            if end == body {
                continue;
            }
            (Some(value[body..end].to_owned()), end)
        };
        while end < bytes.len() && blank(bytes[end]) {
            end += 1;
        }
        if end == bytes.len() {
            return Some(FoundTag { weak, tag, end });
        }
        if bytes[end] == b',' {
            return Some(FoundTag {
                weak,
                tag,
                end: end + 1,
            });
        }
    }
    None
}

/// `werkzeug.http.unquote_etag`: the tag without quotes and whether it was weak.
pub fn unquote_etag(etag: &str) -> Option<(String, bool)> {
    if etag.is_empty() {
        return None;
    }
    let weak = etag.starts_with("W/") || etag.starts_with("w/");
    let rest = if weak { &etag[2..] } else { etag };
    if rest.starts_with('"') && rest.ends_with('"') {
        // `etag[start + 1:-1]`: a lone quote leaves nothing.
        let inner = if rest.len() >= 2 {
            &rest[1..rest.len() - 1]
        } else {
            ""
        };
        return Some((inner.to_owned(), weak));
    }
    Some((rest.to_owned(), weak))
}

// ---------------------------------------------------------------------------------------------
// Ranges
// ---------------------------------------------------------------------------------------------

/// `werkzeug.datastructures.IfRange`: a date or an entity tag.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct IfRange {
    pub etag: Option<String>,
    pub date: Option<i64>,
}

/// `werkzeug.http.parse_if_range_header`.
pub fn parse_if_range(value: Option<&str>) -> IfRange {
    let Some(value) = value.filter(|v| !v.is_empty()) else {
        return IfRange::default();
    };
    if let Some(date) = parse_date(value) {
        return IfRange {
            etag: None,
            date: Some(date),
        };
    }
    IfRange {
        etag: unquote_etag(value).map(|(tag, _)| tag),
        date: None,
    }
}

/// `werkzeug.datastructures.Range`. The ranges are half open: `(begin, end)` with `end` one past
/// the last byte. `end` is `None` for "to the end", and `begin` is negative for "the last n bytes".
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Range {
    units: String,
    ranges: Vec<(i128, Option<i128>)>,
}

/// `werkzeug._internal._plain_int`: ASCII digits with an optional minus, blanks and tabs around.
fn plain_int(text: &str) -> Option<i128> {
    let text = text.trim_matches([' ', '\t']);
    let digits = text.strip_prefix('-').unwrap_or(text);
    if digits.is_empty() || !digits.bytes().all(|b| b.is_ascii_digit()) {
        return None;
    }
    python_int(text)
}

/// `werkzeug.http.parse_range_header`. `None` when the header is empty or malformed.
pub fn parse_range(value: &str) -> Option<Range> {
    if value.is_empty() || !value.contains('=') {
        return None;
    }
    let (units, spec) = value.split_once('=')?;
    let units = units.trim_matches([' ', '\t']).to_lowercase();
    let mut ranges = Vec::new();
    let mut last_end: i128 = 0;
    for item in spec.split(',') {
        let item = item.trim_matches([' ', '\t']);
        if !item.contains('-') {
            return None;
        }
        let (begin, end);
        if item.starts_with('-') {
            if last_end < 0 {
                return None;
            }
            begin = plain_int(item)?;
            // `-0` is not a suffix length.
            if begin == 0 {
                return None;
            }
            end = None;
            last_end = -1;
        } else {
            let (begin_text, end_text) = item.split_once('-')?;
            let end_text = end_text.trim_matches([' ', '\t']);
            begin = plain_int(begin_text)?;
            if begin < last_end || last_end < 0 {
                return None;
            }
            if end_text.is_empty() {
                end = None;
            } else {
                let stop = plain_int(end_text)?.saturating_add(1);
                if begin >= stop {
                    return None;
                }
                end = Some(stop);
            }
            last_end = end.unwrap_or(-1);
        }
        ranges.push((begin, end));
    }
    Some(Range { units, ranges })
}

impl Range {
    /// The lower-cased unit name, such as `bytes`.
    pub fn units(&self) -> &str {
        &self.units
    }

    /// The half open ranges as written in the header.
    pub fn ranges(&self) -> &[(i128, Option<i128>)] {
        &self.ranges
    }

    /// `Range.range_for_length`: the one satisfiable `(start, stop)` for a body of `length` bytes.
    pub fn for_length(&self, length: u64) -> Option<(u64, u64)> {
        if self.units != "bytes" || self.ranges.len() != 1 {
            return None;
        }
        let length = i128::from(length);
        let (mut start, end) = self.ranges[0];
        let end = match end {
            Some(end) => end,
            None => {
                if start < 0 {
                    start += length;
                }
                length
            }
        };
        if start >= end || !(0..length).contains(&start) {
            return None;
        }
        Some((
            u64::try_from(start).ok()?,
            u64::try_from(end.min(length)).ok()?,
        ))
    }
}

// ---------------------------------------------------------------------------------------------
// Conditional requests
// ---------------------------------------------------------------------------------------------

/// The request headers that decide a conditional answer. A header that is absent is `None`.
#[derive(Debug, Clone, Copy, Default)]
pub struct Conditions<'a> {
    pub range: Option<&'a str>,
    pub if_range: Option<&'a str>,
    pub if_modified_since: Option<&'a str>,
    pub if_none_match: Option<&'a str>,
    pub if_match: Option<&'a str>,
}

/// `werkzeug.sansio.http.is_resource_modified`. `etag` is the quoted tag of the response and
/// `last_modified` its instant. With `ignore_if_range` false the `If-Range` header counts, but only
/// when a `Range` header came along.
pub fn is_resource_modified(
    request: &Conditions<'_>,
    etag: Option<&str>,
    last_modified: Option<i64>,
    ignore_if_range: bool,
) -> bool {
    let mut unmodified = false;
    let if_range =
        (!ignore_if_range && request.range.is_some()).then(|| parse_if_range(request.if_range));
    let modified_since = match if_range.as_ref().and_then(|r| r.date) {
        Some(date) => Some(date),
        None => request.if_modified_since.and_then(parse_date),
    };
    if let (Some(since), Some(modified)) = (modified_since, last_modified)
        && modified <= since
    {
        unmodified = true;
    }
    if let Some(etag) = etag.filter(|e| !e.is_empty()) {
        let tag = unquote_etag(etag).map(|(tag, _)| tag);
        match if_range.as_ref().and_then(|r| r.etag.as_ref()) {
            Some(wanted) => unmodified = Some(wanted) == tag.as_ref(),
            None => {
                let tag = tag.unwrap_or_default();
                let none_match = parse_etags(request.if_none_match);
                if none_match.is_set() {
                    // The weak comparison, as RFC 7232 asks for If-None-Match.
                    unmodified = none_match.contains_weak(&tag);
                }
                let must_match = parse_etags(request.if_match);
                if must_match.is_set() {
                    // The strong comparison. A star is not a strong tag, so `If-Match: *` fails.
                    unmodified = !must_match.is_strong(&tag);
                }
            }
        }
    }
    !unmodified
}

// ---------------------------------------------------------------------------------------------
// Accept-Encoding
// ---------------------------------------------------------------------------------------------

/// `static._parse_accept_encoding`: the codings a client accepts, in lower case.
///
/// It does not rank by quality. A coding with `q=0` is left out and every other coding counts.
pub fn parse_accept_encoding(header: &str) -> std::collections::BTreeSet<String> {
    let mut accepted = std::collections::BTreeSet::new();
    for raw in header.split(',') {
        let token = pycompat::strip(raw);
        if token.is_empty() {
            continue;
        }
        let Some((name_part, params)) = token.split_once(';') else {
            accepted.insert(token.to_lowercase());
            continue;
        };
        let name = pycompat::strip(name_part).to_lowercase();
        let mut quality = 1.0;
        for param in params.split(';') {
            let lowered = pycompat::strip(param).to_lowercase();
            if let Some(number) = lowered.strip_prefix("q=") {
                quality = pycompat::float_from_str(number).unwrap_or(1.0);
                break;
            }
        }
        if quality > 0.0 {
            accepted.insert(name);
        }
    }
    accepted
}

// ---------------------------------------------------------------------------------------------
// Content-Disposition
// ---------------------------------------------------------------------------------------------

/// The characters of an HTTP token, which `werkzeug.http.quote_header_value` leaves unquoted.
fn is_token_char(c: char) -> bool {
    c.is_ascii_alphanumeric() || "!#$%&'*+-.^_`|~".contains(c)
}

/// `werkzeug.http.quote_header_value`.
pub fn quote_header_value(value: &str) -> String {
    if value.is_empty() {
        return "\"\"".to_owned();
    }
    if value.chars().all(is_token_char) {
        return value.to_owned();
    }
    let escaped = value.replace('\\', "\\\\").replace('"', "\\\"");
    format!("\"{escaped}\"")
}

/// `urllib.parse.quote(text, safe="!#$&+-.^_`|~")`.
fn percent_encode(text: &str) -> String {
    let mut out = String::with_capacity(text.len());
    for byte in text.bytes() {
        let c = char::from(byte);
        if byte.is_ascii_alphanumeric() || "_.-~!#$&+^`|".contains(c) {
            out.push(c);
        } else {
            out.push_str(&format!("%{byte:02X}"));
        }
    }
    out
}

/// The `Content-Disposition` value that `send_file` gives a file shown inline.
///
/// A name with characters beyond ASCII gets a plain fallback (decomposed, then stripped to ASCII)
/// and the RFC 5987 form with the real name.
pub fn content_disposition_inline(name: &str) -> String {
    if name.is_ascii() {
        return format!("inline; filename={}", quote_header_value(name));
    }
    let simple: String = name.nfkd().filter(char::is_ascii).collect();
    format!(
        "inline; filename={}; filename*=UTF-8''{}",
        quote_header_value(&simple),
        percent_encode(name)
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn dates_round_trip_through_the_text_form() {
        for epoch in [
            0,
            1,
            86_399,
            86_400,
            951_782_400,
            1_796_180_983,
            253_402_300_799,
        ] {
            let text = format_date(epoch);
            assert_eq!(parse_date(&text), Some(epoch), "{text}");
        }
        assert_eq!(format_date(0), "Thu, 01 Jan 1970 00:00:00 GMT");
        assert_eq!(format_date(1_796_180_983), "Wed, 02 Dec 2026 03:09:43 GMT");
        assert_eq!(format_date(951_782_400), "Tue, 29 Feb 2000 00:00:00 GMT");
    }

    #[test]
    fn the_three_http_date_forms_parse() {
        let expected = Some(784_111_777);
        assert_eq!(parse_date("Sun, 06 Nov 1994 08:49:37 GMT"), expected);
        assert_eq!(parse_date("Sunday, 06-Nov-94 08:49:37 GMT"), expected);
        assert_eq!(parse_date("Sun Nov  6 08:49:37 1994"), expected);
        assert_eq!(parse_date("06 Nov 1994 08:49:37 +0000"), expected);
        assert_eq!(parse_date("06 Nov 1994 10:49:37 +0200"), expected);
        assert_eq!(parse_date("06 Nov 1994 03:49:37 EST"), expected);
    }

    #[test]
    fn bad_dates_are_none() {
        for text in [
            "",
            "   ",
            "garbage",
            "Sun, 31 Feb 1994 08:49:37 GMT",
            "Sun, 06 Nov 1994 24:00:00 GMT",
            "Sun, 06 Nov 1994 08:49:60 GMT",
            "Sun, 06 Nov 1994 08:49:37 +2400",
            "Sun, 06 Nov 10000 08:49:37 GMT",
            "Sun, 06 Nov 1994",
            "\"etag\"",
        ] {
            assert_eq!(parse_date(text), None, "{text:?}");
        }
    }

    #[test]
    fn a_zone_of_minus_zero_is_utc_and_a_two_digit_year_is_widened() {
        assert_eq!(parse_date("06 Nov 94 08:49:37 -0000"), Some(784_111_777));
        assert_eq!(
            parse_date("06 Nov 68 00:00:00 GMT"),
            parse_date("06 Nov 2068 00:00:00 GMT")
        );
        assert_eq!(
            parse_date("06 Nov 69 00:00:00 GMT"),
            parse_date("06 Nov 1969 00:00:00 GMT")
        );
    }

    #[test]
    fn python_int_follows_int() {
        assert_eq!(python_int("12"), Some(12));
        assert_eq!(python_int("+12"), Some(12));
        assert_eq!(python_int("-12"), Some(-12));
        assert_eq!(python_int("1_2"), Some(12));
        assert_eq!(python_int("007"), Some(7));
        for bad in [
            "", "+", "-", "_1", "1_", "1__2", "1.0", "0x10", "1e3", "\u{b2}",
        ] {
            assert_eq!(python_int(bad), None, "{bad:?}");
        }
        assert_eq!(python_int("9".repeat(60).as_str()), Some(i128::MAX));
    }

    #[test]
    fn etag_lists_parse_like_werkzeug() {
        let tags = parse_etags(Some("\"a\", W/\"b\" ,c"));
        assert!(tags.is_strong("a") && tags.is_strong("c") && !tags.is_strong("b"));
        assert!(tags.is_weak("b"));
        assert!(tags.contains_weak("b") && !tags.contains("b"));
        assert!(!parse_etags(None).is_set());
        assert!(!parse_etags(Some("")).is_set());
        let star = parse_etags(Some("*"));
        assert!(star.is_set() && star.contains("anything") && !star.is_strong("anything"));
        // An empty quoted tag still counts as a tag.
        assert!(parse_etags(Some("\"\"")).is_set());
        // Garbage up to the next comma is skipped.
        assert!(parse_etags(Some("\"a\"x, \"b\"")).is_strong("b"));
        assert!(!parse_etags(Some("\"a\"x, \"b\"")).is_strong("a"));
        // A weak marker with nothing after it is a plain token.
        assert!(parse_etags(Some("W/")).is_strong("W/"));
    }

    #[test]
    fn etags_unquote() {
        assert_eq!(unquote_etag("\"x\""), Some(("x".into(), false)));
        assert_eq!(unquote_etag("W/\"x\""), Some(("x".into(), true)));
        assert_eq!(unquote_etag("w/\"x\""), Some(("x".into(), true)));
        assert_eq!(unquote_etag("bare"), Some(("bare".into(), false)));
        assert_eq!(unquote_etag("\""), Some((String::new(), false)));
        assert_eq!(unquote_etag(""), None);
    }

    #[test]
    fn ranges_parse_like_werkzeug() {
        let one = |text: &str, len: u64| parse_range(text).and_then(|r| r.for_length(len));
        assert_eq!(one("bytes=0-4", 10), Some((0, 5)));
        assert_eq!(one("bytes=5-", 10), Some((5, 10)));
        assert_eq!(one("bytes=-3", 10), Some((7, 10)));
        assert_eq!(one("bytes=-30", 10), None);
        assert_eq!(one("bytes=8-99", 10), Some((8, 10)));
        assert_eq!(one("bytes=10-12", 10), None);
        assert_eq!(one("Bytes = 1 - 2", 10), Some((1, 3)));
        assert_eq!(one("items=0-4", 10), None);
        assert_eq!(parse_range(""), None);
        assert_eq!(parse_range("bytes"), None);
        assert_eq!(parse_range("bytes=0-4,6-"), parse_range("bytes=0-4, 6-"));
        assert!(parse_range("bytes=0-4,6-8").is_some());
        assert_eq!(one("bytes=0-4,6-8", 10), None);
        assert_eq!(parse_range("bytes=5-3"), None);
        assert_eq!(parse_range("bytes=-0"), None);
        assert_eq!(parse_range("bytes=0-4,2-6"), None);
        assert_eq!(parse_range("bytes=-5,2-6"), None);
        assert_eq!(parse_range("bytes=a-b"), None);
        assert_eq!(parse_range("bytes=+1-2"), None);
        assert_eq!(parse_range("bytes=1_0-20"), None);
    }

    fn request<'a>(
        range: Option<&'a str>,
        if_range: Option<&'a str>,
        since: Option<&'a str>,
        none_match: Option<&'a str>,
        if_match: Option<&'a str>,
    ) -> Conditions<'a> {
        Conditions {
            range,
            if_range,
            if_modified_since: since,
            if_none_match: none_match,
            if_match,
        }
    }

    #[test]
    fn conditional_checks_follow_werkzeug() {
        let etag = Some("\"abc\"");
        let modified = Some(784_111_777);
        let none = Conditions::default();
        assert!(is_resource_modified(&none, etag, modified, true));
        let inm = request(None, None, None, Some("\"abc\""), None);
        assert!(!is_resource_modified(&inm, etag, modified, true));
        let weak = request(None, None, None, Some("W/\"abc\""), None);
        assert!(!is_resource_modified(&weak, etag, modified, true));
        let star = request(None, None, None, Some("*"), None);
        assert!(!is_resource_modified(&star, etag, modified, true));
        let other = request(None, None, None, Some("\"zzz\""), None);
        assert!(is_resource_modified(&other, etag, modified, true));
        let since = request(
            None,
            None,
            Some("Sun, 06 Nov 1994 08:49:37 GMT"),
            None,
            None,
        );
        assert!(!is_resource_modified(&since, etag, modified, true));
        let older = request(
            None,
            None,
            Some("Sun, 06 Nov 1994 08:49:36 GMT"),
            None,
            None,
        );
        assert!(is_resource_modified(&older, etag, modified, true));
        // If-Match: * is never a strong match.
        let if_match_star = request(None, None, None, None, Some("*"));
        assert!(!is_resource_modified(&if_match_star, etag, modified, true));
        let if_match_tag = request(None, None, None, None, Some("\"abc\""));
        assert!(is_resource_modified(&if_match_tag, etag, modified, true));
        // If-Range only counts with a Range header and with ignore_if_range off.
        let range_etag = request(Some("bytes=0-1"), Some("\"abc\""), None, None, None);
        assert!(!is_resource_modified(&range_etag, etag, modified, false));
        assert!(is_resource_modified(&range_etag, etag, modified, true));
        let range_other = request(Some("bytes=0-1"), Some("\"xyz\""), None, None, None);
        assert!(is_resource_modified(&range_other, etag, modified, false));
        let range_date = request(
            Some("bytes=0-1"),
            Some("Sun, 06 Nov 1994 08:49:37 GMT"),
            None,
            None,
            None,
        );
        assert!(!is_resource_modified(&range_date, etag, modified, false));
        let no_range = request(None, Some("\"xyz\""), None, None, None);
        assert!(is_resource_modified(&no_range, etag, modified, false));
    }

    #[test]
    fn accept_encoding_ignores_quality_ranking_but_not_zero() {
        let set = |text: &str| parse_accept_encoding(text).into_iter().collect::<Vec<_>>();
        assert_eq!(set("br, gzip"), ["br", "gzip"]);
        assert_eq!(set("gzip;q=0, br"), ["br"]);
        assert_eq!(set("GZIP;Q=0.5"), ["gzip"]);
        assert_eq!(set("*"), ["*"]);
        assert_eq!(set("identity"), ["identity"]);
        assert_eq!(set("gzip;q=abc"), ["gzip"]);
        assert_eq!(set("gzip;q=nan"), Vec::<String>::new());
        assert_eq!(set("gzip;level=1;q=0"), Vec::<String>::new());
        assert_eq!(set(" , ,br"), ["br"]);
        assert_eq!(set(""), Vec::<String>::new());
    }

    #[test]
    fn content_disposition_quotes_like_werkzeug() {
        assert_eq!(
            content_disposition_inline("main.css"),
            "inline; filename=main.css"
        );
        assert_eq!(
            content_disposition_inline("deng[噔].mp3"),
            "inline; filename=\"deng[].mp3\"; filename*=UTF-8''deng%5B%E5%99%94%5D.mp3"
        );
        assert_eq!(
            content_disposition_inline("é.txt"),
            "inline; filename=e.txt; filename*=UTF-8''%C3%A9.txt"
        );
        assert_eq!(
            content_disposition_inline("a b.txt"),
            "inline; filename=\"a b.txt\""
        );
        assert_eq!(
            content_disposition_inline("噔.txt"),
            "inline; filename=.txt; filename*=UTF-8''%E5%99%94.txt"
        );
    }
}

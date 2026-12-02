//! Cookies as Werkzeug reads and writes them.
//!
//! [`parse_cookie`] is `werkzeug.sansio.http.parse_cookie`: a `Cookie` header into name and
//! value pairs, in order. [`session_cookie_header`] is `dump_cookie` for the one cookie that the
//! Web UI sets.

/// `[ \t]`
fn is_blank(c: char) -> bool {
    c == ' ' || c == '\t'
}

fn skip_blanks(text: &str, mut at: usize) -> usize {
    while let Some(c) = text[at..].chars().next() {
        if !is_blank(c) {
            break;
        }
        at += c.len_utf8();
    }
    at
}

/// The end of the quoted value that starts at `at` (a `"`), if there is one. A backslash takes
/// the next character along, except a line feed.
fn quoted_value_end(text: &str, at: usize) -> Option<usize> {
    let mut chars = text[at + 1..].char_indices();
    while let Some((offset, c)) = chars.next() {
        match c {
            '"' => return Some(at + 1 + offset + 1),
            '\\' => match chars.next() {
                Some((_, next)) if next != '\n' => {}
                _ => return None,
            },
            _ => {}
        }
    }
    None
}

/// The end of a value of the token kind: anything but space, tab, a quote and a semicolon.
fn token_value_end(text: &str, at: usize) -> usize {
    let mut end = at;
    for c in text[at..].chars() {
        if is_blank(c) || c == '"' || c == ';' {
            break;
        }
        end += c.len_utf8();
    }
    end
}

/// What follows a pair: blanks, then a semicolon or the end of the text. The end of the match.
fn closing(text: &str, at: usize) -> Option<usize> {
    let at = skip_blanks(text, at);
    match text[at..].chars().next() {
        None => Some(at),
        Some(';') => Some(at + 1),
        Some(_) => None,
    }
}

/// One match of Werkzeug's `_cookie_re` at `start`: `(key, value, end)`.
fn match_pair(text: &str, start: usize) -> Option<(&str, Option<&str>, usize)> {
    let key_start = skip_blanks(text, start);
    let mut key_end = key_start;
    for c in text[key_start..].chars() {
        if is_blank(c) || matches!(c, '=' | '"' | ';') {
            break;
        }
        key_end += c.len_utf8();
    }
    if key_end == key_start {
        return None;
    }
    let key = &text[key_start..key_end];

    let after_key = skip_blanks(text, key_end);
    if text[after_key..].starts_with('=') {
        let value_start = skip_blanks(text, after_key + 1);
        if text[value_start..].starts_with('"')
            && let Some(value_end) = quoted_value_end(text, value_start)
            && let Some(end) = closing(text, value_end)
        {
            return Some((key, Some(&text[value_start..value_end]), end));
        }
        let value_end = token_value_end(text, value_start);
        if let Some(end) = closing(text, value_end) {
            return Some((key, Some(&text[value_start..value_end]), end));
        }
    }
    closing(text, key_end).map(|end| (key, None, end))
}

/// The bytes of a quoted value with its backslash escapes undone: `\ooo` (octal, first digit 0
/// to 3) is one byte, `\x` is `x`.
fn unslash(inner: &str) -> String {
    let bytes = inner.as_bytes();
    let mut out = Vec::with_capacity(bytes.len());
    let mut i = 0;
    while i < bytes.len() {
        if bytes[i] == b'\\' && i + 1 < bytes.len() && bytes[i + 1] != b'\n' {
            let octal = bytes.get(i + 1..i + 4).filter(|digits| {
                matches!(digits[0], b'0'..=b'3')
                    && digits[1..].iter().all(|d| matches!(d, b'0'..=b'7'))
            });
            if let Some(digits) = octal {
                let value = digits
                    .iter()
                    .fold(0u32, |acc, d| acc * 8 + u32::from(d - b'0'));
                // Three octal digits starting with 0 to 3 give at most 255.
                out.push(u8::try_from(value).unwrap_or(u8::MAX));
                i += 4;
            } else {
                out.push(bytes[i + 1]);
                i += 2;
            }
        } else {
            out.push(bytes[i]);
            i += 1;
        }
    }
    String::from_utf8_lossy(&out).into_owned()
}

/// `parse_cookie(header)`: the pairs of a `Cookie` header in order. A part that does not fit the
/// grammar is skipped up to the next semicolon.
pub fn parse_cookie(header: &str) -> Vec<(String, String)> {
    let mut out = Vec::new();
    let mut at = 0;
    if header.is_empty() {
        return out;
    }
    loop {
        match match_pair(header, at) {
            None => match header[at.min(header.len())..].find(';') {
                Some(offset) => at += offset + 1,
                None => break,
            },
            Some((key, value, end)) => {
                at = end;
                let value = value.unwrap_or("");
                let value = if value.len() >= 2 && value.starts_with('"') && value.ends_with('"') {
                    unslash(&value[1..value.len() - 1])
                } else {
                    value.to_owned()
                };
                out.push((key.to_owned(), value));
            }
        }
        // The regex matches the empty text at the end once, as `\Z`. Stop there.
        if at >= header.len() {
            break;
        }
    }
    out
}

/// The first value of the cookie `name`, as `request.cookies.get(name)` gives it.
pub fn cookie_value<'a>(cookies: &'a [(String, String)], name: &str) -> Option<&'a str> {
    cookies
        .iter()
        .find(|(key, _)| key == name)
        .map(|(_, value)| value.as_str())
}

const WEEKDAYS: [&str; 7] = ["Mon", "Tue", "Wed", "Thu", "Fri", "Sat", "Sun"];
const MONTHS: [&str; 12] = [
    "Jan", "Feb", "Mar", "Apr", "May", "Jun", "Jul", "Aug", "Sep", "Oct", "Nov", "Dec",
];

/// `http_date(timestamp)`: `Wed, 02 Dec 2026 12:34:56 GMT`.
pub fn http_date(unix_seconds: f64) -> String {
    // Whole seconds, the way `datetime.fromtimestamp` shows them.
    let seconds = unix_seconds.floor() as i64;
    let days = seconds.div_euclid(86_400);
    let rest = seconds.rem_euclid(86_400);
    // Civil date from days since 1970-01-01 (Howard Hinnant's algorithm).
    let shifted = days + 719_468;
    let era = shifted.div_euclid(146_097);
    let day_of_era = shifted.rem_euclid(146_097);
    let year_of_era =
        (day_of_era - day_of_era / 1_460 + day_of_era / 36_524 - day_of_era / 146_096) / 365;
    let day_of_year = day_of_era - (365 * year_of_era + year_of_era / 4 - year_of_era / 100);
    let month_index = (5 * day_of_year + 2) / 153;
    let day = day_of_year - (153 * month_index + 2) / 5 + 1;
    let month = if month_index < 10 {
        month_index + 3
    } else {
        month_index - 9
    };
    let year = year_of_era + era * 400 + i64::from(month <= 2);
    // 1970-01-01 was a Thursday. `WEEKDAYS` starts on Monday.
    let weekday = usize::try_from((days + 3).rem_euclid(7)).unwrap_or(0);
    format!(
        "{}, {:02} {} {:04} {:02}:{:02}:{:02} GMT",
        WEEKDAYS[weekday],
        day,
        MONTHS[usize::try_from(month - 1).unwrap_or(0)],
        year,
        rest / 3_600,
        rest % 3_600 / 60,
        rest % 60,
    )
}

/// The `Set-Cookie` value that `dump_cookie(name, value, max_age=..., httponly=True,
/// samesite="Lax", secure=..., path="/")` gives for a value that needs no quoting.
pub fn session_cookie_header(
    name: &str,
    value: &str,
    max_age_seconds: u64,
    secure: bool,
    now_unix_seconds: f64,
) -> String {
    let mut parts = vec![
        format!("{name}={value}"),
        format!(
            "Expires={}",
            http_date(now_unix_seconds + max_age_seconds as f64)
        ),
        format!("Max-Age={max_age_seconds}"),
    ];
    if secure {
        parts.push("Secure".to_owned());
    }
    parts.push("HttpOnly".to_owned());
    parts.push("Path=/".to_owned());
    parts.push("SameSite=Lax".to_owned());
    parts.join("; ")
}

#[cfg(test)]
mod tests {
    use super::*;

    fn pairs(header: &str) -> Vec<(&'static str, &'static str)> {
        // Leak for brevity in tests: the strings live as long as the test run.
        parse_cookie(header)
            .into_iter()
            .map(|(k, v)| {
                (
                    &*Box::leak(k.into_boxed_str()),
                    &*Box::leak(v.into_boxed_str()),
                )
            })
            .collect()
    }

    #[test]
    fn pairs_are_split_at_semicolons() {
        assert_eq!(pairs("a=1; b=2"), [("a", "1"), ("b", "2")]);
        assert_eq!(pairs("  a = 1 ;b=2;"), [("a", "1"), ("b", "2")]);
        assert_eq!(pairs("a"), [("a", "")]);
        assert_eq!(pairs("a=; b"), [("a", ""), ("b", "")]);
    }

    #[test]
    fn a_bad_part_is_skipped() {
        assert_eq!(pairs("=x; b=2"), [("b", "2")]);
        assert_eq!(pairs("a=\"x; b=2"), [("b", "2")]);
        assert_eq!(pairs("a=1 2; b=2"), [("b", "2")]);
    }

    #[test]
    fn a_quoted_value_loses_its_escapes() {
        assert_eq!(pairs(r#"a="x y"; b=2"#), [("a", "x y"), ("b", "2")]);
        assert_eq!(pairs(r#"a="\"q\"""#), [("a", "\"q\"")]);
        assert_eq!(pairs(r#"a="\101""#), [("a", "A")]);
    }

    #[test]
    fn dates_are_written_in_the_http_form() {
        assert_eq!(http_date(0.0), "Thu, 01 Jan 1970 00:00:00 GMT");
        assert_eq!(http_date(1_785_000_000.9), "Sat, 25 Jul 2026 17:20:00 GMT");
        assert_eq!(http_date(951_782_400.0), "Tue, 29 Feb 2000 00:00:00 GMT");
    }

    #[test]
    fn the_session_cookie_has_the_attributes_of_dump_cookie() {
        let header = session_cookie_header("aiia_session_8081", "abc", 2_592_000, true, 0.0);
        assert_eq!(
            header,
            "aiia_session_8081=abc; Expires=Sat, 31 Jan 1970 00:00:00 GMT; Max-Age=2592000; \
             Secure; HttpOnly; Path=/; SameSite=Lax"
        );
        assert!(!session_cookie_header("n", "v", 1, false, 0.0).contains("Secure"));
    }
}

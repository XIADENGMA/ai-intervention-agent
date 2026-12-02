//! The `Accept` header as Werkzeug reads it.
//!
//! The error handlers answer JSON to a client that asks for it. They ask Werkzeug for the
//! best media type of the `Accept` header (`request.accept_mimetypes.best`) and look for `json` in
//! it. This module ports that reading: `parse_list_header`, `parse_options_header` and the
//! ordering of `MIMEAccept`.
//!
//! One thing is left out: the RFC 2231 forms of a parameter (`name*=utf-8''text`, `name*0=...`).
//! They are read as plain parameters, which only matters for a client that sends them inside an
//! `Accept` header.

use crate::pycompat;

/// `[ \t]`, what Werkzeug strips around list items and parameters.
fn strip_blanks(text: &str) -> &str {
    text.trim_matches([' ', '\t'])
}

/// `unquote_header_value`: the text between double quotes without backslash escapes.
fn unquote_header_value(value: &str) -> String {
    if value.len() >= 2 && value.starts_with('"') && value.ends_with('"') {
        let inner = &value[1..value.len() - 1];
        let mut out = String::with_capacity(inner.len());
        let mut chars = inner.chars().peekable();
        while let Some(c) = chars.next() {
            if c == '\\'
                && let Some(&next) = chars.peek()
                && next != '\n'
            {
                out.push(next);
                chars.next();
            } else {
                out.push(c);
            }
        }
        return out;
    }
    value.to_owned()
}

/// `parse_list_header`: comma separated items, quotes respected, empty items dropped. An open
/// quote at the end gives an empty list.
fn parse_list_header(value: &str) -> Vec<String> {
    let mut items = Vec::new();
    let mut item = String::new();
    let mut escape = false;
    let mut quote = false;
    for c in value.chars() {
        if escape {
            escape = false;
            item.push(c);
            continue;
        }
        if quote {
            if c == '\\' {
                escape = true;
            } else if c == '"' {
                quote = false;
            }
            item.push(c);
            continue;
        }
        if c == ',' {
            items.push(std::mem::take(&mut item));
            continue;
        }
        if c == '"' {
            quote = true;
        }
        item.push(c);
    }
    if quote {
        return Vec::new();
    }
    items.push(item);
    items
        .iter()
        .map(|item| strip_blanks(item))
        .filter(|item| !item.is_empty())
        .map(unquote_header_value)
        .collect()
}

fn is_parameter_char(c: char) -> bool {
    c.is_ascii_alphanumeric()
        || c == '_'
        || matches!(
            c,
            '!' | '#' | '$' | '%' | '&' | '\'' | '*' | '+' | '-' | '.' | '^' | '`' | '|' | '~'
        )
}

/// `parse_options_header` for a value with parameters: the value and the parameters in order,
/// a later parameter of the same name replacing the earlier one in place.
fn parse_options_header(value: &str) -> (String, Vec<(String, String)>) {
    let (head, rest) = value.split_once(';').unwrap_or((value, ""));
    let head = strip_blanks(head);
    let rest = strip_blanks(rest);
    if head.is_empty() || rest.is_empty() {
        return (head.to_owned(), Vec::new());
    }
    let mut parts: Vec<(String, String)> = Vec::new();
    let mut at = 0;
    while at < rest.len() {
        let key_end = rest[at..]
            .find(|c: char| !is_parameter_char(c))
            .map_or(rest.len(), |offset| at + offset);
        if key_end > at && rest[key_end..].starts_with('=') {
            let key = rest[at..key_end].to_ascii_lowercase();
            at = key_end + 1;
            let token_end = rest[at..]
                .find(|c: char| !is_parameter_char(c))
                .map_or(rest.len(), |offset| at + offset);
            if token_end > at {
                parts.push((key, rest[at..token_end].to_owned()));
                at = token_end;
            } else if rest[at..].starts_with('"') {
                let bytes = rest.as_bytes();
                let mut end = at + 1;
                let mut closed = false;
                while end < bytes.len() {
                    if bytes[end] == b'\\' && matches!(bytes.get(end + 1), Some(b'\\' | b'"')) {
                        end += 2;
                    } else if bytes[end] == b'"' {
                        end += 1;
                        parts.push((key.clone(), rest[at..end].to_owned()));
                        at = end;
                        closed = true;
                        break;
                    } else {
                        end += 1;
                    }
                }
                if !closed {
                    break;
                }
            }
        }
        // To the next delimiter: a semicolon and the blanks after it.
        match rest[at..].find(';') {
            Some(offset) => {
                at += offset + 1;
                while rest[at..].starts_with([' ', '\t']) {
                    at += 1;
                }
            }
            None => break,
        }
    }
    let mut options: Vec<(String, String)> = Vec::new();
    for (key, raw) in parts {
        let text = unquote_header_value(&raw).replace("%22", "\"");
        match options.iter_mut().find(|(name, _)| *name == key) {
            Some(entry) => entry.1 = text,
            None => options.push((key, text)),
        }
    }
    (head.to_owned(), options)
}

/// `quote_header_value`: a token stays as it is, any other text is put in quotes.
fn quote_header_value(value: &str) -> String {
    if value.is_empty() {
        return "\"\"".to_owned();
    }
    let is_token = value.chars().all(|c| {
        c.is_ascii_alphanumeric()
            || matches!(
                c,
                '!' | '#'
                    | '$'
                    | '%'
                    | '&'
                    | '\''
                    | '*'
                    | '+'
                    | '-'
                    | '.'
                    | '^'
                    | '_'
                    | '`'
                    | '|'
                    | '~'
            )
    });
    if is_token {
        return value.to_owned();
    }
    format!("\"{}\"", value.replace('\\', "\\\\").replace('"', "\\\""))
}

/// `-?\d+(\.\d+)?` over ASCII digits.
fn is_quality_text(text: &str) -> bool {
    let text = text.strip_prefix('-').unwrap_or(text);
    let (whole, fraction) = match text.split_once('.') {
        Some((whole, fraction)) => (whole, Some(fraction)),
        None => (text, None),
    };
    let digits = |part: &str| !part.is_empty() && part.bytes().all(|b| b.is_ascii_digit());
    digits(whole) && fraction.is_none_or(digits)
}

/// `re.split(r"/|(?:[ \t]*;[ \t]*)", value)`.
fn mime_split(value: &str) -> Vec<&str> {
    let bytes = value.as_bytes();
    let blank = |b: u8| b == b' ' || b == b'\t';
    let mut parts = Vec::new();
    let mut start = 0;
    let mut i = 0;
    while i < bytes.len() {
        if bytes[i] == b'/' {
            parts.push(&value[start..i]);
            i += 1;
            start = i;
            continue;
        }
        let mut j = i;
        while j < bytes.len() && blank(bytes[j]) {
            j += 1;
        }
        if j < bytes.len() && bytes[j] == b';' {
            parts.push(&value[start..i]);
            j += 1;
            while j < bytes.len() && blank(bytes[j]) {
                j += 1;
            }
            i = j;
            start = j;
            continue;
        }
        i += 1;
    }
    parts.push(&value[start..]);
    parts
}

/// How specific a media range is, as `MIMEAccept._specificity` tells: one flag per part, true
/// for a part that is not `*`.
fn specificity(value: &str) -> Vec<bool> {
    mime_split(value)
        .into_iter()
        .map(|part| part != "*")
        .collect()
}

/// `request.accept_mimetypes.best`: the media range that the client likes most, or `None` when it
/// sent no usable `Accept` header. Ranges are ordered by how specific they are, then by quality,
/// and the first of equals wins.
pub fn best_mimetype(header: Option<&str>) -> Option<String> {
    let header = header.filter(|text| !text.is_empty())?;
    let mut items: Vec<(String, f64)> = Vec::new();
    for entry in parse_list_header(header) {
        let (value, mut options) = parse_options_header(&entry);
        let mut quality = 1.0;
        if let Some(position) = options.iter().position(|(name, _)| name == "q") {
            let (_, raw) = options.remove(position);
            let text = raw.trim_matches([' ', '\t']);
            if !is_quality_text(text) {
                continue;
            }
            let Some(parsed) = pycompat::float_from_str(text) else {
                continue;
            };
            if !(0.0..=1.0).contains(&parsed) {
                continue;
            }
            quality = parsed;
        }
        let item = if options.is_empty() {
            value
        } else {
            let mut segments = vec![value];
            segments.extend(
                options
                    .iter()
                    .map(|(key, text)| format!("{key}={}", quote_header_value(text))),
            );
            segments.join("; ")
        };
        items.push((item, quality));
    }
    // Python's sort with `reverse=True` keeps the order of equal items, and so does this one.
    items.sort_by(|a, b| {
        specificity(&b.0)
            .cmp(&specificity(&a.0))
            .then(b.1.total_cmp(&a.1))
    });
    items.into_iter().next().map(|(value, _)| value)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_first_most_specific_range_is_the_best() {
        assert_eq!(best_mimetype(None), None);
        assert_eq!(best_mimetype(Some("")), None);
        assert_eq!(
            best_mimetype(Some("application/json, text/plain, */*")).as_deref(),
            Some("application/json")
        );
        assert_eq!(
            best_mimetype(Some(
                "text/html,application/xhtml+xml,application/xml;q=0.9,*/*;q=0.8"
            ))
            .as_deref(),
            Some("text/html")
        );
        assert_eq!(
            best_mimetype(Some("*/*;q=1, text/*;q=0.5")).as_deref(),
            Some("text/*")
        );
    }

    #[test]
    fn a_bad_quality_drops_the_range() {
        assert_eq!(
            best_mimetype(Some("application/json;q=2, text/html")).as_deref(),
            Some("text/html")
        );
        assert_eq!(
            best_mimetype(Some("application/json;q=abc, text/html")).as_deref(),
            Some("text/html")
        );
    }

    #[test]
    fn parameters_stay_in_the_range() {
        assert_eq!(
            best_mimetype(Some("text/html; level=1")).as_deref(),
            Some("text/html; level=1")
        );
        assert_eq!(
            best_mimetype(Some("text/html;x=\"a b\"")).as_deref(),
            Some("text/html; x=\"a b\"")
        );
    }
}

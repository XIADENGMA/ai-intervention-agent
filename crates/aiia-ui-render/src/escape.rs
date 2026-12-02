//! HTML escaping and the character references that the pipeline can meet.

use std::borrow::Cow;

/// Append `text` with `&`, `<` and `>` escaped, so it is safe as the content of an element.
pub(crate) fn escape_text_into(out: &mut String, text: &str) {
    escape_into(out, text, false);
}

/// Append `text` with `&`, `<`, `>`, `"` and `'` escaped, so it is safe in a quoted attribute.
pub(crate) fn escape_attribute_into(out: &mut String, text: &str) {
    escape_into(out, text, true);
}

fn escape_into(out: &mut String, text: &str, quotes: bool) {
    let mut copied = 0;
    for (at, ch) in text.char_indices() {
        let replacement = match ch {
            '&' => "&amp;",
            '<' => "&lt;",
            '>' => "&gt;",
            '"' if quotes => "&quot;",
            '\'' if quotes => "&#39;",
            _ => continue,
        };
        out.push_str(&text[copied..at]);
        out.push_str(replacement);
        copied = at + ch.len_utf8();
    }
    out.push_str(&text[copied..]);
}

/// Read the character references of `text` the way an HTML parser reads them in an attribute
/// or in text.
///
/// The writers of the pipeline produce only `&amp;`, `&lt;`, `&gt;`, `&quot;`, `&apos;`,
/// `&nbsp;` and numeric references, so those are all that is known. Any other `&` stays as it
/// is, which is what a parser does with a name it does not know.
pub(crate) fn unescape(text: &str) -> Cow<'_, str> {
    if !text.contains('&') {
        return Cow::Borrowed(text);
    }
    let mut out = String::with_capacity(text.len());
    let mut rest = text;
    while let Some(at) = rest.find('&') {
        out.push_str(&rest[..at]);
        rest = &rest[at..];
        match reference(rest) {
            Some((decoded, length)) => {
                out.push(decoded);
                rest = &rest[length..];
            }
            None => {
                out.push('&');
                rest = &rest[1..];
            }
        }
    }
    out.push_str(rest);
    Cow::Owned(out)
}

/// The character that the reference at the start of `text` stands for, and its length in bytes.
fn reference(text: &str) -> Option<(char, usize)> {
    const NAMED: [(&str, char); 6] = [
        ("&amp;", '&'),
        ("&lt;", '<'),
        ("&gt;", '>'),
        ("&quot;", '"'),
        ("&apos;", '\''),
        ("&nbsp;", '\u{a0}'),
    ];
    for (name, ch) in NAMED {
        if text.starts_with(name) {
            return Some((ch, name.len()));
        }
    }
    let digits = text.strip_prefix("&#")?;
    let (radix, body) = match digits.strip_prefix(['x', 'X']) {
        Some(hex) => (16, hex),
        None => (10, digits),
    };
    let count = body.chars().take_while(|ch| ch.is_digit(radix)).count();
    if count == 0 || !body[count..].starts_with(';') {
        return None;
    }
    let length = text.len() - body.len() + count + 1;
    // A value that does not fit saturates, and a parser reads every unusable value as U+FFFD.
    let value = body[..count].chars().fold(0u32, |acc, ch| {
        acc.saturating_mul(radix)
            .saturating_add(ch.to_digit(radix).unwrap_or(0))
    });
    let decoded = match value {
        0 => '\u{fffd}',
        other => char::from_u32(other).unwrap_or('\u{fffd}'),
    };
    Some((decoded, length))
}

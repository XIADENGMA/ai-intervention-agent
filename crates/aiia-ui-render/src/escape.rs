//! HTML escaping and the character references that the pipeline can meet.

use std::borrow::Cow;

/// Append `text` with `&`, `<` and `>` escaped, so it is safe as the content of an element.
pub(crate) fn escape_text_into(out: &mut String, text: &str) {
    escape_into(out, text, false);
}

/// Append `text` as the content of an element, and leave the character references that it
/// already holds. `marked` wrote `&copy;` and `&#35;` as they were, and the browser read them
/// when it parsed the markup. A reference cannot make markup, so keeping one is safe.
pub(crate) fn escape_text_keeping_references_into(out: &mut String, text: &str) {
    let mut copied = 0;
    for (at, ch) in text.char_indices() {
        let replacement = match ch {
            '<' => "&lt;",
            '>' => "&gt;",
            '&' if !starts_reference(&text[at..]) => "&amp;",
            _ => continue,
        };
        out.push_str(&text[copied..at]);
        out.push_str(replacement);
        copied = at + ch.len_utf8();
    }
    out.push_str(&text[copied..]);
}

/// Whether `text` starts with a complete character reference: `&name;`, `&#35;` or `&#x23;`.
fn starts_reference(text: &str) -> bool {
    let Some(body) = text.strip_prefix('&') else {
        return false;
    };
    let rest = if let Some(number) = body.strip_prefix('#') {
        let (radix, digits) = match number.strip_prefix(['x', 'X']) {
            Some(hex) => (16, hex),
            None => (10, number),
        };
        let count = digits.chars().take_while(|ch| ch.is_digit(radix)).count();
        if count == 0 {
            return false;
        }
        &digits[count..]
    } else {
        let count = body
            .bytes()
            .take_while(|byte| byte.is_ascii_alphanumeric())
            .count();
        if count == 0 || !body.as_bytes()[0].is_ascii_alphabetic() {
            return false;
        }
        &body[count..]
    };
    rest.starts_with(';')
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

#[cfg(test)]
mod tests {
    use super::*;

    fn text(input: &str) -> String {
        let mut out = String::new();
        escape_text_into(&mut out, input);
        out
    }

    fn attribute(input: &str) -> String {
        let mut out = String::new();
        escape_attribute_into(&mut out, input);
        out
    }

    fn keeping(input: &str) -> String {
        let mut out = String::new();
        escape_text_keeping_references_into(&mut out, input);
        out
    }

    #[test]
    fn text_escapes_the_characters_that_make_markup() {
        assert_eq!(
            text("a & b < c > d \"q\" 'r'"),
            "a &amp; b &lt; c &gt; d \"q\" 'r'"
        );
    }

    #[test]
    fn an_attribute_escapes_the_quotes_too() {
        assert_eq!(
            attribute("\"x\" 'y' <&>"),
            "&quot;x&quot; &#39;y&#39; &lt;&amp;&gt;"
        );
    }

    #[test]
    fn complete_references_stay_as_they_are() {
        assert_eq!(
            keeping("&copy; &#35; &#x23; &AMP; &frac12;"),
            "&copy; &#35; &#x23; &AMP; &frac12;"
        );
    }

    #[test]
    fn an_ampersand_that_starts_no_reference_is_escaped() {
        assert_eq!(
            keeping("a & b &copy &#; &#x; &1a; &; &"),
            "a &amp; b &amp;copy &amp;#; &amp;#x; &amp;1a; &amp;; &amp;"
        );
    }

    #[test]
    fn angle_brackets_are_escaped_beside_references() {
        assert_eq!(keeping("<b>&lt;</b>"), "&lt;b&gt;&lt;&lt;/b&gt;");
    }

    #[test]
    fn unescape_reads_one_level() {
        assert_eq!(unescape("&amp;lt;"), "&lt;");
        assert_eq!(
            unescape("&lt;b&gt; &quot;x&quot; &apos;y&apos;"),
            "<b> \"x\" 'y'"
        );
        assert_eq!(unescape("a&nbsp;b"), "a\u{a0}b");
    }

    #[test]
    fn unescape_reads_numbers_and_leaves_unknown_names() {
        assert_eq!(unescape("&#65;&#x42;&#X43;"), "ABC");
        assert_eq!(
            unescape("&#0; &#x110000; &#xD800;"),
            "\u{fffd} \u{fffd} \u{fffd}"
        );
        assert_eq!(unescape("&#99999999999999999999;"), "\u{fffd}");
        assert_eq!(unescape("&copy; &#; &#x; &#65 &"), "&copy; &#; &#x; &#65 &");
    }

    #[test]
    fn unescape_borrows_text_without_an_ampersand() {
        assert!(matches!(unescape("plain"), Cow::Borrowed("plain")));
    }
}

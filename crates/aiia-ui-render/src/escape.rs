//! HTML escaping for text and attribute values.

/// Append `text` with `& < > " '` escaped, so it is safe in text and in a quoted attribute.
pub(crate) fn escape_into(out: &mut String, text: &str) {
    let mut copied = 0;
    for (at, ch) in text.char_indices() {
        let replacement = match ch {
            '&' => "&amp;",
            '<' => "&lt;",
            '>' => "&gt;",
            '"' => "&quot;",
            '\'' => "&#39;",
            _ => continue,
        };
        out.push_str(&text[copied..at]);
        out.push_str(replacement);
        copied = at + ch.len_utf8();
    }
    out.push_str(&text[copied..]);
}

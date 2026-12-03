//! The size cap of the Markdown view.
//!
//! The old parser slowed down sharply on some long inputs (200,000 characters of nested list
//! markers took about three seconds). A message with more characters than the cap is shown
//! as plain text. The VS Code panel has its own copy of this limit.

use std::borrow::Cow;

use crate::{escape, jstext};

/// The most characters of a message that are read as Markdown, counted in UTF-16 units as
/// `String.prototype.length` counts them.
pub const MARKDOWN_MAX_CHARS: usize = 200_000;

/// A run of this many spaces is cut to one space less.
const LONG_SPACE_RUN: usize = 1024;

/// A run of 1,024 spaces or more is cut to 1,023, as the `preprocess` hook of the old page cut it.
/// `marked` looks ahead over a run of spaces once for each of its characters, so 128,000 spaces
/// cost seven seconds, and the page cannot show the difference.
pub fn shorten_space_runs(text: &str) -> Cow<'_, str> {
    let bytes = text.as_bytes();
    if bytes.len() < LONG_SPACE_RUN {
        return Cow::Borrowed(text);
    }
    let mut cut: Option<String> = None;
    let mut copied = 0;
    let mut at = 0;
    while at < bytes.len() {
        if bytes.get(at) != Some(&b' ') {
            at += 1;
            continue;
        }
        let start = at;
        while bytes.get(at) == Some(&b' ') {
            at += 1;
        }
        if at - start >= LONG_SPACE_RUN {
            let out = cut.get_or_insert_with(|| String::with_capacity(text.len()));
            out.push_str(text.get(copied..start).unwrap_or_default());
            out.extend(std::iter::repeat_n(' ', LONG_SPACE_RUN - 1));
            copied = at;
        }
    }
    match cut {
        Some(mut out) => {
            out.push_str(text.get(copied..).unwrap_or_default());
            Cow::Owned(out)
        }
        None => Cow::Borrowed(text),
    }
}

/// Whether the message is too long for the Markdown view.
pub fn exceeds_markdown_limit(text: &str) -> bool {
    // A UTF-16 unit takes at least one byte of UTF-8, so a short string cannot be over.
    text.len() > MARKDOWN_MAX_CHARS && jstext::utf16_len(text) > MARKDOWN_MAX_CHARS
}

/// The plain view of a message: one code block that holds the text exactly as written. The
/// block has the shape that `processCodeBlocks` gives a `<pre>`, with an empty toolbar for the
/// copy button.
pub fn plain_text_block(text: &str) -> String {
    let mut html = String::with_capacity(text.len() + 160);
    html.push_str("<div class=\"code-block-container\"><pre class=\"aiia-plain-prompt\"><code>");
    // A carriage return would be read as a line feed by the parser, so it is written as a
    // reference. The rest goes through the escape of the crate.
    for (index, part) in text.split('\r').enumerate() {
        if index > 0 {
            html.push_str("&#13;");
        }
        escape::escape_text_into(&mut html, part);
    }
    html.push_str("</code></pre><div class=\"code-toolbar\"></div></div>");
    html
}

#[cfg(test)]
mod tests {
    use super::shorten_space_runs;

    fn runs(text: &str) -> Vec<usize> {
        text.split(|ch| ch != ' ')
            .map(str::len)
            .filter(|run| *run > 0)
            .collect()
    }

    /// Recorded from the `preprocess` hook that `DOMSecurity.cjkFriendlyEmphasis` returns, run in
    /// Node on the baseline: the runs of spaces that go in, and the runs that come out.
    #[test]
    fn a_run_of_1024_spaces_or_more_is_cut_to_1023() {
        let recorded: &[(&[usize], &[usize])] = &[
            (&[1023], &[1023]),
            (&[1024], &[1023]),
            (&[1025], &[1023]),
            (&[5000], &[1023]),
            (&[1024, 2000], &[1023, 1023]),
            (&[1023, 1024], &[1023, 1023]),
        ];
        for (before, after) in recorded {
            let mut text = String::new();
            for (index, run) in before.iter().enumerate() {
                text.push_str(&format!("w{index}"));
                text.push_str(&" ".repeat(*run));
            }
            text.push('z');
            let cut = shorten_space_runs(&text);
            assert_eq!(runs(&cut), *after, "{before:?}");
            assert!(cut.starts_with("w0"), "{before:?}");
            assert!(cut.ends_with('z'), "{before:?}");
        }
    }

    #[test]
    fn text_with_no_long_run_is_not_copied() {
        let text = format!("é{}é", " ".repeat(1023));
        assert!(matches!(
            shorten_space_runs(&text),
            std::borrow::Cow::Borrowed(_)
        ));
        let long = format!("é{}é", " ".repeat(1030));
        assert_eq!(shorten_space_runs(&long).chars().count(), 1025);
    }
}

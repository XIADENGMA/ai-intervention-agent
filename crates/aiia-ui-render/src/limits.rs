//! The size cap of the Markdown view.
//!
//! The old parser slowed down sharply on some long inputs (200,000 characters of nested list
//! markers took about three seconds). A message with more characters than the cap is shown
//! as plain text. The VS Code panel has its own copy of this limit.

use crate::{escape, jstext};

/// The most characters of a message that are read as Markdown, counted in UTF-16 units as
/// `String.prototype.length` counts them.
pub const MARKDOWN_MAX_CHARS: usize = 200_000;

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

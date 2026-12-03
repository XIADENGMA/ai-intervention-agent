//! The `~~text~~` rule.
//!
//! `processStrikethrough` of the old page walks the text nodes of the message and cuts
//! `~~word~~` out of each one. A text node ends at every element: a line break, emphasis, a
//! link or a code span. The match is the regular expression `~~([^~\n]+?)~~`.

/// One part of a run of text.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Piece<'a> {
    /// Text that stays text. It is never empty.
    Text(&'a str),
    /// The text between two `~~`. It goes into a `<del>` element.
    Deleted(&'a str),
}

/// Cut one run of text at its `~~word~~` parts.
///
/// The word has at least one character, and no `~` or line feed. A run without a match gives
/// one [`Piece::Text`], and an empty run gives nothing.
pub fn split(text: &str) -> Vec<Piece<'_>> {
    let bytes = text.as_bytes();
    let mut pieces = Vec::new();
    let mut copied = 0;
    let mut from = 0;
    while let Some(found) = text[from..].find("~~") {
        let open = from + found;
        let body = open + 2;
        let close = body
            + bytes[body..]
                .iter()
                .take_while(|byte| **byte != b'~' && **byte != b'\n')
                .count();
        if close > body && bytes.get(close..close + 2) == Some(b"~~") {
            if open > copied {
                pieces.push(Piece::Text(&text[copied..open]));
            }
            pieces.push(Piece::Deleted(&text[body..close]));
            copied = close + 2;
            from = copied;
        } else {
            from = open + 1;
        }
    }
    if copied < text.len() {
        pieces.push(Piece::Text(&text[copied..]));
    }
    pieces
}

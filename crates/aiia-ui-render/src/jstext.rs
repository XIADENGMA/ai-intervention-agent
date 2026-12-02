//! Text rules of JavaScript that differ from the rules of Rust.
//!
//! The old page counts string positions in UTF-16 units and trims with the `\s` set of
//! JavaScript. The limits and indexes of the math rules depend on both, so they are kept here.

/// The characters that `String.prototype.trim` and the `\s` class of a regular expression treat
/// as white space.
pub(crate) fn is_space(ch: char) -> bool {
    matches!(
        ch,
        '\t' | '\n'
            | '\u{b}'
            | '\u{c}'
            | '\r'
            | ' '
            | '\u{a0}'
            | '\u{1680}'
            | '\u{2000}'..='\u{200a}'
            | '\u{2028}'
            | '\u{2029}'
            | '\u{202f}'
            | '\u{205f}'
            | '\u{3000}'
            | '\u{feff}'
    )
}

/// `String.prototype.trim`.
pub(crate) fn trim(text: &str) -> &str {
    text.trim_matches(is_space)
}

/// [`is_space`] for one UTF-16 unit. A lone surrogate is not white space.
pub(crate) fn is_space_unit(unit: u16) -> bool {
    char::from_u32(u32::from(unit)).is_some_and(is_space)
}

/// `String.prototype.length`: the number of UTF-16 units.
pub(crate) fn utf16_len(text: &str) -> usize {
    text.encode_utf16().count()
}

//! What a link or an image of a prompt may show.
//!
//! A link in an agent's message must never take the approval page away, and an image must
//! not load a scheme the page has no use for. These are `classifyPromptLink`,
//! `classifyPromptImage` and `cleanUrl` of the old page.

use crate::jstext;
use crate::url_check::{ImageUrlCheck, names_no_other_scheme};

/// What the page does with a link.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum LinkKind {
    /// The link is not safe to follow. The anchor goes away and its label stays as text.
    Text,
    /// The link stays as written: an in-page `#` reference, `mailto:` or `tel:`.
    Keep,
    /// A web link. It opens in a new tab with `rel="noopener noreferrer"`.
    NewTab,
}

/// What the page does with an image.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ImageKind {
    /// The image stays.
    Keep,
    /// The image goes away and its alt text stays.
    Drop,
}

/// Decide what to do with the destination of a link.
///
/// The text is classified as a browser reads it: tabs, newlines, control characters and
/// spaces do not count, wherever they are. Only `http`, `https`, `mailto`, `tel`, a `#`
/// reference and a protocol-relative `//host` survive. A relative path such as `src/app.py`
/// is text, because the page would send the reader to a 404 of the server.
pub fn classify_prompt_link(href: &str) -> LinkKind {
    let target: String = href
        .chars()
        .filter(|ch| !matches!(ch, '\u{0}'..='\u{20}' | '\u{7f}'))
        .collect();
    if target.is_empty() {
        return LinkKind::Text;
    }
    if target.starts_with('#') {
        return LinkKind::Keep;
    }
    if let Some((scheme, _)) = split_scheme(&target) {
        return match scheme.to_ascii_lowercase().as_str() {
            "http" | "https" => LinkKind::NewTab,
            "mailto" | "tel" => LinkKind::Keep,
            _ => LinkKind::Text,
        };
    }
    if target.starts_with("//") {
        LinkKind::NewTab
    } else {
        LinkKind::Text
    }
}

/// `^([a-z][a-z0-9+.-]*):` with ASCII letters only: the scheme and the text after the colon.
pub(crate) fn split_scheme(input: &str) -> Option<(&str, &str)> {
    let mut chars = input.char_indices();
    let (_, first) = chars.next()?;
    if !first.is_ascii_alphabetic() {
        return None;
    }
    for (at, ch) in chars {
        if ch == ':' {
            return Some((&input[..at], &input[at + 1..]));
        }
        if !(ch.is_ascii_alphanumeric() || matches!(ch, '+' | '-' | '.')) {
            return None;
        }
    }
    None
}

/// Decide whether an image source stays.
///
/// Kept: a `data:image/` source, a path on this origin (a slash and no second slash, taken as
/// written) and what `urls` reads as an `http` or `https` URL. Everything else is dropped.
pub fn classify_prompt_image(src: &str, urls: &dyn ImageUrlCheck) -> ImageKind {
    let target = jstext::trim(src);
    if target.is_empty() {
        return ImageKind::Drop;
    }
    if has_data_image_prefix(target) {
        return ImageKind::Keep;
    }
    let mut chars = target.chars();
    if chars.next() == Some('/') && chars.next() != Some('/') {
        return ImageKind::Keep;
    }
    // The page's own check is the exact one. The scheme test is a second lock, so that a check
    // that says yes to everything still cannot let `javascript:` through.
    if urls.is_web_url(target) && names_no_other_scheme(target) {
        ImageKind::Keep
    } else {
        ImageKind::Drop
    }
}

fn has_data_image_prefix(target: &str) -> bool {
    const PREFIX: &str = "data:image/";
    target
        .get(..PREFIX.len())
        .is_some_and(|head| head.eq_ignore_ascii_case(PREFIX))
}

/// The destination of a link as the old renderer wrote it: `encodeURI` without the change of
/// a `%` that is already there. Letters, digits and `;/?:@&=+$,#-_.!~*'()%` stay, every other
/// character becomes the percent-encoded bytes of its UTF-8.
pub fn clean_url(href: &str) -> String {
    let mut out = String::with_capacity(href.len());
    let mut utf8 = [0u8; 4];
    for ch in href.chars() {
        if ch.is_ascii_alphanumeric() || ";/?:@&=+$,#-_.!~*'()%".contains(ch) {
            out.push(ch);
            continue;
        }
        for byte in ch.encode_utf8(&mut utf8).bytes() {
            out.push('%');
            out.push(char::from(HEX[usize::from(byte >> 4)]));
            out.push(char::from(HEX[usize::from(byte & 15)]));
        }
    }
    out
}

const HEX: &[u8; 16] = b"0123456789ABCDEF";

/// The language of a code block as the page reads it: the first `language-` of the class
/// followed by at least one word character. A block without one is `text`.
pub fn code_language(class_name: &str) -> &str {
    const MARK: &str = "language-";
    let mut from = 0;
    while let Some(found) = class_name[from..].find(MARK) {
        let start = from + found + MARK.len();
        let word = class_name[start..]
            .bytes()
            .take_while(|byte| byte.is_ascii_alphanumeric() || *byte == b'_')
            .count();
        if word > 0 {
            return &class_name[start..start + word];
        }
        from += found + 1;
    }
    "text"
}

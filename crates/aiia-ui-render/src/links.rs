//! What a link or an image of a prompt may show.
//!
//! A link in an agent's message must never take the approval page away, and an image must
//! not load a scheme the page has no use for. These are `classifyPromptLink` and
//! `classifyPromptImage` of the old page, and the language of a code block.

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

/// The language of a code block as the page reads it. The page runs `Prism.highlightAllUnder`
/// before `processCodeBlocks`, and Prism rewrites the class of a `<code>` that has a `lang-` or
/// `language-` class: it takes the first word that its pattern accepts, in lower case, or `none`
/// when no word fits, drops every such word and adds `language-<name>`. `processCodeBlocks` reads
/// the first `language-` of the new class that a word character follows. A block without one is
/// `text`.
///
/// So `language-TEXT` is `text` and has no label, and a name that the pattern rejects, such as
/// `language-+x`, gets `language-none` next to it and the label `NONE`. A name that starts with
/// word characters and goes on with others, such as `language-c++`, keeps its first word.
pub fn code_language(class_name: &str) -> String {
    let rewritten = prism_class(class_name);
    first_language(&rewritten).unwrap_or("text").to_owned()
}

/// The first `language-` of a class that at least one word character follows, and that word.
fn first_language(class_name: &str) -> Option<&str> {
    const MARK: &str = "language-";
    let mut from = 0;
    while let Some(found) = class_name[from..].find(MARK) {
        let start = from + found + MARK.len();
        let word = class_name[start..]
            .bytes()
            .take_while(|byte| byte.is_ascii_alphanumeric() || *byte == b'_')
            .count();
        if word > 0 {
            return Some(&class_name[start..start + word]);
        }
        from += found + 1;
    }
    None
}

/// The class of a `<code>` after `Prism.highlightAllUnder`. Prism only takes an element whose
/// class holds `language-` or `lang-` (`code[class*="language-"], code[class*="lang-"]`).
/// `setLanguage` removes every word of the pattern and `classList.add` writes the tokens again,
/// each once and apart by one space, with `language-<name>` last.
fn prism_class(class_name: &str) -> String {
    if !class_name.contains("language-") && !class_name.contains("lang-") {
        return class_name.to_owned();
    }
    let words = prism_words(class_name);
    let name = words.first().map_or_else(
        || "none".to_owned(),
        |&(_, name, end)| class_name[name..end].to_ascii_lowercase(),
    );
    let mut kept = String::with_capacity(class_name.len());
    let mut at = 0;
    for &(from, _, end) in &words {
        kept.push_str(&class_name[at..from]);
        at = end;
    }
    kept.push_str(&class_name[at..]);

    let added = format!("language-{name}");
    let mut tokens: Vec<&str> = Vec::new();
    for token in kept.split(is_class_space).filter(|token| !token.is_empty()) {
        if !tokens.contains(&token) {
            tokens.push(token);
        }
    }
    if !tokens.contains(&added.as_str()) {
        tokens.push(&added);
    }
    tokens.join(" ")
}

/// The white space that splits a class list. It is not the `\s` of a pattern: a no-break space
/// and a vertical tab are inside a token.
pub(crate) fn is_class_space(ch: char) -> bool {
    matches!(ch, '\t' | '\n' | '\u{c}' | '\r' | ' ')
}

/// Every match of Prism's `/(?:^|\s)lang(?:uage)?-([\w-]+)(?=\s|$)/gi` in a class, from left to
/// right. Each is where the match starts (it takes the white space before the word), where the
/// name starts and where the match ends.
fn prism_words(class_name: &str) -> Vec<(usize, usize, usize)> {
    let mut words = Vec::new();
    let mut at = 0;
    while at <= class_name.len() {
        let mut found = None;
        if at == 0
            && let Some((name, end)) = prism_word_at(class_name, 0)
        {
            found = Some((0, name, end));
        }
        let next = class_name[at..].chars().next();
        if found.is_none()
            && let Some(ch) = next
            && jstext::is_space(ch)
            && let Some((name, end)) = prism_word_at(class_name, at + ch.len_utf8())
        {
            found = Some((at, name, end));
        }
        match (found, next) {
            (Some(word), _) => {
                at = word.2;
                words.push(word);
            }
            (None, Some(ch)) => at += ch.len_utf8(),
            (None, None) => break,
        }
    }
    words
}

/// `lang(?:uage)?-([\w-]+)(?=\s|$)` at `start`: where the name starts and where the word ends.
/// The name is the whole run of word characters and hyphens, because a shorter one would end
/// before a character that is neither white space nor the end.
fn prism_word_at(class_name: &str, start: usize) -> Option<(usize, usize)> {
    let head = class_name.get(start..start + 4)?;
    if !head.eq_ignore_ascii_case("lang") {
        return None;
    }
    let mut at = start + 4;
    if class_name
        .get(at..at + 4)
        .is_some_and(|tail| tail.eq_ignore_ascii_case("uage"))
    {
        at += 4;
    }
    if class_name.as_bytes().get(at) != Some(&b'-') {
        return None;
    }
    at += 1;
    let length = class_name[at..]
        .bytes()
        .take_while(|byte| byte.is_ascii_alphanumeric() || matches!(byte, b'_' | b'-'))
        .count();
    if length == 0 {
        return None;
    }
    let end = at + length;
    match class_name[end..].chars().next() {
        None => Some((at, end)),
        Some(ch) if jstext::is_space(ch) => Some((at, end)),
        Some(_) => None,
    }
}

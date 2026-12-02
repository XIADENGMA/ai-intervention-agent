//! A scanner for the markup that the pipeline writes.
//!
//! The old page let the browser parse the Markdown output, and then walked the DOM. The
//! passes here walk the tokens of that markup instead. The markup comes from the Markdown
//! formatter and from `math_slots::restore`, which write well-formed tags, so the scanner reads
//! the part of the HTML syntax they use: start tags with quoted or bare attributes, end tags,
//! comments and text. Anything else that starts with `<` is text.

use std::borrow::Cow;

use crate::escape::unescape;

/// One piece of markup.
#[derive(Debug)]
pub(crate) enum Token<'a> {
    /// Text between tags, as written, with its character references still in place.
    Text(&'a str),
    Start(StartTag<'a>),
    End(EndTag<'a>),
    /// A comment, a declaration or a processing instruction. It has no visible content.
    Other,
}

#[derive(Debug)]
pub(crate) struct StartTag<'a> {
    /// The tag name in lower case.
    pub name: Cow<'a, str>,
    pub attrs: Vec<Attr<'a>>,
}

impl StartTag<'_> {
    /// The decoded value of the first attribute with this name.
    pub fn attr(&self, name: &str) -> Option<&str> {
        self.attrs
            .iter()
            .find(|attr| attr.name == name)
            .map(|attr| attr.value.as_ref())
    }
}

#[derive(Debug)]
pub(crate) struct Attr<'a> {
    /// The attribute name in lower case.
    pub name: Cow<'a, str>,
    /// The value with its character references decoded. An attribute without a value is empty.
    pub value: Cow<'a, str>,
}

#[derive(Debug)]
pub(crate) struct EndTag<'a> {
    /// The tag name in lower case.
    pub name: Cow<'a, str>,
}

/// The elements that have no end tag.
pub(crate) fn is_void(name: &str) -> bool {
    matches!(
        name,
        "area"
            | "base"
            | "br"
            | "col"
            | "embed"
            | "hr"
            | "img"
            | "input"
            | "link"
            | "meta"
            | "param"
            | "source"
            | "track"
            | "wbr"
    )
}

/// Split markup into tokens. Text runs are as long as they can be, so a run is what the
/// browser would hold in one text node.
pub(crate) fn tokens(html: &str) -> Scanner<'_> {
    Scanner { rest: html }
}

pub(crate) struct Scanner<'a> {
    rest: &'a str,
}

impl<'a> Iterator for Scanner<'a> {
    type Item = Token<'a>;

    fn next(&mut self) -> Option<Token<'a>> {
        if self.rest.is_empty() {
            return None;
        }
        let mut from = 0;
        loop {
            let Some(found) = self.rest[from..].find('<') else {
                return Some(self.take_text(self.rest.len()));
            };
            let at = from + found;
            if let Some((token, length)) = tag_at(&self.rest[at..]) {
                if at > 0 {
                    return Some(self.take_text(at));
                }
                self.rest = &self.rest[length..];
                return Some(token);
            }
            from = at + 1;
        }
    }
}

impl<'a> Scanner<'a> {
    fn take_text(&mut self, length: usize) -> Token<'a> {
        let (text, rest) = self.rest.split_at(length);
        self.rest = rest;
        Token::Text(text)
    }
}

fn lowercase(text: &str) -> Cow<'_, str> {
    if text.bytes().any(|byte| byte.is_ascii_uppercase()) {
        Cow::Owned(text.to_ascii_lowercase())
    } else {
        Cow::Borrowed(text)
    }
}

fn is_tag_space(byte: u8) -> bool {
    matches!(byte, b'\t' | b'\n' | 0x0c | b'\r' | b' ')
}

/// The token that starts at the `<` that opens `text`, and its length. `None` when the `<` is
/// not the start of markup, or when the markup is cut off. The `<` is then plain text, which
/// the output escapes.
fn tag_at(text: &str) -> Option<(Token<'_>, usize)> {
    let bytes = text.as_bytes();
    match bytes.get(1)? {
        b if b.is_ascii_alphabetic() => start_tag(text),
        b'/' if bytes.get(2).is_some_and(u8::is_ascii_alphabetic) => end_tag(text),
        b'!' if text.starts_with("<!--") => {
            let close = text[4..].find("-->").map_or(text.len(), |at| at + 4 + 3);
            Some((Token::Other, close))
        }
        b'!' | b'?' => {
            let close = text.find('>')?;
            Some((Token::Other, close + 1))
        }
        _ => None,
    }
}

fn name_end(text: &str, from: usize) -> usize {
    text.as_bytes()[from..]
        .iter()
        .position(|byte| is_tag_space(*byte) || *byte == b'/' || *byte == b'>')
        .map_or(text.len(), |at| from + at)
}

fn end_tag(text: &str) -> Option<(Token<'_>, usize)> {
    let end = name_end(text, 2);
    let close = text[end..].find('>')?;
    let name = lowercase(&text[2..end]);
    Some((Token::End(EndTag { name }), end + close + 1))
}

fn start_tag(text: &str) -> Option<(Token<'_>, usize)> {
    let bytes = text.as_bytes();
    let end = name_end(text, 1);
    let name = lowercase(&text[1..end]);
    let mut attrs = Vec::new();
    let mut at = end;
    loop {
        while bytes
            .get(at)
            .is_some_and(|byte| is_tag_space(*byte) || *byte == b'/')
        {
            at += 1;
        }
        if *bytes.get(at)? == b'>' {
            return Some((Token::Start(StartTag { name, attrs }), at + 1));
        }
        let name_start = at;
        // An attribute name may start with `=`, which the first step takes as part of the name.
        at += 1;
        while bytes
            .get(at)
            .is_some_and(|byte| !is_tag_space(*byte) && !matches!(byte, b'/' | b'>' | b'='))
        {
            at += 1;
        }
        let attr_name = lowercase(&text[name_start..at]);
        let mut value = Cow::Borrowed("");
        let mut after = at;
        while bytes.get(after).is_some_and(|byte| is_tag_space(*byte)) {
            after += 1;
        }
        if bytes.get(after) == Some(&b'=') {
            after += 1;
            while bytes.get(after).is_some_and(|byte| is_tag_space(*byte)) {
                after += 1;
            }
            let (raw, next) = match bytes.get(after)? {
                quote @ (b'"' | b'\'') => {
                    let begin = after + 1;
                    let close = text[begin..].find(char::from(*quote))?;
                    (&text[begin..begin + close], begin + close + 1)
                }
                _ => {
                    let stop = bytes[after..]
                        .iter()
                        .position(|byte| is_tag_space(*byte) || *byte == b'>')
                        .map_or(text.len(), |offset| after + offset);
                    (&text[after..stop], stop)
                }
            };
            value = unescape(raw);
            at = next;
        }
        if !attrs.iter().any(|seen: &Attr<'_>| seen.name == attr_name) {
            attrs.push(Attr {
                name: attr_name,
                value,
            });
        }
    }
}

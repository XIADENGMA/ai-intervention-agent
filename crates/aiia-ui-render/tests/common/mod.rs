//! Shared by the render tests: markup as a list of tokens.
//!
//! The old page kept DOM nodes and the new code writes strings, so the tests compare what a
//! browser would build from them. Both strings are parsed as the content of an element with
//! `html5ever`, and the tree is flattened to one token per tag and one per run of text. The
//! parser keeps no attribute order, so the order is not compared.

#![allow(dead_code)]

use scraper::{Html, Node};

/// How much two renderings may differ and still count as the same.
#[derive(Clone, Copy, PartialEq, Eq)]
pub enum Mode {
    /// Every text run must match exactly.
    Strict,
    /// Two Markdown parsers do not agree on the white space between blocks. A run of white
    /// space is one space, white space beside a block boundary is dropped, and the trailing
    /// line break of a code block is dropped.
    Loose,
    /// `Loose`, and a link whose text is its own address counts as plain text. The two
    /// parsers disagree on where a bare address starts and ends, and this leaves that out.
    LooseWithoutAutolinks,
    /// The words of the page and nothing else: one string of text with the tags taken out.
    /// A block boundary or a line break is a space.
    Words,
}

/// What the page adds to the markup after the Markdown stage. The recorded pages have it, the
/// Rust output leaves it to the page, so it is taken out of the recorded markup before the
/// comparison.
#[derive(Clone, Copy, PartialEq, Eq)]
pub enum Page {
    Keep,
    DropAdditions,
}

const VOID: [&str; 4] = ["br", "hr", "img", "input"];

const BLOCK: [&str; 21] = [
    "br",
    "p",
    "li",
    "ul",
    "ol",
    "h1",
    "h2",
    "h3",
    "h4",
    "h5",
    "h6",
    "pre",
    "blockquote",
    "table",
    "thead",
    "tbody",
    "tr",
    "th",
    "td",
    "hr",
    "div",
];

#[derive(Clone, PartialEq, Eq, Debug)]
enum Piece {
    Open(String),
    Close(String),
    Text(String),
}

impl Piece {
    fn name(&self) -> Option<&str> {
        match self {
            Self::Open(tag) => Some(tag.trim_start_matches('<').split([' ', '>']).next()?),
            Self::Close(name) => Some(name),
            Self::Text(_) => None,
        }
    }
}

/// The text of `markup` as a browser holds it, with the tags taken out.
pub fn text_content(markup: &str) -> String {
    Html::parse_fragment(markup).root_element().text().collect()
}

/// The tokens of `markup`, as strings that print well in a failure message.
pub fn tokens(markup: &str, mode: Mode, page: Page) -> Vec<String> {
    let pieces = flatten(markup, page, mode == Mode::LooseWithoutAutolinks);
    let pieces = match mode {
        Mode::Strict => pieces,
        Mode::Loose | Mode::LooseWithoutAutolinks => loosen(pieces),
        Mode::Words => return vec![words(&loosen(pieces))],
    };
    pieces
        .into_iter()
        .map(|piece| match piece {
            Piece::Open(tag) => tag,
            Piece::Close(name) => format!("</{name}>"),
            Piece::Text(text) => format!("{text:?}"),
        })
        .collect()
}

fn flatten(markup: &str, page: Page, autolinks_as_text: bool) -> Vec<Piece> {
    let html = Html::parse_fragment(markup);
    let mut pieces: Vec<Piece> = Vec::new();
    let mut stack: Vec<(_, bool)> = html
        .root_element()
        .children()
        .rev()
        .map(|child| (child, false))
        .collect();
    while let Some((node, closing)) = stack.pop() {
        match node.value() {
            Node::Text(text) => match pieces.last_mut() {
                Some(Piece::Text(last)) => last.push_str(text),
                _ => pieces.push(Piece::Text(text.to_string())),
            },
            Node::Element(element) => {
                let name = element.name();
                if closing {
                    pieces.push(Piece::Close(name.to_owned()));
                    continue;
                }
                if autolinks_as_text && name == "a" {
                    let mut children = node.children();
                    let only = children.next().filter(|_| children.next().is_none());
                    if let Some(only) = only
                        && let Node::Text(text) = only.value()
                        && shows_address(element.attr("href"), text)
                    {
                        match pieces.last_mut() {
                            Some(Piece::Text(last)) => last.push_str(text),
                            _ => pieces.push(Piece::Text(text.to_string())),
                        }
                        continue;
                    }
                }
                if page == Page::DropAdditions
                    && name == "button"
                    && element.attr("class") == Some("copy-button")
                {
                    continue;
                }
                let mut attrs: Vec<String> = element
                    .attrs()
                    .filter(|(attribute, _)| {
                        page == Page::Keep
                            || name != "img"
                            || !matches!(
                                *attribute,
                                "data-aiia-zoom" | "tabindex" | "role" | "aria-label"
                            )
                    })
                    .map(|(attribute, value)| format!("{attribute}={value:?}"))
                    .collect();
                attrs.sort();
                let open = if attrs.is_empty() {
                    format!("<{name}>")
                } else {
                    format!("<{name} {}>", attrs.join(" "))
                };
                pieces.push(Piece::Open(open));
                if !VOID.contains(&name) {
                    stack.push((node, true));
                    stack.extend(node.children().rev().map(|child| (child, false)));
                }
            }
            _ => {}
        }
    }
    pieces
}

/// Whether a link with this text is a bare address that a parser found.
fn shows_address(href: Option<&str>, text: &str) -> bool {
    let Some(href) = href else {
        return false;
    };
    let address = percent_decode(href);
    address == text
        || address.strip_prefix("http://") == Some(text)
        || address.strip_prefix("mailto:") == Some(text)
}

fn percent_decode(text: &str) -> String {
    let bytes = text.as_bytes();
    let mut out = Vec::with_capacity(bytes.len());
    let mut at = 0;
    while let Some(&byte) = bytes.get(at) {
        let escaped = (byte == b'%')
            .then(|| text.get(at + 1..at + 3))
            .flatten()
            .and_then(|hex| u8::from_str_radix(hex, 16).ok());
        match escaped {
            Some(value) => {
                out.push(value);
                at += 3;
            }
            None => {
                out.push(byte);
                at += 1;
            }
        }
    }
    String::from_utf8_lossy(&out).into_owned()
}

fn words(pieces: &[Piece]) -> String {
    let mut out = String::new();
    for piece in pieces {
        match piece {
            Piece::Text(text) => out.push_str(text),
            other => {
                if other.name().is_some_and(|name| BLOCK.contains(&name)) {
                    out.push(' ');
                }
            }
        }
    }
    collapse(&out).trim().to_owned()
}

fn loosen(pieces: Vec<Piece>) -> Vec<Piece> {
    let mut out = Vec::with_capacity(pieces.len());
    let mut in_pre = 0_usize;
    for (index, piece) in pieces.iter().enumerate() {
        match piece {
            Piece::Open(_) if piece.name() == Some("pre") => in_pre += 1,
            Piece::Close(name) if name == "pre" => in_pre = in_pre.saturating_sub(1),
            _ => {}
        }
        let Piece::Text(text) = piece else {
            out.push(piece.clone());
            continue;
        };
        let mut text = text.clone();
        if in_pre == 0 {
            text = collapse(&text);
            if index == 0 || is_block(pieces.get(index - 1)) {
                text = text.trim_start_matches(' ').to_owned();
            }
            if is_block(pieces.get(index + 1)) || index + 1 == pieces.len() {
                text = text.trim_end_matches(' ').to_owned();
            }
        } else {
            text = text.trim_end_matches('\n').to_owned();
        }
        if !text.is_empty() {
            out.push(Piece::Text(text));
        }
    }
    out
}

fn is_block(piece: Option<&Piece>) -> bool {
    piece
        .and_then(Piece::name)
        .is_some_and(|name| BLOCK.contains(&name))
}

fn collapse(text: &str) -> String {
    let mut out = String::with_capacity(text.len());
    let mut space = false;
    for ch in text.chars() {
        if matches!(ch, ' ' | '\t' | '\n' | '\r' | '\u{c}') {
            if !space {
                out.push(' ');
            }
            space = true;
        } else {
            out.push(ch);
            space = false;
        }
    }
    out
}

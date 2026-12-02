//! The passes that the old page ran over the DOM after it set the Markdown markup.
//!
//! `processCodeBlocks`, `processStrikethrough`, `processLinks` and `processPromptImages` of
//! `app.js` walk the elements that the browser built from the markup. These passes make the
//! same changes while they copy the markup token by token, so that the rules test on the host
//! and the page has one string to set. A run of text between two tags is one text node, as it
//! is in the browser, and the order of the old passes is kept: the strike rule sees the text
//! before a link or an image takes its tag away.
//!
//! The output is also a safety net. Only the elements and attributes that the formatter writes
//! for the page's Markdown can pass. Anything else is dropped, so a change of the formatter
//! cannot let a script or an event handler through.

use std::borrow::Cow;

use crate::escape::{
    escape_attribute_into, escape_text_into, escape_text_keeping_references_into, unescape,
};
use crate::html::{self, Attr, StartTag, Token};
use crate::links::{
    ImageKind, LinkKind, classify_prompt_image, classify_prompt_link, code_language,
};
use crate::strike::{self, Piece};
use crate::url_check::ImageUrlCheck;
use crate::{CodeBlock, PromptImage};

/// The class of the element that MathJax typesets.
const MATH_CLASS: &str = "tex2jax_process";

/// The markup after the passes, and what the page needs to know about it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Passed {
    /// The markup.
    pub html: String,
    /// One entry for every code toolbar, in order.
    pub code_blocks: Vec<CodeBlock>,
    /// One entry for every image that stayed, in order.
    pub images: Vec<PromptImage>,
}

/// Apply the passes to `markup`, the markup of a Markdown message with its formulas back in
/// place.
pub fn apply(markup: &str, urls: &dyn ImageUrlCheck) -> Passed {
    let mut walk = Walk {
        out: String::with_capacity(markup.len() + markup.len() / 8),
        stack: Vec::new(),
        skip_depth: 0,
        live_links: 0,
        pre: None,
        code_blocks: Vec::new(),
        images: Vec::new(),
        urls,
    };
    for token in html::tokens(markup) {
        match token {
            Token::Text(text) => walk.text(text),
            Token::Start(tag) => walk.start(&tag),
            Token::End(tag) => walk.end(&tag.name),
            Token::Other => {}
        }
    }
    while !walk.stack.is_empty() {
        walk.close_top();
    }
    Passed {
        html: walk.out,
        code_blocks: walk.code_blocks,
        images: walk.images,
    }
}

/// Write the toolbar that follows a code block, and close the container around it. The copy
/// button is added later by the page, because its text comes from the translations.
pub(crate) fn push_code_toolbar(out: &mut String, language: &str) {
    out.push_str("<div class=\"code-toolbar\">");
    if language != "text" {
        out.push_str("<span class=\"language-label\">");
        out.push_str(&language.to_ascii_uppercase());
        out.push_str("</span>");
    }
    out.push_str("</div></div>");
}

/// The start of the container that wraps a `<pre>`.
pub(crate) const CODE_CONTAINER_OPEN: &str = "<div class=\"code-block-container\">";

enum Kind {
    Plain,
    /// An anchor that stays.
    Link,
    /// An anchor that is taken out. Its end tag goes with it.
    RemovedLink,
    /// The `<pre>` that has a container and a toolbar.
    Code,
}

struct Open {
    name: String,
    kind: Kind,
    /// Text inside is skipped by the strike rule.
    skips_strike: bool,
}

struct CodeState {
    text: String,
    language: Option<String>,
}

struct Walk<'a> {
    out: String,
    stack: Vec<Open>,
    skip_depth: usize,
    live_links: usize,
    pre: Option<CodeState>,
    code_blocks: Vec<CodeBlock>,
    images: Vec<PromptImage>,
    urls: &'a dyn ImageUrlCheck,
}

impl Walk<'_> {
    /// A run of text, as the markup has it. The rule for `~~` reads the references as they are
    /// written, which is the same as reading what they stand for: no reference holds a `~` or a
    /// line feed in the output of the formatter, and a reference is never cut in the middle.
    fn text(&mut self, raw: &str) {
        if let Some(pre) = self.pre.as_mut() {
            pre.text.push_str(&unescape(&parser_newlines(raw)));
        }
        if self.skip_depth > 0 {
            escape_text_keeping_references_into(&mut self.out, raw);
            return;
        }
        for piece in strike::split(raw) {
            match piece {
                Piece::Text(plain) => escape_text_keeping_references_into(&mut self.out, plain),
                Piece::Deleted(word) => {
                    self.out.push_str("<del>");
                    escape_text_keeping_references_into(&mut self.out, word);
                    self.out.push_str("</del>");
                }
            }
        }
    }

    fn start(&mut self, tag: &StartTag<'_>) {
        if !is_allowed(tag) {
            return;
        }
        match tag.name.as_ref() {
            "a" if tag.attr("href").is_some() => self.anchor(tag),
            "img" if tag.attr("src").is_some() => self.image(tag),
            "pre" if self.pre.is_none() => {
                self.out.push_str(CODE_CONTAINER_OPEN);
                self.pre = Some(CodeState {
                    text: String::new(),
                    language: None,
                });
                self.open(tag, Kind::Code, &[]);
            }
            name => {
                if name == "code"
                    && let Some(pre) = self.pre.as_mut()
                    && pre.language.is_none()
                {
                    let class = tag.attr("class").unwrap_or("");
                    pre.language = Some(code_language(class).to_owned());
                }
                self.open(tag, Kind::Plain, &[]);
            }
        }
    }

    fn anchor(&mut self, tag: &StartTag<'_>) {
        let href = tag.attr("href").unwrap_or("");
        match classify_prompt_link(href) {
            LinkKind::Text => self.stack.push(Open {
                name: "a".to_owned(),
                kind: Kind::RemovedLink,
                skips_strike: false,
            }),
            LinkKind::Keep => {
                self.live_links += 1;
                self.open(tag, Kind::Link, &[]);
            }
            LinkKind::NewTab => {
                self.live_links += 1;
                self.open(
                    tag,
                    Kind::Link,
                    &[("target", "_blank"), ("rel", "noopener noreferrer")],
                );
            }
        }
    }

    fn image(&mut self, tag: &StartTag<'_>) {
        let src = tag.attr("src").unwrap_or("");
        let alt = tag.attr("alt").unwrap_or("");
        match classify_prompt_image(src, self.urls) {
            ImageKind::Keep => {
                self.images.push(PromptImage {
                    src: src.to_owned(),
                    alt: alt.to_owned(),
                    zoomable: self.live_links == 0,
                });
                write_start(&mut self.out, "img", &tag.attrs, &[]);
            }
            ImageKind::Drop => escape_text_into(&mut self.out, alt),
        }
    }

    /// Write a start tag and, for an element with content, remember that it is open.
    fn open(&mut self, tag: &StartTag<'_>, kind: Kind, extra: &[(&str, &str)]) {
        let name = tag.name.as_ref();
        write_start(&mut self.out, name, &tag.attrs, extra);
        if html::is_void(name) {
            return;
        }
        let skips_strike = matches!(name, "pre" | "code")
            || tag
                .attr("class")
                .is_some_and(|class| class.split(is_class_space).any(|token| token == MATH_CLASS));
        if skips_strike {
            self.skip_depth += 1;
        }
        self.stack.push(Open {
            name: name.to_owned(),
            kind,
            skips_strike,
        });
    }

    fn end(&mut self, name: &str) {
        let Some(found) = self.stack.iter().rposition(|open| open.name == name) else {
            return;
        };
        while self.stack.len() > found {
            self.close_top();
        }
    }

    fn close_top(&mut self) {
        let Some(open) = self.stack.pop() else {
            return;
        };
        if open.skips_strike {
            self.skip_depth -= 1;
        }
        match open.kind {
            Kind::RemovedLink => {}
            Kind::Link => {
                self.live_links -= 1;
                self.out.push_str("</a>");
            }
            Kind::Plain => {
                self.out.push_str("</");
                self.out.push_str(&open.name);
                self.out.push('>');
            }
            Kind::Code => {
                self.out.push_str("</pre>");
                let pre = self.pre.take().unwrap_or(CodeState {
                    text: String::new(),
                    language: None,
                });
                let language = pre.language.unwrap_or_else(|| "text".to_owned());
                push_code_toolbar(&mut self.out, &language);
                self.code_blocks.push(CodeBlock {
                    language,
                    text: pre.text,
                });
            }
        }
    }
}

/// The text as the HTML parser reads it: a carriage return, alone or before a line feed, is one
/// line feed. A reference to U+000D is read after that, so it keeps its carriage return.
fn parser_newlines(raw: &str) -> Cow<'_, str> {
    if raw.contains('\r') {
        Cow::Owned(raw.replace("\r\n", "\n").replace('\r', "\n"))
    } else {
        Cow::Borrowed(raw)
    }
}

fn is_class_space(ch: char) -> bool {
    matches!(ch, '\t' | '\n' | '\u{c}' | '\r' | ' ')
}

/// Whether the element and its attributes may appear in the output.
fn is_allowed(tag: &StartTag<'_>) -> bool {
    match tag.name.as_ref() {
        "a" | "blockquote" | "br" | "code" | "del" | "em" | "h1" | "h2" | "h3" | "h4" | "h5"
        | "h6" | "hr" | "img" | "li" | "ol" | "p" | "pre" | "strong" | "table" | "tbody" | "td"
        | "th" | "thead" | "tr" | "ul" => true,
        "input" => tag.attr("type") == Some("checkbox"),
        "span" => tag.attr("class") == Some(MATH_CLASS),
        _ => false,
    }
}

/// Whether an attribute with this value may appear in the output. The values that the formatter
/// writes are a few fixed shapes, so a value of another shape is dropped with its attribute.
fn is_allowed_attribute(element: &str, attribute: &str, value: &str) -> bool {
    match (element, attribute) {
        ("a", "href" | "title") | ("img", "src" | "alt" | "title") => true,
        ("code", "class") => value.starts_with("language-"),
        ("span", "class") => value == MATH_CLASS,
        ("ol", "start") => !value.is_empty() && value.bytes().all(|byte| byte.is_ascii_digit()),
        ("th" | "td", "align") => matches!(value, "left" | "right" | "center"),
        ("input", "type") => value == "checkbox",
        ("input", "checked" | "disabled") => true,
        _ => false,
    }
}

fn write_start(out: &mut String, name: &str, attrs: &[Attr<'_>], extra: &[(&str, &str)]) {
    out.push('<');
    out.push_str(name);
    for attr in attrs {
        if is_allowed_attribute(name, &attr.name, &attr.value) {
            push_attribute(out, &attr.name, &attr.value);
        }
    }
    for (attribute, value) in extra {
        push_attribute(out, attribute, value);
    }
    out.push('>');
}

fn push_attribute(out: &mut String, name: &str, value: &str) {
    out.push(' ');
    out.push_str(name);
    out.push_str("=\"");
    escape_attribute_into(out, value);
    out.push('"');
}

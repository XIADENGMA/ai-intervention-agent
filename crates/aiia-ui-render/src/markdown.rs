//! Markdown to markup with the rules of the page.
//!
//! The old page configured `marked` in `app.js` and `multi_task.js`: tables, strike, task
//! lists, autolinks, a line break for every newline, CJK-friendly emphasis, and raw HTML shown
//! as text. This module sets `comrak` up the same way. `comrak` has no switch for raw HTML as
//! text, so two steps do it.
//!
//! The pre-pass keeps a line that starts with a tag out of the reach of the HTML blocks of
//! CommonMark. `marked` had its block tokenizer for HTML turned off, so such a line was an
//! ordinary paragraph line whose Markdown still worked, and only a few kinds of line ended the
//! paragraph before it. The tree pass then turns every tag that `comrak` found into text, and
//! `<br>` into a line break.

use std::cell::RefCell;

use comrak::nodes::{Ast, AstNode, NodeValue};
use comrak::{Arena, Options, format_html, parse_document};

use crate::jstext;

/// The block-level tag names of the HTML block rule of CommonMark, which `marked` shares.
const BLOCK_TAGS: &[&str] = &[
    "address",
    "article",
    "aside",
    "base",
    "basefont",
    "blockquote",
    "body",
    "caption",
    "center",
    "col",
    "colgroup",
    "dd",
    "details",
    "dialog",
    "dir",
    "div",
    "dl",
    "dt",
    "fieldset",
    "figcaption",
    "figure",
    "footer",
    "form",
    "frame",
    "frameset",
    "h1",
    "h2",
    "h3",
    "h4",
    "h5",
    "h6",
    "head",
    "header",
    "hr",
    "html",
    "iframe",
    "legend",
    "li",
    "link",
    "main",
    "menu",
    "menuitem",
    "meta",
    "nav",
    "noframes",
    "ol",
    "optgroup",
    "option",
    "p",
    "param",
    "search",
    "section",
    "summary",
    "table",
    "tbody",
    "td",
    "tfoot",
    "th",
    "thead",
    "title",
    "tr",
    "track",
    "ul",
];

/// Parse `text` and write the markup of the page. Raw HTML in `text` comes out as text.
pub(crate) fn to_html(text: &str) -> String {
    let marker = unused_private_use(text);
    let prepared = prepass(text, marker);
    let options = options();
    let arena = Arena::new();
    let root = parse_document(&arena, &prepared, &options);
    tree_pass(&arena, root, marker);
    let mut html = String::new();
    format_html(root, &options, &mut html).expect("writing to a String never fails");
    html
}

fn options() -> Options<'static> {
    let mut options = Options::default();
    options.extension.table = true;
    options.extension.strikethrough = true;
    options.extension.tasklist = true;
    options.extension.autolink = true;
    options.extension.cjk_friendly_emphasis = true;
    options.render.hardbreaks = true;
    // The passes of the page judge every destination with the rules of the old page. With this
    // off the formatter would blank the `data:` images that the old page showed.
    options.render.r#unsafe = true;
    options
}

/// A private use character that `text` does not hold, so that a marker is never mistaken for
/// a character of the message. `None` when the text holds all 6,400 of them.
fn unused_private_use(text: &str) -> Option<char> {
    const FIRST: u32 = 0xE000;
    const COUNT: usize = 0xF8FF - 0xE000 + 1;
    let mut seen = vec![false; COUNT];
    for ch in text.chars() {
        let slot = (ch as u32)
            .checked_sub(FIRST)
            .and_then(|offset| seen.get_mut(offset as usize));
        if let Some(slot) = slot {
            *slot = true;
        }
    }
    let free = seen.iter().position(|taken| !taken)?;
    char::from_u32(FIRST + u32::try_from(free).ok()?)
}

/// Put `marker` in front of every line that starts a tag, and end the paragraph before a line
/// that `marked` ended it for. Line ends become `\n` first, as `marked` did.
fn prepass(text: &str, marker: Option<char>) -> String {
    let text = if text.contains('\r') {
        text.replace("\r\n", "\n").replace('\r', "\n")
    } else {
        text.to_owned()
    };
    let Some(marker) = marker else {
        return text;
    };
    let mut out = String::with_capacity(text.len() + 16);
    let mut fence: Option<(char, usize)> = None;
    let mut previous_blank = true;
    for line in text.split_inclusive('\n') {
        let body = line.strip_suffix('\n').unwrap_or(line);
        let trimmed = body.trim_start_matches(' ');
        let indent = body.len() - trimmed.len();
        if let Some((fence_char, length)) = fence {
            let run = trimmed.chars().take_while(|ch| *ch == fence_char).count();
            let rest = trimmed.get(run..).unwrap_or("");
            if indent <= 3 && run >= length && rest.trim_matches([' ', '\t']).is_empty() {
                fence = None;
            }
            out.push_str(line);
            previous_blank = false;
            continue;
        }
        if indent <= 3 {
            if let Some(opened) = fence_start(trimmed) {
                fence = Some(opened);
                out.push_str(line);
                previous_blank = false;
                continue;
            }
            if starts_tag(trimmed) {
                if !previous_blank && interrupts_paragraph(trimmed) {
                    out.push('\n');
                }
                out.push_str(&body[..indent]);
                out.push(marker);
                out.push_str(trimmed);
                if line.ends_with('\n') {
                    out.push('\n');
                }
                previous_blank = false;
                continue;
            }
        }
        previous_blank = jstext::trim(body).is_empty();
        out.push_str(line);
    }
    out
}

/// The character and the length of the code fence that a line opens. The info string of a
/// backtick fence cannot hold a backtick.
fn fence_start(trimmed: &str) -> Option<(char, usize)> {
    let first = trimmed
        .chars()
        .next()
        .filter(|ch| matches!(ch, '`' | '~'))?;
    let run = trimmed.chars().take_while(|ch| *ch == first).count();
    let info = trimmed.get(run..).unwrap_or("");
    (run >= 3 && !(first == '`' && info.contains('`'))).then_some((first, run))
}

/// Whether the line starts a tag, a comment, a declaration, a processing instruction or a CDATA
/// section, which is where CommonMark would start an HTML block.
fn starts_tag(trimmed: &str) -> bool {
    let lower = trimmed.to_ascii_lowercase();
    if lower.starts_with("<!--") || lower.starts_with("<?") || lower.starts_with("<![cdata[") {
        return true;
    }
    if let Some(rest) = lower.strip_prefix("<!") {
        return rest
            .bytes()
            .next()
            .is_some_and(|byte| byte.is_ascii_alphabetic());
    }
    let Some(rest) = lower.strip_prefix("</").or_else(|| lower.strip_prefix('<')) else {
        return false;
    };
    let name_length = rest
        .bytes()
        .take_while(|byte| byte.is_ascii_alphanumeric() || *byte == b'-')
        .count();
    if !rest
        .bytes()
        .next()
        .is_some_and(|byte| byte.is_ascii_alphabetic())
    {
        return false;
    }
    rest.get(name_length..)
        .and_then(|after| after.chars().next())
        .is_none_or(|next| next.is_whitespace() || next == '>' || next == '/')
}

/// The lines that `marked` does not continue a paragraph with: the start conditions of the
/// first six kinds of HTML block.
fn interrupts_paragraph(trimmed: &str) -> bool {
    let lower = trimmed.to_ascii_lowercase();
    if lower.starts_with("<!--") || lower.starts_with("<?") || lower.starts_with("<![cdata[") {
        return true;
    }
    if let Some(rest) = lower.strip_prefix("<!")
        && rest
            .bytes()
            .next()
            .is_some_and(|byte| byte.is_ascii_alphabetic())
    {
        return true;
    }
    for raw in ["<script", "<pre", "<style", "<textarea"] {
        if let Some(rest) = lower.strip_prefix(raw)
            && rest
                .chars()
                .next()
                .is_none_or(|next| next.is_whitespace() || next == '>')
        {
            return true;
        }
    }
    let Some(rest) = lower.strip_prefix("</").or_else(|| lower.strip_prefix('<')) else {
        return false;
    };
    let name_length = rest.bytes().take_while(u8::is_ascii_alphanumeric).count();
    let name = rest.get(..name_length).unwrap_or("");
    if !BLOCK_TAGS.contains(&name) {
        return false;
    }
    let after = rest.get(name_length..).unwrap_or("");
    after.is_empty() || after.starts_with([' ', '>']) || after.starts_with("/>")
}

/// What to do with a node of the tree.
enum Edit {
    /// An HTML block becomes a paragraph of text lines.
    Block(String),
    /// A tag in a paragraph becomes text, or markup for a line break for `<br>`.
    Inline(String),
    /// A text, a code span or a code block with the marker taken out.
    Text(String),
    Code(String),
    CodeBlock(String),
}

/// Turn the HTML that `comrak` found into text, and take the markers out.
fn tree_pass<'a>(arena: &'a Arena<'a>, root: &'a AstNode<'a>, marker: Option<char>) {
    let nodes: Vec<&AstNode<'_>> = root.descendants().collect();
    for node in nodes {
        let edit = match &node.data.borrow().value {
            NodeValue::HtmlBlock(block) => Edit::Block(block.literal.clone()),
            NodeValue::HtmlInline(tag) => Edit::Inline(tag.clone()),
            NodeValue::Text(text) if holds(text, marker) => Edit::Text(without(text, marker)),
            NodeValue::Code(code) if holds(&code.literal, marker) => {
                Edit::Code(without(&code.literal, marker))
            }
            NodeValue::CodeBlock(block) if holds(&block.literal, marker) => {
                Edit::CodeBlock(without(&block.literal, marker))
            }
            _ => continue,
        };
        match edit {
            Edit::Block(literal) => {
                node.data.borrow_mut().value = NodeValue::Paragraph;
                for (index, line) in literal.trim_end_matches('\n').split('\n').enumerate() {
                    if index > 0 {
                        node.append(new_node(arena, NodeValue::LineBreak));
                    }
                    let shown = NodeValue::Text(without(line, marker).into());
                    node.append(new_node(arena, shown));
                }
            }
            Edit::Inline(tag) => {
                // A table cell cannot hold a `LineBreak` node, so the break is raw markup. The
                // alt text of an image is plain text, where the tag stays as it was written.
                let in_alt = node
                    .ancestors()
                    .any(|parent| matches!(parent.data.borrow().value, NodeValue::Image(_)));
                node.data.borrow_mut().value = if is_line_break(&tag) && !in_alt {
                    NodeValue::HtmlInline("<br />".to_owned())
                } else {
                    NodeValue::Text(tag.into())
                };
            }
            Edit::Text(text) => node.data.borrow_mut().value = NodeValue::Text(text.into()),
            Edit::Code(literal) => {
                if let NodeValue::Code(code) = &mut node.data.borrow_mut().value {
                    code.literal = literal;
                }
            }
            Edit::CodeBlock(literal) => {
                if let NodeValue::CodeBlock(block) = &mut node.data.borrow_mut().value {
                    block.literal = literal;
                }
            }
        }
    }
}

fn holds(text: &str, marker: Option<char>) -> bool {
    marker.is_some_and(|mark| text.contains(mark))
}

fn without(text: &str, marker: Option<char>) -> String {
    match marker {
        Some(mark) => text.replace(mark, ""),
        None => text.to_owned(),
    }
}

fn new_node<'a>(arena: &'a Arena<'a>, value: NodeValue) -> &'a AstNode<'a> {
    arena.alloc(AstNode::new(RefCell::new(Ast::new(value, (0, 0).into()))))
}

/// `<br>`, `<br/>` and `<br />` in any case: the pattern `^<br\s*\/?>$` of the old page, whose
/// `\s` is the space set of JavaScript.
fn is_line_break(tag: &str) -> bool {
    if !tag
        .get(..3)
        .is_some_and(|head| head.eq_ignore_ascii_case("<br"))
    {
        return false;
    }
    let Some(inner) = tag.get(3..).and_then(|rest| rest.strip_suffix('>')) else {
        return false;
    };
    let inner = inner.strip_suffix('/').unwrap_or(inner);
    inner.chars().all(jstext::is_space)
}

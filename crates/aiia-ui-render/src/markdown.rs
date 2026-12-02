//! Markdown to markup with the rules of the page.
//!
//! The old page configured `marked` in `app.js` and `multi_task.js`: tables, strike, task
//! lists, autolinks, a line break for every newline, CJK-friendly emphasis, and raw HTML shown
//! as text. This module sets `comrak` up the same way. `comrak` has no switch for raw HTML as
//! text, so two steps do it. The pre-pass (see `prepass`) keeps a line that starts with a tag
//! out of the HTML blocks of CommonMark. The tree pass here turns every tag that `comrak` found
//! into text, and `<br>` into a line break.

use std::cell::RefCell;

use comrak::nodes::{Ast, AstNode, NodeValue};
use comrak::{Arena, Options, format_html, parse_document};

use crate::{jstext, prepass};

/// Parse `text` and write the markup of the page. Raw HTML in `text` comes out as text.
pub(crate) fn to_html(text: &str) -> String {
    let marker = prepass::unused_private_use(text);
    let mut prepared = prepass::run(text, marker);
    // The parser misses a block that ends the text without a line end: `[a]: <x y>` is no
    // definition and `- 1.` is no nested list. The text with a final line end gives the tree
    // that `marked` gives for both.
    if !prepared.ends_with('\n') {
        prepared.push('\n');
    }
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
    // Task items follow the rule of `marked`, which the tree pass applies: `comrak` puts the
    // checkbox before the paragraph of a loose item, and `marked` put it inside.
    options.extension.tasklist = false;
    options.extension.autolink = true;
    options.extension.cjk_friendly_emphasis = true;
    options.render.hardbreaks = true;
    // The passes of the page judge every destination with the rules of the old page. With this
    // off the formatter would blank the `data:` images that the old page showed.
    options.render.r#unsafe = true;
    options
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
    /// A list item may start with a task box.
    Item,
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
            NodeValue::CodeBlock(block) => {
                Edit::CodeBlock(code_text(&without(&block.literal, marker)))
            }
            NodeValue::Item(_) => Edit::Item,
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
            Edit::Item => start_task(arena, node),
        }
    }
}

/// The task box of a list item: `[ ] `, `[x] ` or `[X] ` at the start of its text, which
/// `marked` turned into a checkbox followed by one space. The box goes inside the first
/// paragraph, so a loose item keeps it on the line of its text.
fn start_task<'a>(arena: &'a Arena<'a>, item: &'a AstNode<'a>) {
    let Some(paragraph) = item.first_child() else {
        return;
    };
    if !matches!(paragraph.data.borrow().value, NodeValue::Paragraph) {
        return;
    }
    let Some(first) = paragraph.first_child() else {
        return;
    };
    let (checked, rest) = {
        let data = first.data.borrow();
        let NodeValue::Text(literal) = &data.value else {
            return;
        };
        let Some((checked, rest)) = task_box(literal) else {
            return;
        };
        (checked, rest.to_owned())
    };
    first.data.borrow_mut().value = NodeValue::Text(rest.into());
    paragraph.prepend(new_node(arena, NodeValue::Text(" ".into())));
    let checkbox = if checked {
        "<input type=\"checkbox\" checked=\"\" disabled=\"\" />"
    } else {
        "<input type=\"checkbox\" disabled=\"\" />"
    };
    paragraph.prepend(new_node(arena, NodeValue::HtmlInline(checkbox.to_owned())));
}

/// Whether the text starts with a task box, whether it is checked, and the text after the box
/// and the spaces that follow it.
fn task_box(text: &str) -> Option<(bool, &str)> {
    let inner = text.strip_prefix('[')?;
    let mark = inner.chars().next()?;
    let checked = match mark {
        ' ' => false,
        'x' | 'X' => true,
        _ => return None,
    };
    let rest = inner.get(1..)?.strip_prefix("] ")?;
    Some((checked, rest.trim_start_matches(' ')))
}

/// The text of a code block as `marked` wrote it. An empty block has no text and no line end.
/// Any other block ends with one line end, and a blank last line is dropped to make it so, where
/// CommonMark keeps it. The copy button copies this text, so the end of the block must match.
fn code_text(literal: &str) -> String {
    let content = literal.strip_suffix('\n').unwrap_or(literal);
    if content.is_empty() {
        return String::new();
    }
    let mut text = content.strip_suffix('\n').unwrap_or(content).to_owned();
    text.push('\n');
    text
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

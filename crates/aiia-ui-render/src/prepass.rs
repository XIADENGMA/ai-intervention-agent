//! The pass over the Markdown text that keeps raw HTML out of the HTML blocks of CommonMark.
//!
//! `marked` had its block tokenizer for HTML turned off by the page. A line that starts with a
//! tag was an ordinary line of a paragraph, and the Markdown inside it still worked. Only a few
//! kinds of line ended a paragraph before it, and a list item took such a line in as text. This
//! pass reproduces that for `comrak`, which has no switch for it: it puts a marker character in
//! front of the tag, so the line is not an HTML block, and it ends the paragraph where `marked`
//! did. The marker is taken out of the tree again in `markdown::tree_pass`.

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

/// A private use character that `text` does not hold, so that a marker is never mistaken for
/// a character of the message. `None` when the text holds all 6,400 of them.
pub(crate) fn unused_private_use(text: &str) -> Option<char> {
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
/// that `marked` ended it for. Line ends become `\n` first, as `marked` did. Without a marker
/// the text only gets the new line ends, and the tree pass makes text of the HTML blocks.
pub(crate) fn run(text: &str, marker: Option<char>) -> String {
    let text = if text.contains('\r') {
        text.replace("\r\n", "\n").replace('\r', "\n")
    } else {
        text.to_owned()
    };
    let Some(marker) = marker else {
        return text;
    };
    let mut out = String::with_capacity(text.len() + text.len() / 16 + 16);
    let mut state = State {
        fence: None,
        previous_blank: true,
        html_only: false,
        item_width: None,
    };
    for line in text.split_inclusive('\n') {
        state.line(line, marker, &mut out);
    }
    out
}

fn push_line_end(line: &str, out: &mut String) {
    if line.ends_with('\n') {
        out.push('\n');
    }
}

struct Fence {
    ch: char,
    length: usize,
}

struct State {
    /// The code fence that the last lines are inside of.
    fence: Option<Fence>,
    previous_blank: bool,
    /// Whether the paragraph in progress holds a line that is only a tag.
    html_only: bool,
    /// The column where the text of the latest top-level list item starts. A line that is
    /// indented at least this far belongs to the item.
    item_width: Option<usize>,
}

impl State {
    fn line(&mut self, line: &str, marker: char, out: &mut String) {
        let body = line.strip_suffix('\n').unwrap_or(line);
        let prefix = container_prefix(body);
        let rest = body.get(prefix.end..).unwrap_or("");
        let content = rest.trim_start_matches(' ');
        let indent = rest.len() - content.len();
        if let Some(open) = &self.fence {
            if closes(open, content) {
                self.fence = None;
            }
            out.push_str(line);
            self.previous_blank = false;
            self.html_only = false;
            return;
        }
        // A bare list marker is text when it follows a paragraph line, so it is not a blank
        // line for the rule that ends a paragraph before a tag.
        if content.trim_end_matches([' ', '\t']).is_empty() && prefix.list_content.is_none() {
            out.push_str(line);
            self.previous_blank = true;
            self.html_only = false;
            return;
        }
        let line_indent = body.len() - body.trim_start_matches(' ').len();
        if prefix.list_content.is_some() {
            self.item_width = prefix.list_content;
        } else if self.previous_blank
            && prefix.quotes == 0
            && self.item_width.is_some_and(|width| line_indent < width)
        {
            self.item_width = None;
        }
        let plain = prefix.quotes == 0 && prefix.list_content.is_none();
        let relative = match self.item_width {
            Some(width) if plain && line_indent >= width => line_indent - width,
            _ => indent,
        };
        let was_blank = std::mem::replace(&mut self.previous_blank, false);
        if relative > 3 {
            out.push_str(line);
            return;
        }
        if let Some(opened) = fence_start(content) {
            self.fence = Some(opened);
            self.html_only = false;
            out.push_str(line);
            return;
        }
        let markers = body.get(..prefix.end).unwrap_or("");
        if self.html_only
            && let Some(rule) = underline(content)
        {
            // `marked` never made a heading of a paragraph that holds a line of only a tag.
            self.html_only = false;
            if rule == Underline::Break {
                out.push_str(markers.trim_end());
                out.push('\n');
                out.push_str(line);
            } else {
                out.push_str(body.get(..prefix.end + indent).unwrap_or(""));
                out.push(marker);
                out.push_str(content);
                push_line_end(line, out);
            }
            return;
        }
        if !starts_tag(content) {
            out.push_str(line);
            return;
        }
        if !was_blank && self.interrupts(&prefix, content, line_indent) {
            out.push_str(markers.trim_end());
            out.push('\n');
            self.html_only = false;
        }
        self.html_only |= is_only_a_tag(content);
        out.push_str(body.get(..prefix.end + indent).unwrap_or(""));
        out.push(marker);
        out.push_str(content);
        push_line_end(line, out);
    }

    /// Whether `marked` ended the paragraph, the quote or the list item before this line. A line
    /// that is indented as far as the text of a list item belongs to the item, which reads it as
    /// text. A line with less indentation ends the item when it starts HTML, in any case. The
    /// test for a paragraph or a quote reads the names of tags in lower case only.
    fn interrupts(&self, prefix: &Prefix, content: &str, line_indent: usize) -> bool {
        if prefix.list_content.is_some() {
            return false;
        }
        if prefix.quotes == 0
            && let Some(width) = self.item_width
        {
            return line_indent < width && interrupts_paragraph(content, true);
        }
        interrupts_paragraph(content, false)
    }
}

/// The container markers at the start of a line: quote markers and list markers.
struct Prefix {
    /// Bytes taken by the markers and the blanks after them.
    end: usize,
    quotes: usize,
    /// The column of the text after the last list marker.
    list_content: Option<usize>,
}

fn container_prefix(body: &str) -> Prefix {
    let bytes = body.as_bytes();
    let mut prefix = Prefix {
        end: 0,
        quotes: 0,
        list_content: None,
    };
    loop {
        let from = prefix.end;
        let spaces = bytes
            .get(from..)
            .unwrap_or_default()
            .iter()
            .take_while(|byte| **byte == b' ')
            .count();
        if spaces > 3 {
            break;
        }
        let start = from + spaces;
        let marker_end = match bytes.get(start) {
            Some(b'>') => {
                prefix.quotes += 1;
                prefix.end = start + 1 + usize::from(bytes.get(start + 1) == Some(&b' '));
                continue;
            }
            Some(b'-' | b'+' | b'*') => start + 1,
            Some(digit) if digit.is_ascii_digit() => {
                let digits = bytes
                    .get(start..)
                    .unwrap_or_default()
                    .iter()
                    .take_while(|byte| byte.is_ascii_digit())
                    .count();
                let end = start + digits;
                if digits > 9 || !matches!(bytes.get(end), Some(b'.' | b')')) {
                    break;
                }
                end + 1
            }
            _ => break,
        };
        let Some(content) = after_list_marker(bytes, marker_end) else {
            break;
        };
        prefix.end = content;
        prefix.list_content = Some(content);
    }
    prefix
}

/// Where the text of a list item starts, when a list marker ends at `at`. A marker needs a
/// blank after it, or the end of the line. Five blanks or more start a code block, so the item
/// text then starts after the first of them.
fn after_list_marker(bytes: &[u8], at: usize) -> Option<usize> {
    match bytes.get(at) {
        None => Some(at),
        Some(b'\t') => Some(at + 1),
        Some(b' ') => {
            let spaces = bytes
                .get(at..)
                .unwrap_or_default()
                .iter()
                .take_while(|byte| **byte == b' ')
                .count();
            Some(if spaces > 4 { at + 1 } else { at + spaces })
        }
        Some(_) => None,
    }
}

/// The character and the length of the code fence that a line opens. The info string of a
/// backtick fence cannot hold a backtick.
fn fence_start(content: &str) -> Option<Fence> {
    let ch = content
        .chars()
        .next()
        .filter(|ch| matches!(ch, '`' | '~'))?;
    let length = content.chars().take_while(|same| *same == ch).count();
    let info = content.get(length..).unwrap_or("");
    (length >= 3 && !(ch == '`' && info.contains('`'))).then_some(Fence { ch, length })
}

/// What a setext underline would be to `marked` after a line of only a tag.
#[derive(PartialEq, Eq)]
enum Underline {
    /// Three dashes or more are a thematic break.
    Break,
    /// Anything else is text that continues the paragraph.
    Text,
}

fn underline(content: &str) -> Option<Underline> {
    let rule = content.trim_end_matches(' ');
    let ch = rule.chars().next().filter(|ch| matches!(ch, '=' | '-'))?;
    if !rule.chars().all(|same| same == ch) {
        return None;
    }
    Some(if ch == '-' && rule.len() >= 3 {
        Underline::Break
    } else {
        Underline::Text
    })
}

/// Whether the first `>` of the line is its last character, which is the shape of a line that
/// `marked` kept out of a setext heading.
fn is_only_a_tag(content: &str) -> bool {
    content.starts_with('<')
        && content
            .find('>')
            .is_some_and(|at| at > 1 && at + 1 == content.len())
}

fn closes(open: &Fence, content: &str) -> bool {
    let run = content.chars().take_while(|ch| *ch == open.ch).count();
    run >= open.length
        && content
            .get(run..)
            .unwrap_or("")
            .trim_matches([' ', '\t'])
            .is_empty()
}

/// Whether the line starts a tag, a comment, a declaration, a processing instruction or a CDATA
/// section, which is where CommonMark would start an HTML block.
fn starts_tag(content: &str) -> bool {
    let lower = content.to_ascii_lowercase();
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
    if !rest
        .bytes()
        .next()
        .is_some_and(|byte| byte.is_ascii_alphabetic())
    {
        return false;
    }
    let name_length = rest
        .bytes()
        .take_while(|byte| byte.is_ascii_alphanumeric() || *byte == b'-')
        .count();
    rest.get(name_length..)
        .and_then(|after| after.chars().next())
        .is_none_or(|next| next.is_whitespace() || next == '>' || next == '/')
}

/// The lines that `marked` does not continue a paragraph with: the start conditions of the
/// first six kinds of HTML block. `ignore_case` is the test that ends a list item. The test of
/// a paragraph has no such flag in `marked`, so `<DIV>` and `<![cdata[` do not end one there.
fn interrupts_paragraph(content: &str, ignore_case: bool) -> bool {
    let folded;
    let line = if ignore_case {
        folded = content.to_ascii_lowercase();
        folded.as_str()
    } else {
        content
    };
    let cdata = if ignore_case {
        "<![cdata["
    } else {
        "<![CDATA["
    };
    if line.starts_with("<!--") || line.starts_with("<?") || line.starts_with(cdata) {
        return true;
    }
    if let Some(rest) = line.strip_prefix("<!")
        && rest
            .bytes()
            .next()
            .is_some_and(|byte| byte.is_ascii_alphabetic())
    {
        return true;
    }
    for raw in ["<script", "<pre", "<style", "<textarea"] {
        if let Some(rest) = line.strip_prefix(raw)
            && rest
                .chars()
                .next()
                .is_none_or(|next| jstext::is_space(next) || next == '>')
        {
            return true;
        }
    }
    let Some(rest) = line.strip_prefix("</").or_else(|| line.strip_prefix('<')) else {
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

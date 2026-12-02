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
        paragraph: false,
        plain_paragraph: false,
        definitions_only: false,
        html_only: false,
        item_width: None,
    };
    let lines: Vec<&str> = text.split_inclusive('\n').collect();
    for (at, line) in lines.iter().enumerate() {
        state.line(line, lines.get(at + 1).copied(), marker, &mut out);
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
    /// The quotes and list items that the fence was opened in.
    containers: Vec<Container>,
    /// Whether one of them is a quote, which a blank line ends.
    has_quote: bool,
    /// The blanks that `marked` keeps before the lines of an indented tilde fence and that the
    /// parser takes off. They are added to each line so that the parser takes off those.
    pad: usize,
}

/// What a line has to continue to stay inside a container.
#[derive(Clone, Copy)]
enum Container {
    Quote,
    /// A list item, with the width of its marker and the blanks after it.
    Item(usize),
}

struct State {
    /// The code fence that the last lines are inside of.
    fence: Option<Fence>,
    previous_blank: bool,
    /// Whether the last line was a line of a paragraph, which a line with less indentation
    /// continues. A blank line, a rule, a heading and a fence are not.
    paragraph: bool,
    /// Whether that paragraph has no container around it: no quote, no list item.
    plain_paragraph: bool,
    /// Whether the lines of the paragraph in progress are all link definitions.
    definitions_only: bool,
    /// Whether the paragraph in progress holds a line that is only a tag.
    html_only: bool,
    /// The column where the text of the latest top-level list item starts. A line that is
    /// indented at least this far belongs to the item.
    item_width: Option<usize>,
}

impl State {
    fn line(&mut self, line: &str, next: Option<&str>, marker: char, out: &mut String) {
        let body = line.strip_suffix('\n').unwrap_or(line);
        let mut prefix = container_prefix(body);
        if self.paragraph && self.plain_paragraph && is_barred_marker(&prefix, body) {
            // In the middle of a paragraph this line is text, as it is for `marked`.
            prefix = Prefix::none();
        }
        let rest = body.get(prefix.end..).unwrap_or("");
        let content = rest.trim_start_matches([' ', '\t']);
        let blanks = rest.len() - content.len();
        let indent = blank_width(rest, prefix.end);
        if let Some(open) = &self.fence {
            if continues(open, body) {
                if closes(open, rest.trim_start_matches(' ')) {
                    self.fence = None;
                } else {
                    out.extend(std::iter::repeat_n(' ', open.pad));
                }
                out.push_str(line);
                self.previous_blank = false;
                self.paragraph = false;
                self.html_only = false;
                return;
            }
            // The quote or the list item that held the fence is over, and so is the fence.
            self.fence = None;
        }
        // A bare list marker is text when it follows a paragraph line, so it is not a blank
        // line for the rule that ends a paragraph before a tag.
        if content.trim_end_matches([' ', '\t']).is_empty() && prefix.list_content.is_none() {
            out.push_str(line);
            self.previous_blank = true;
            self.paragraph = false;
            self.html_only = false;
            return;
        }
        let line_indent = blank_width(body, 0);
        // The item that this line may end, for the test of the tags below.
        let item_before = self.item_width;
        if prefix.list_content.is_some() {
            self.item_width = prefix.list_content;
        } else if prefix.quotes == 0
            && !self.paragraph
            && self.item_width.is_some_and(|width| line_indent < width)
        {
            // Only a paragraph is continued by a line with less indentation.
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
        let was_paragraph = self.paragraph;
        let after_definitions = was_paragraph && self.definitions_only;
        self.definitions_only =
            is_definition(content) && (!self.paragraph || self.definitions_only);
        self.paragraph =
            !content.is_empty() && !is_thematic_break(content) && !is_atx_heading(content);
        self.plain_paragraph =
            self.paragraph && prefix.containers.is_empty() && self.item_width.is_none();
        if let Some(mut opened) = fence_start(content) {
            opened.containers.clone_from(&prefix.containers);
            if let Some(width) = self.item_width
                && plain
                && line_indent >= width
            {
                // A fence on a line that continues a list item is held by the item.
                opened.containers.push(Container::Item(width));
            }
            opened.has_quote = opened
                .containers
                .iter()
                .any(|container| matches!(container, Container::Quote));
            if opened.ch == '~' && opened.containers.is_empty() {
                opened.pad = line_indent;
            }
            self.paragraph = false;
            self.fence = Some(opened);
            self.html_only = false;
            out.push_str(line);
            return;
        }
        let markers = body.get(..prefix.end).unwrap_or("");
        if prefix.list_content.is_some() && !content.is_empty() {
            // A new list item starts a paragraph of its own, and no underline follows a marker.
            self.html_only = false;
        }
        if after_definitions
            && prefix.list_content.is_none()
            && underline(content) == Some(Underline::Break)
        {
            // `marked` takes the definitions out of the text, so no paragraph is left for the
            // dashes to underline.
            self.paragraph = false;
            self.html_only = false;
            out.push_str(body.get(..prefix.end + blanks).unwrap_or(""));
            out.push_str("***");
            push_line_end(line, out);
            return;
        }
        if self.html_only
            && content.is_empty()
            && prefix.list_content.is_some()
            && prefix.containers.len() == 1
            && item_before.is_none()
            && let Some(at) = markers.rfind('-')
            && markers
                .get(at + 1..)
                .is_some_and(|after| after.chars().all(|ch| matches!(ch, ' ' | '\t')))
        {
            // A lone dash under such a line is text to `marked`, and an underline to CommonMark.
            self.html_only = false;
            out.push_str(markers.get(..at).unwrap_or(""));
            out.push(marker);
            out.push_str(body.get(at..).unwrap_or(""));
            push_line_end(line, out);
            return;
        }
        if self.html_only
            && let Some(rule) = underline(content)
        {
            // `marked` never made a heading of a paragraph that holds a line of only a tag, or a
            // delimiter row.
            self.html_only = false;
            if rule == Underline::Break {
                // A thematic break needs no blank line before it, which would loosen a list.
                self.paragraph = false;
                out.push_str(body.get(..prefix.end + blanks).unwrap_or(""));
                out.push_str("***");
                push_line_end(line, out);
            } else {
                out.push_str(body.get(..prefix.end + blanks).unwrap_or(""));
                out.push(marker);
                out.push_str(content);
                push_line_end(line, out);
            }
            return;
        }
        let in_item = self.item_width.is_some_and(|width| line_indent >= width);
        if !was_blank
            && prefix.list_content.is_none()
            && !in_item
            && (self.html_only || is_only_a_tag(content))
            && next.is_some_and(|next| dashes_follow(&prefix, next))
        {
            // `marked` ended a paragraph that held a line of only a tag before the last line
            // above a line of dashes, so that this line was a heading or a paragraph of its own.
            out.push_str(markers.trim_end());
            out.push('\n');
            self.html_only = false;
        }
        if is_delimiter_row(content) && !was_paragraph {
            // Under a line of text it would be the delimiter row of a table.
            self.html_only = true;
        }
        if !starts_tag(content) {
            out.push_str(line);
            return;
        }
        if !was_blank && Self::interrupts(&prefix, content, line_indent, item_before) {
            out.push_str(markers.trim_end());
            out.push('\n');
            self.html_only = false;
            if prefix.quotes == 0 && prefix.list_content.is_none() {
                // The line ended the list item, if the paragraph was in one.
                self.item_width = None;
            }
        }
        self.html_only |= is_only_a_tag(content);
        out.push_str(body.get(..prefix.end + blanks).unwrap_or(""));
        out.push(marker);
        out.push_str(content);
        push_line_end(line, out);
    }

    /// Whether `marked` ended the paragraph, the quote or the list item before this line. A line
    /// that is indented as far as the text of a list item belongs to the item, which reads it as
    /// text. A line with less indentation ends the item when it starts HTML, in any case. The
    /// test for a paragraph or a quote reads the names of tags in lower case only.
    fn interrupts(
        prefix: &Prefix,
        content: &str,
        line_indent: usize,
        item_width: Option<usize>,
    ) -> bool {
        if prefix.list_content.is_some() {
            return false;
        }
        if prefix.quotes == 0
            && let Some(width) = item_width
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
    containers: Vec<Container>,
}

impl Prefix {
    /// A line that starts with no container marker.
    fn none() -> Self {
        Self {
            end: 0,
            quotes: 0,
            list_content: None,
            containers: Vec::new(),
        }
    }
}

/// Whether the line starts with a number that cannot start a list in the middle of a paragraph.
/// `marked` lets only `1.` and `1)` do that. What follows the number is text then.
fn is_barred_marker(prefix: &Prefix, body: &str) -> bool {
    if !matches!(prefix.containers.first(), Some(Container::Item(_))) {
        return false;
    }
    let text = body.trim_start_matches(' ');
    let digits = text.bytes().take_while(u8::is_ascii_digit).count();
    digits > 0 && text.get(..digits) != Some("1")
}

fn container_prefix(body: &str) -> Prefix {
    let bytes = body.as_bytes();
    let mut prefix = Prefix {
        end: 0,
        quotes: 0,
        list_content: None,
        containers: Vec::new(),
    };
    let mut not_break_until = 0;
    let mut not_break_mark = 0;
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
                prefix.containers.push(Container::Quote);
                prefix.end = start + 1 + usize::from(bytes.get(start + 1) == Some(&b' '));
                continue;
            }
            Some(&mark @ (b'-' | b'*')) => {
                // A scan that failed at some place fails there for every marker of the same
                // kind before it, so a line of `- - - -` is scanned once and not once per marker.
                if start >= not_break_until || mark != not_break_mark {
                    match thematic_break(bytes, start) {
                        Ok(()) => break,
                        Err(stopped) => {
                            not_break_until = stopped;
                            not_break_mark = mark;
                        }
                    }
                }
                start + 1
            }
            Some(b'+') => start + 1,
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
        prefix
            .containers
            .push(Container::Item(content.saturating_sub(from)));
    }
    prefix
}

/// Whether the line is only pipes, colons, dashes and blanks, with a pipe in it. That is the
/// delimiter row of a table, and `marked` kept such a line out of the text of a setext heading.
fn is_delimiter_row(content: &str) -> bool {
    content.contains('|')
        && content
            .chars()
            .all(|ch| matches!(ch, '|' | ':' | '-' | ' '))
}

/// Whether `content` is a line that defines a link: a label in brackets, a colon and then
/// something. The definitions that go over more than one line are not looked for.
fn is_definition(content: &str) -> bool {
    let Some(rest) = content.strip_prefix('[') else {
        return false;
    };
    let mut escaped = false;
    for (at, ch) in rest.char_indices() {
        match ch {
            '\\' if !escaped => {
                escaped = true;
                continue;
            }
            '[' if !escaped => return false,
            ']' if !escaped => {
                return rest
                    .get(at + 1..)
                    .and_then(|after| after.strip_prefix(':'))
                    .is_some_and(|after| !after.trim().is_empty());
            }
            _ => {}
        }
        escaped = false;
    }
    false
}

/// Whether `content` is an ATX heading: one to six `#` and then a blank or the end.
fn is_atx_heading(content: &str) -> bool {
    let hashes = content.bytes().take_while(|byte| *byte == b'#').count();
    (1..=6).contains(&hashes)
        && content
            .get(hashes..)
            .is_some_and(|after| after.is_empty() || after.starts_with([' ', '\t']))
}

/// Whether `text` holds three marks or more of `-`, `_` or `*`, the same one each time, and
/// blanks. Both parsers read that as a thematic break before they read a list marker.
fn is_thematic_break(text: &str) -> bool {
    thematic_break(text.as_bytes(), 0).is_ok()
}

/// Whether the bytes from `start` are a thematic break. When they are not, the error is the
/// place where the scan stopped: the first byte that does not belong, or the end.
fn thematic_break(bytes: &[u8], start: usize) -> Result<(), usize> {
    let rest = bytes.get(start..).unwrap_or_default();
    let mark = match rest.first() {
        Some(&mark) if matches!(mark, b'-' | b'_' | b'*') => mark,
        _ => return Err(start),
    };
    let mut count = 0;
    for (offset, byte) in rest.iter().enumerate() {
        if *byte == mark {
            count += 1;
        } else if !matches!(byte, b' ' | b'\t') {
            return Err(start + offset);
        }
    }
    if count >= 3 {
        Ok(())
    } else {
        Err(start + rest.len())
    }
}

/// How many columns and bytes the blanks at the start of `text` take, up to `limit` columns,
/// when `text` starts at `column`. A tab goes to the next multiple of four.
fn blanks(text: &str, column: usize, limit: usize) -> (usize, usize) {
    let mut at = column;
    let mut bytes = 0;
    for ch in text.chars() {
        if at - column >= limit {
            break;
        }
        match ch {
            ' ' => at += 1,
            '\t' => at += 4 - at % 4,
            _ => break,
        }
        bytes += 1;
    }
    (at - column, bytes)
}

fn blank_width(text: &str, column: usize) -> usize {
    blanks(text, column, usize::MAX).0
}

/// Whether `body` is still inside the containers that a code fence was opened in. The fence ends
/// with the quote or the list item that holds it, even when no closing fence came.
fn continues(fence: &Fence, body: &str) -> bool {
    if body.trim_matches([' ', '\t']).is_empty() {
        return !fence.has_quote;
    }
    let mut at = 0;
    for container in &fence.containers {
        let rest = body.get(at..).unwrap_or("");
        match container {
            Container::Quote => {
                let spaces = rest.bytes().take_while(|byte| *byte == b' ').count();
                if spaces > 3
                    || !rest
                        .get(spaces..)
                        .is_some_and(|after| after.starts_with('>'))
                {
                    return false;
                }
                at += spaces + 1;
                if body.as_bytes().get(at) == Some(&b' ') {
                    at += 1;
                }
            }
            Container::Item(width) => {
                let (columns, bytes) = blanks(rest, at, *width);
                if columns >= *width {
                    at += bytes;
                } else if rest.trim_matches([' ', '\t']).is_empty() {
                    at = body.len();
                } else {
                    return false;
                }
            }
        }
    }
    true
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
    (length >= 3 && !(ch == '`' && info.contains('`'))).then_some(Fence {
        ch,
        length,
        containers: Vec::new(),
        has_quote: false,
        pad: 0,
    })
}

/// What a setext underline would be to `marked` after a line of only a tag.
#[derive(PartialEq, Eq)]
enum Underline {
    /// Three dashes or more are a thematic break.
    Break,
    /// Anything else is text that continues the paragraph.
    Text,
}

/// Whether the next line is a line of dashes that belongs to the same quotes as the line before
/// it, which `marked` read as the delimiter row of a table when it looked for the end of a
/// paragraph.
fn dashes_follow(prefix: &Prefix, next: &str) -> bool {
    let body = next.strip_suffix('\n').unwrap_or(next);
    let after = container_prefix(body);
    if after.list_content.is_some() || after.quotes != prefix.quotes {
        return false;
    }
    let rest = body.get(after.end..).unwrap_or("");
    let rule = rest.trim_start_matches([' ', '\t']).trim_end_matches(' ');
    blank_width(rest, after.end) <= 3 && !rule.is_empty() && rule.bytes().all(|byte| byte == b'-')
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

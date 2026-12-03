//! Finding the image references of a prompt: `_find_refs` of `local_images.py` and what it calls.
//!
//! Python uses three regular expressions here, and the `regex` crate does not read them the way
//! `re` does (see `text.rs`). The scanners below are written by hand and tested against Python
//! on recorded prompts and on a seeded fuzz set. Like Python, they count code points, so the
//! prompt is turned into a vector of `char` once.

use std::collections::HashMap;

use super::Reason;
use super::html::{escape, unescape};
use super::text::{folds_to, is_blank, is_word};
use crate::pycompat::{is_space, split_whitespace, strip};

/// How many Markdown images, and how many `<img>` tags, are looked at in one prompt.
pub const MAX_REFS_SCANNED: usize = 256;
const MAX_ALT_CHARS: usize = 300;
const MAX_DEST_CHARS: usize = 2048;
const MAX_TITLE_CHARS: usize = 300;
const MAX_IMG_TAG_CHARS: usize = 4096;
const MAX_PLACEHOLDER_REF_CHARS: usize = 120;

const ASCII_PUNCTUATION: &str = "!\"#$%&'()*+,-./:;<=>?@[\\]^_`{|}~";
const ATTRIBUTE_NAME_STOP: &str = " \t\r\n/>=\"'<";
const UNQUOTED_VALUE_STOP: &str = " \t\r\n\"'<>=`";

/// One reference to an image. All positions count code points of the prompt.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Ref {
    pub full_start: usize,
    pub full_end: usize,
    pub dest_start: usize,
    pub dest_end: usize,
    /// The destination as written: Markdown escapes removed, or HTML entities decoded.
    pub dest: String,
    pub markdown: bool,
}

/// `has_image_candidates`: a cheap check before any scan.
///
/// Python lower-cases the prompt and looks for `<img`. No character other than `I` has a lower
/// case of `i`, and none other than `M` and `G` has one of `m` and `g`, so an ASCII comparison
/// finds the same prompts. A test checks this against Python for every code point.
pub fn has_image_candidates(prompt: &str) -> bool {
    prompt.contains("![")
        || prompt
            .as_bytes()
            .windows(4)
            .any(|window| window.eq_ignore_ascii_case(b"<img"))
}

fn skip_whitespace(text: &[char], mut index: usize) -> usize {
    while index < text.len() && is_blank(text[index]) {
        index += 1;
    }
    index
}

/// What a run of backticks or tildes at the start of a line says: the character, the length of
/// the run and the rest of the line. `_FENCE_RE` is ```` (`{3,}|~{3,})([^\n]*) ````.
fn fence_match(body: &[char]) -> Option<(char, usize, &[char])> {
    let marker = *body.first()?;
    if marker != '`' && marker != '~' {
        return None;
    }
    let run = body.iter().take_while(|&&c| c == marker).count();
    if run < 3 {
        return None;
    }
    Some((marker, run, &body[run..]))
}

/// The breaks between paragraphs: a newline, spaces and tabs, a newline. `_PARAGRAPH_BREAK_RE`.
fn paragraph_breaks(segment: &[char]) -> Vec<(usize, usize)> {
    let mut found = Vec::new();
    let mut index = 0;
    while index < segment.len() {
        if segment[index] == '\n' {
            let mut next = index + 1;
            while next < segment.len() && matches!(segment[next], ' ' | '\t') {
                next += 1;
            }
            if next < segment.len() && segment[next] == '\n' {
                found.push((index, next + 1));
                index = next + 1;
                continue;
            }
        }
        index += 1;
    }
    found
}

/// Half-open spans of the inline code in one paragraph.
///
/// A span opens at a run of backticks and closes at the next run of the same length. A run with
/// no partner is plain text. Each run learns its partner in one pass from the end, so a long
/// paragraph of runs of every length does not make every opener read the rest again.
pub fn inline_code_spans(paragraph: &[char], offset: usize) -> Vec<(usize, usize)> {
    if !paragraph.contains(&'`') {
        return Vec::new();
    }
    let mut starts: Vec<usize> = Vec::new();
    let mut ends: Vec<usize> = Vec::new();
    let mut index = 0;
    while index < paragraph.len() {
        if paragraph[index] == '`' {
            let begin = index;
            while index < paragraph.len() && paragraph[index] == '`' {
                index += 1;
            }
            starts.push(begin);
            ends.push(index);
        } else {
            index += 1;
        }
    }
    let count = starts.len();
    if count < 2 {
        return Vec::new();
    }
    let mut partner: Vec<Option<usize>> = vec![None; count];
    let mut last_with_length: HashMap<usize, usize> = HashMap::new();
    for number in (0..count).rev() {
        let size = ends[number] - starts[number];
        partner[number] = last_with_length.get(&size).copied();
        last_with_length.insert(size, number);
    }
    let mut spans = Vec::new();
    let mut number = 0;
    while number < count {
        let Some(close) = partner[number] else {
            number += 1;
            continue;
        };
        spans.push((offset + starts[number], offset + ends[close]));
        number = close + 1;
    }
    spans
}

/// Half-open spans of fenced code blocks and inline code spans, sorted.
pub fn code_ranges(text: &[char]) -> Vec<(usize, usize)> {
    let length = text.len();
    let mut fenced: Vec<(usize, usize)> = Vec::new();
    let mut outside: Vec<(usize, usize)> = Vec::new();
    let mut position = 0;
    let mut outside_start = 0;
    // The fence that is open: its character, its length and where it starts.
    let mut open: Option<(char, usize, usize)> = None;
    while position < length {
        let line_end = text[position..]
            .iter()
            .position(|&c| c == '\n')
            .map_or(length, |offset| position + offset);
        let line = &text[position..line_end];
        let indent = line.iter().take_while(|&&c| c == ' ').count();
        let found = if indent <= 3 {
            fence_match(&line[indent..])
        } else {
            None
        };
        if let Some((fence_char, fence_len, fence_start)) = open {
            if let Some((marker, run, info)) = found
                && marker == fence_char
                && run >= fence_len
                && info.iter().all(|&c| is_space(c))
            {
                fenced.push((fence_start, length.min(line_end + 1)));
                open = None;
                outside_start = length.min(line_end + 1);
            }
        } else if let Some((marker, run, info)) = found
            && !(marker == '`' && info.contains(&'`'))
        {
            outside.push((outside_start, position));
            open = Some((marker, run, position));
        }
        position = line_end + 1;
    }
    if let Some((_, _, fence_start)) = open {
        fenced.push((fence_start, length));
    } else {
        outside.push((outside_start, length));
    }

    let mut spans = fenced;
    for (start, end) in outside {
        let segment = &text[start..end];
        let mut paragraph_start = 0;
        let mut boundaries: Vec<Option<(usize, usize)>> =
            paragraph_breaks(segment).into_iter().map(Some).collect();
        boundaries.push(None);
        for boundary in boundaries {
            let paragraph_end = boundary.map_or(segment.len(), |(first, _)| first);
            let paragraph = &segment[paragraph_start..paragraph_end];
            spans.extend(
                inline_code_spans(paragraph, paragraph_start)
                    .into_iter()
                    .map(|(a, b)| (start + a, start + b)),
            );
            if let Some((_, after)) = boundary {
                paragraph_start = after;
            }
        }
    }
    spans.sort_unstable();
    spans
}

fn in_code(position: usize, spans: &[(usize, usize)], starts: &[usize]) -> bool {
    let slot = starts.partition_point(|&start| start <= position);
    slot > 0 && {
        let (first, last) = spans[slot - 1];
        first <= position && position < last
    }
}

fn unescape_markdown(text: &[char]) -> String {
    if !text.contains(&'\\') {
        return text.iter().collect();
    }
    let mut out = String::with_capacity(text.len());
    let mut index = 0;
    while index < text.len() {
        let c = text[index];
        if c == '\\' && index + 1 < text.len() && ASCII_PUNCTUATION.contains(text[index + 1]) {
            out.push(text[index + 1]);
            index += 2;
        } else {
            out.push(c);
            index += 1;
        }
    }
    out
}

/// The title of an image, or nothing, and the `)` that closes it.
fn finish_markdown_image(text: &[char], mut index: usize) -> Option<usize> {
    let length = text.len();
    index = skip_whitespace(text, index);
    if index < length && matches!(text[index], '"' | '\'' | '(') {
        let closer = if text[index] == '(' { ')' } else { text[index] };
        let mut cursor = index + 1;
        let end = length.min(cursor + MAX_TITLE_CHARS);
        while cursor < end && text[cursor] != closer {
            cursor += if text[cursor] == '\\' { 2 } else { 1 };
        }
        if cursor >= end || text[cursor] != closer {
            return None;
        }
        index = skip_whitespace(text, cursor + 1);
    }
    if index >= length || text[index] != ')' {
        return None;
    }
    Some(index)
}

/// The destination of an image in angle brackets: `(start, end, raw, next)`.
fn angle_destination(text: &[char], index: usize) -> Option<(usize, usize, &[char], usize)> {
    let length = text.len();
    let mut cursor = index + 1;
    let end = length.min(cursor + MAX_DEST_CHARS);
    while cursor < end && !matches!(text[cursor], '<' | '>' | '\n') {
        cursor += if text[cursor] == '\\' { 2 } else { 1 };
    }
    if cursor >= end || text[cursor] != '>' {
        return None;
    }
    Some((index, cursor + 1, &text[index + 1..cursor], cursor + 1))
}

/// The destination of an image without brackets: `(start, end, raw, next)`.
fn bare_destination(text: &[char], index: usize) -> Option<(usize, usize, &[char], usize)> {
    let length = text.len();
    let mut cursor = index;
    let end = length.min(cursor + MAX_DEST_CHARS);
    let mut parens = 0usize;
    while cursor < end {
        let c = text[cursor];
        if c == '\\' {
            cursor += 2;
            continue;
        }
        if is_blank(c) || u32::from(c) < 0x20 {
            break;
        }
        if c == '(' {
            parens += 1;
        } else if c == ')' {
            if parens == 0 {
                break;
            }
            parens -= 1;
        }
        cursor += 1;
    }
    if parens != 0 || cursor == index || cursor > end || (cursor == end && end < length) {
        return None;
    }
    Some((index, cursor, &text[index..cursor], cursor))
}

/// `_match_markdown_image`: `![alt](destination "title")` that starts at `bang`.
fn match_markdown_image(text: &[char], bang: usize) -> Option<Ref> {
    let length = text.len();
    let mut index = bang + 2;
    let mut depth = 1usize;
    let limit = length.min(index + MAX_ALT_CHARS);
    let mut closed = false;
    while index < limit {
        let c = text[index];
        if c == '\\' {
            index += 2;
            continue;
        }
        if c == '[' {
            depth += 1;
        } else if c == ']' {
            depth -= 1;
            if depth == 0 {
                closed = true;
                break;
            }
        }
        index += 1;
    }
    if !closed {
        return None;
    }
    index += 1;
    if index >= length || text[index] != '(' {
        return None;
    }
    index = skip_whitespace(text, index + 1);
    if index >= length {
        return None;
    }
    let (dest_start, dest_end, raw, next) = if text[index] == '<' {
        angle_destination(text, index)?
    } else {
        bare_destination(text, index)?
    };
    let close = finish_markdown_image(text, next)?;
    Some(Ref {
        full_start: bang,
        full_end: close + 1,
        dest_start,
        dest_end,
        dest: unescape_markdown(raw),
        markdown: true,
    })
}

/// Is the character at `position` preceded by an odd run of backslashes?
fn is_escaped(text: &[char], position: usize) -> bool {
    let backslashes = text[..position]
        .iter()
        .rev()
        .take_while(|&&c| c == '\\')
        .count();
    backslashes % 2 == 1
}

/// The end of the `<img ...>` tag that starts at `at`, if one does. `_IMG_TAG_RE` is
/// `<img\b[^<>]{0,4096}>` without regard to case. The part after `img` runs to the first angle
/// bracket, which must be a `>` at most 4096 characters on.
pub fn tag_at(text: &[char], at: usize) -> Option<usize> {
    let name = text.get(at + 1..at + 4)?;
    if !(folds_to(name[0], 'i') && folds_to(name[1], 'm') && folds_to(name[2], 'g')) {
        return None;
    }
    // `\b` after the letter `g` holds when the next character is not part of a word.
    if text.get(at + 4).is_some_and(|&c| is_word(c)) {
        return None;
    }
    let body = at + 4;
    let close = text[body..].iter().position(|&c| c == '<' || c == '>')?;
    if text[body + close] != '>' || close > MAX_IMG_TAG_CHARS {
        return None;
    }
    Some(body + close + 1)
}

/// The next `<img>` tag from `from` on, as the half-open span of its characters.
fn next_tag(text: &[char], from: usize) -> Option<(usize, usize)> {
    let mut start = from;
    while start < text.len() {
        let at = start + text[start..].iter().position(|&c| c == '<')?;
        if let Some(end) = tag_at(text, at) {
            return Some((at, end));
        }
        start = at + 1;
    }
    None
}

/// The characters of a value that has no quotes: none of white space, quotes, `<`, `>`, `=`
/// and the backtick.
fn is_unquoted_value(c: char) -> bool {
    !is_space(c) && !matches!(c, '"' | '\'' | '<' | '>' | '=' | '`')
}

/// `_SRC_ATTR_RE` at `start`: the `src` attribute of a tag and the span of its value.
///
/// The pattern is `src`, blanks, `=`, blanks, then a value in double quotes, in single quotes or
/// without quotes. A quote that never closes leaves no way to match. Taking fewer blanks than
/// possible cannot help, because the value never starts with a blank.
fn src_at(tag: &[char], start: usize) -> Option<(usize, usize)> {
    let name = tag.get(start..start + 3)?;
    if !(folds_to(name[0], 's') && folds_to(name[1], 'r') && folds_to(name[2], 'c')) {
        return None;
    }
    let equals = skip_whitespace(tag, start + 3);
    if tag.get(equals) != Some(&'=') {
        return None;
    }
    let value = skip_whitespace(tag, equals + 1);
    let first = *tag.get(value)?;
    if first == '"' || first == '\'' {
        let close = tag[value + 1..].iter().position(|&c| c == first)?;
        return Some((value + 1, value + 1 + close));
    }
    let length = tag[value..]
        .iter()
        .take_while(|&&c| is_unquoted_value(c))
        .count();
    (length > 0).then_some((value, value + length))
}

/// `_SRC_ATTR_RE.search(tag)`: the first `src` that does not follow a word character, `:`, `.`
/// or `-`, so that `data-src` and `xlink:src` are not `src`.
pub fn find_src(tag: &[char]) -> Option<(usize, usize)> {
    (0..tag.len()).find_map(|start| {
        if start > 0 {
            let before = tag[start - 1];
            if is_word(before) || matches!(before, ':' | '.' | '-') {
                return None;
            }
        }
        src_at(tag, start)
    })
}

/// The first `![` at or after `from`.
fn find_bang(text: &[char], from: usize) -> Option<usize> {
    let tail = text.get(from..)?;
    tail.windows(2)
        .position(|pair| pair[0] == '!' && pair[1] == '[')
        .map(|offset| from + offset)
}

/// `_find_refs`: the references of a prompt in the order of the text, none inside another.
pub fn find_refs(prompt: &str) -> Vec<Ref> {
    if !has_image_candidates(prompt) {
        return Vec::new();
    }
    let text: Vec<char> = prompt.chars().collect();
    let spans = code_ranges(&text);
    let starts: Vec<usize> = spans.iter().map(|span| span.0).collect();

    let mut refs: Vec<Ref> = Vec::new();
    let mut examined = 0;
    let mut cursor = 0;
    while examined < MAX_REFS_SCANNED {
        let Some(bang) = find_bang(&text, cursor) else {
            break;
        };
        cursor = bang + 2;
        if in_code(bang, &spans, &starts) {
            continue;
        }
        examined += 1;
        if is_escaped(&text, bang) {
            continue;
        }
        if let Some(found) = match_markdown_image(&text, bang) {
            refs.push(found);
        }
    }

    let mut examined = 0;
    let mut from = 0;
    while examined < MAX_REFS_SCANNED {
        let Some((start, end)) = next_tag(&text, from) else {
            break;
        };
        from = end;
        if in_code(start, &spans, &starts) {
            continue;
        }
        examined += 1;
        if is_escaped(&text, start) {
            continue;
        }
        let tag = &text[start..end];
        let Some((first, last)) = find_src(tag) else {
            continue;
        };
        let value: String = tag[first..last].iter().collect();
        refs.push(Ref {
            full_start: start,
            full_end: end,
            dest_start: start + first,
            dest_end: start + last,
            dest: unescape(&value),
            markdown: false,
        });
    }

    refs.sort_by_key(|found| found.full_start);
    let mut kept: Vec<Ref> = Vec::new();
    let mut last_end = 0;
    for found in refs {
        if found.full_start >= last_end {
            last_end = found.full_end;
            kept.push(found);
        }
    }
    kept
}

/// The decoded value of the attribute `wanted` of an `<img ...>` tag.
///
/// The first attribute of that name wins, and one with no value is empty. A quoted value ends at
/// its closing quote. A quote that never closes runs to the end of the tag without its `>`.
pub fn html_attribute(tag: &[char], wanted: &str) -> String {
    let length = tag.len();
    let mut index = 4;
    while index < length {
        if is_blank(tag[index]) || matches!(tag[index], '/' | '>') {
            index += 1;
            continue;
        }
        let start = index;
        while index < length && !ATTRIBUTE_NAME_STOP.contains(tag[index]) {
            index += 1;
        }
        if index == start {
            index += 1;
            continue;
        }
        let name: String = tag[start..index].iter().collect::<String>().to_lowercase();
        let mut value = String::new();
        let mut cursor = skip_whitespace(tag, index);
        if cursor < length && tag[cursor] == '=' {
            cursor = skip_whitespace(tag, cursor + 1);
            if cursor < length && matches!(tag[cursor], '"' | '\'') {
                let quote = tag[cursor];
                let end = tag[cursor + 1..]
                    .iter()
                    .position(|&c| c == quote)
                    .map_or(length - 1, |offset| cursor + 1 + offset);
                if end > cursor + 1 {
                    value = tag[cursor + 1..end].iter().collect();
                }
                index = length.min(end + 1);
            } else {
                let mut end = cursor;
                while end < length && !UNQUOTED_VALUE_STOP.contains(tag[end]) {
                    end += 1;
                }
                value = tag[cursor..end].iter().collect();
                index = end;
            }
        }
        if name == wanted {
            return unescape(&value);
        }
    }
    String::new()
}

fn is_control(c: char) -> bool {
    u32::from(c) < 0x20 || c == '\u{7f}'
}

/// The Markdown image that stands in for a resolved `<img>` tag.
///
/// Raw HTML is drawn as text, so the tag cannot stay. Its alt text does: on one line, cut to 300
/// characters, with the characters that could end the label or start emphasis, code or a link
/// escaped.
pub fn markdown_image(tag: &[char], url: &str) -> String {
    let alt: String = html_attribute(tag, "alt")
        .chars()
        .map(|c| if is_control(c) { ' ' } else { c })
        .collect();
    let mut alt = split_whitespace(&alt).collect::<Vec<_>>().join(" ");
    if alt.chars().count() > MAX_ALT_CHARS {
        alt = alt.chars().take(MAX_ALT_CHARS - 1).collect::<String>() + "\u{2026}";
    }
    let mut label = String::with_capacity(alt.len());
    for c in alt.chars() {
        if matches!(c, '\\' | '`' | '[' | ']' | '*' | '_') {
            label.push('\\');
        }
        label.push(c);
    }
    format!("![{label}]({url})")
}

/// The text that stands in for a reference that cannot be shown.
pub fn placeholder(reference: &Ref, reason: Reason) -> String {
    let mut shown: String = strip(&reference.dest)
        .chars()
        .map(|c| {
            if matches!(c, '`' | '|') || is_control(c) {
                ' '
            } else {
                c
            }
        })
        .collect();
    if shown.chars().count() > MAX_PLACEHOLDER_REF_CHARS {
        shown = shown
            .chars()
            .take(MAX_PLACEHOLDER_REF_CHARS - 1)
            .collect::<String>()
            + "\u{2026}";
    }
    let reason = reason.text();
    if reference.markdown {
        format!("\u{1f5bc}\u{fe0f} *(image not shown: {reason}) `{shown}`*")
    } else {
        escape(&format!(
            "\u{1f5bc}\u{fe0f} (image not shown: {reason}) {shown}"
        ))
    }
}

#[cfg(test)]
mod tests {
    use std::time::Duration;

    use super::*;

    /// The reference scan of `test_local_image_code_spans_stay_linear_r1122.py`: for every opener,
    /// look at every later run until one has the same length. It is slow and plainly right.
    fn simple_scan(paragraph: &[char], offset: usize) -> Vec<(usize, usize)> {
        let length = paragraph.len();
        let next_tick = |from: usize| {
            paragraph[from..]
                .iter()
                .position(|&c| c == '`')
                .map(|at| from + at)
        };
        let run_end = |from: usize| {
            let mut end = from;
            while end < length && paragraph[end] == '`' {
                end += 1;
            }
            end
        };
        let mut spans = Vec::new();
        let mut index = 0;
        while let Some(opener) = next_tick(index) {
            let opened_to = run_end(opener);
            let run = opened_to - opener;
            let mut scan = opened_to;
            let mut close = None;
            while let Some(candidate) = next_tick(scan) {
                let candidate_end = run_end(candidate);
                if candidate_end - candidate == run {
                    close = Some(candidate_end);
                    break;
                }
                scan = candidate_end;
            }
            match close {
                None => index = opened_to,
                Some(close) => {
                    spans.push((offset + opener, offset + close));
                    index = close;
                }
            }
        }
        spans
    }

    fn spans_of(text: &str, offset: usize) -> Vec<(usize, usize)> {
        inline_code_spans(&text.chars().collect::<Vec<_>>(), offset)
    }

    /// Runs of 1, 2, 3 ... backticks, each followed by a space. No run has a partner.
    fn growing_runs(size: usize) -> String {
        let mut text = String::new();
        let mut length = 1;
        while text.len() < size {
            text.push_str(&"`".repeat(length));
            text.push(' ');
            length += 1;
        }
        text
    }

    /// Runs `work` on another thread and fails the test when it takes longer than `limit`.
    ///
    /// The texts of the cost tests are so long that a scan which reads the rest of the paragraph
    /// for every run without a partner would need minutes. An absolute limit with that much room
    /// does not depend on the machine, and a failing scan does not hold the test run for minutes.
    /// The limit is 30 seconds because a linear scan takes about one second, and the tests ran
    /// out of 5 seconds when more than a hundred processes shared the machine.
    fn within<T: Send + 'static>(limit: Duration, work: impl FnOnce() -> T + Send + 'static) -> T {
        let (sender, receiver) = std::sync::mpsc::channel();
        std::thread::spawn(move || {
            let _ = sender.send(work());
        });
        receiver
            .recv_timeout(limit)
            .unwrap_or_else(|_| panic!("the scan took longer than {limit:?}"))
    }

    const LIMIT: Duration = Duration::from_secs(30);

    #[test]
    fn known_texts_have_the_spans_that_python_found() {
        let table: &[(&str, &[(usize, usize)])] = &[
            ("", &[]),
            ("no code at all", &[]),
            ("`", &[]),
            ("``", &[]),
            ("`a`", &[(0, 3)]),
            ("``a`` and `b`", &[(0, 5), (10, 13)]),
            ("`a``", &[]),
            ("``a`", &[]),
            ("`a``b`", &[(0, 6)]),
            ("``a`b`", &[(3, 6)]),
            ("`a` `b` `c`", &[(0, 3), (4, 7), (8, 11)]),
            ("` `` ` ``", &[(0, 6)]),
            ("```a``` `b`", &[(0, 7), (8, 11)]),
            ("`a` b `c`", &[(0, 3), (6, 9)]),
            ("`a`b`c`", &[(0, 3), (4, 7)]),
        ];
        for (text, spans) in table {
            assert_eq!(spans_of(text, 0), *spans, "{text:?}");
        }
    }

    #[test]
    fn the_spans_move_by_the_offset() {
        for offset in [0, 7, 1_000_000] {
            assert_eq!(
                spans_of("a `b` c ``d`` e", offset),
                [(offset + 2, offset + 5), (offset + 8, offset + 13)]
            );
        }
    }

    #[test]
    fn every_text_of_up_to_fourteen_characters_has_the_spans_of_the_simple_scan() {
        // A backtick or not is all that counts, so two letters cover every shape of runs.
        for size in 0..=14usize {
            for mask in 0..(1u32 << size) {
                let text: Vec<char> = (0..size)
                    .map(|bit| if mask >> bit & 1 == 1 { '`' } else { 'x' })
                    .collect();
                assert_eq!(
                    inline_code_spans(&text, 0),
                    simple_scan(&text, 0),
                    "{}",
                    text.iter().collect::<String>()
                );
            }
        }
    }

    #[test]
    fn random_texts_with_runs_of_several_lengths_have_the_spans_of_the_simple_scan() {
        // xorshift: the texts are the same on every machine.
        let mut state = 0x1122_u64;
        let mut next = move |bound: u64| {
            state ^= state << 13;
            state ^= state >> 7;
            state ^= state << 17;
            state % bound
        };
        for _ in 0..3000 {
            let pieces = next(61);
            let mut text: Vec<char> = Vec::new();
            for _ in 0..pieces {
                if next(100) < 55 {
                    let run = 1 + next(6);
                    text.extend((0..run).map(|_| '`'));
                } else {
                    text.push(['x', ' ', 'a', 'b', '\n'][next(5) as usize]);
                }
            }
            for offset in [0, 13] {
                assert_eq!(
                    inline_code_spans(&text, offset),
                    simple_scan(&text, offset),
                    "{}",
                    text.iter().collect::<String>()
                );
            }
        }
    }

    #[test]
    fn runs_of_every_length_do_not_make_the_scan_quadratic() {
        let text: Vec<char> = growing_runs(8_000_000).chars().collect();
        let spans = within(LIMIT, move || inline_code_spans(&text, 0));
        assert!(spans.is_empty());
    }

    #[test]
    fn the_same_holds_when_the_partner_comes_late() {
        // Runs of 1 to N twice: the first run pairs with the first run of the second half.
        let half = growing_runs(4_000_000);
        let text: Vec<char> = format!("{half}{half}").chars().collect();
        let spans = within(LIMIT, move || inline_code_spans(&text, 0));
        assert_eq!(spans, [(0, half.chars().count() + 1)]);
    }

    #[test]
    fn unmatched_openers_in_front_of_a_long_tail_do_not_read_the_tail_again() {
        // Runs of 2, 3 ... 2000 backticks have no partner, and a million single runs follow.
        let head: String = (2..2001)
            .map(|length| format!("{} ", "`".repeat(length)))
            .collect();
        let text: Vec<char> = format!("{head}{}", "` ".repeat(1_000_000))
            .chars()
            .collect();
        let spans = within(LIMIT, move || inline_code_spans(&text, 0));
        assert_eq!(spans.len(), 500_000);
    }
}

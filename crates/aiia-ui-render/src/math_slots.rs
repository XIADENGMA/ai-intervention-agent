//! Math delimiters are hidden from the Markdown parser in slots and put back in the HTML.
//!
//! This is `protectMathDelimiters` and `restoreMathDelimiters` of `mathjax-loader.js`. A
//! formula holds characters that Markdown reads as syntax (`_`, `*`, `\`), so the text is
//! scanned first and every formula becomes a token. The parser sees the tokens, and
//! [`restore`] swaps them for `<span class="tex2jax_process">` once the HTML exists.
//!
//! The scan runs over UTF-16 units, as the old code did: the size limits and the positions
//! are counted in units, and a formula near a limit must be accepted or refused exactly as
//! before.

use std::borrow::Cow;

use crate::jstext;

const SLOT_PREFIX: &str = "%%AIIA_MATH_SLOT_";
const SLOT_SUFFIX: &str = "%%";
const MAX_INLINE: usize = 2000;
const MAX_DISPLAY: usize = 30000;
const DISPLAY_ENVIRONMENTS: [&str; 7] = [
    "align", "alignat", "equation", "flalign", "gather", "multline", "eqnarray",
];

/// The text for the Markdown parser and the formulas that were cut out of it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Guard {
    /// The text with a token in the place of every formula.
    pub text: String,
    /// The formulas as the author wrote them, in the order of their tokens.
    pub segments: Vec<String>,
}

/// The HTML after the formulas were put back.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Restored {
    /// The HTML.
    pub html: String,
    /// How many formula spans it holds, the number of `tex2jax_process` elements.
    pub spans: usize,
}

/// Whether the text can hold a formula: it has `$`, `\(`, `\[` or `\begin{`.
pub fn has_math_content(text: &str) -> bool {
    text.contains('$') || text.contains("\\(") || text.contains("\\[") || text.contains("\\begin{")
}

/// Replace every formula in `text` with a token.
///
/// Code (fenced blocks and spans), link destinations, image sources and bare URLs are
/// skipped, because a `$` there is not math.
pub fn protect(text: &str) -> Guard {
    if !has_math_content(text) {
        return Guard {
            text: text.to_owned(),
            segments: Vec::new(),
        };
    }
    let units: Vec<u16> = text.encode_utf16().collect();
    let mut scan = Scan::new(&units);
    scan.run();
    if scan.segments.is_empty() {
        return Guard {
            text: text.to_owned(),
            segments: Vec::new(),
        };
    }
    scan.finish()
}

/// The text with every token replaced by its formula, as plain text. A token with an unknown
/// index stays as it is.
pub fn expand_plain<'a>(text: &'a str, segments: &[String]) -> Cow<'a, str> {
    if segments.is_empty() || !text.contains(SLOT_PREFIX) {
        return Cow::Borrowed(text);
    }
    let mut out = String::with_capacity(text.len());
    let mut at = 0;
    while let Some(found) = text[at..].find(SLOT_PREFIX) {
        let start = at + found;
        out.push_str(&text[at..start]);
        match slot_at(text, start) {
            Some((index, end)) => {
                out.push_str(
                    segments
                        .get(index)
                        .map_or(&text[start..end], String::as_str),
                );
                at = end;
            }
            None => {
                out.push('%');
                at = start + 1;
            }
        }
    }
    out.push_str(&text[at..]);
    Cow::Owned(out)
}

/// Put the formulas back into the HTML.
///
/// A token in text becomes a `tex2jax_process` span, a token inside `<pre>` or `<code>`
/// becomes the plain formula (code is never typeset), and a token inside a tag becomes an
/// escaped attribute value. A token with an unknown index stays as it is.
pub fn restore(html: &str, segments: &[String]) -> Restored {
    if segments.is_empty() {
        return Restored {
            html: html.to_owned(),
            spans: 0,
        };
    }
    let bytes = html.as_bytes();
    let mut out = String::with_capacity(html.len() + 64);
    let mut spans = 0;
    let mut code_depth: usize = 0;
    let mut at = 0;
    while at < bytes.len() {
        let rest = &html[at..];
        let next = rest.find(['<', '%']).unwrap_or(rest.len());
        out.push_str(&rest[..next]);
        at += next;
        if at >= bytes.len() {
            break;
        }
        if bytes[at] == b'<' {
            if let Some(close) = html[at..].find('>') {
                let tag = &html[at..=at + close];
                match code_tag(tag) {
                    Some(true) => code_depth = code_depth.saturating_sub(1),
                    Some(false) => code_depth += 1,
                    None => {}
                }
                restore_in_tag(&mut out, tag, segments);
                at += close + 1;
            } else {
                out.push('<');
                at += 1;
            }
            continue;
        }
        match slot_at(html, at) {
            Some((index, end)) => match segments.get(index) {
                Some(segment) => {
                    if code_depth > 0 {
                        escape_html(&mut out, segment);
                    } else {
                        out.push_str("<span class=\"tex2jax_process\">");
                        escape_html(&mut out, segment);
                        out.push_str("</span>");
                        spans += 1;
                    }
                    at = end;
                }
                None => {
                    out.push_str(&html[at..end]);
                    at = end;
                }
            },
            None => {
                out.push('%');
                at += 1;
            }
        }
    }
    Restored { html: out, spans }
}

/// The token that starts at `at` as its index and the end offset, if there is one. The
/// index saturates, so a long digit string is out of range and not an error.
fn slot_at(text: &str, at: usize) -> Option<(usize, usize)> {
    let rest = text[at..].strip_prefix(SLOT_PREFIX)?;
    let digits = rest.bytes().take_while(u8::is_ascii_digit).count();
    if digits == 0 || !rest[digits..].starts_with(SLOT_SUFFIX) {
        return None;
    }
    let index = rest[..digits].bytes().fold(0usize, |acc, d| {
        acc.saturating_mul(10).saturating_add(usize::from(d - b'0'))
    });
    Some((index, at + SLOT_PREFIX.len() + digits + SLOT_SUFFIX.len()))
}

/// `Some(true)` for `</pre` or `</code`, `Some(false)` for the opening tag, `None` for any
/// other tag. The name is compared without case and must end at white space, `>` or `/`.
fn code_tag(tag: &str) -> Option<bool> {
    let rest = tag.strip_prefix('<')?;
    let (closing, rest) = match rest.strip_prefix('/') {
        Some(after) => (true, after),
        None => (false, rest),
    };
    for name in ["pre", "code"] {
        let Some(head) = rest.get(..name.len()) else {
            continue;
        };
        if !head.eq_ignore_ascii_case(name) {
            continue;
        }
        let after = rest[name.len()..].chars().next()?;
        if after == '>' || after == '/' || jstext::is_space(after) {
            return Some(closing);
        }
    }
    None
}

fn restore_in_tag(out: &mut String, tag: &str, segments: &[String]) {
    let mut at = 0;
    while let Some(found) = tag[at..].find(SLOT_PREFIX) {
        let start = at + found;
        out.push_str(&tag[at..start]);
        match slot_at(tag, start) {
            Some((index, end)) => {
                match segments.get(index) {
                    Some(segment) => escape_attribute(out, segment),
                    None => out.push_str(&tag[start..end]),
                }
                at = end;
            }
            None => {
                out.push_str(&tag[start..=start]);
                at = start + 1;
            }
        }
    }
    out.push_str(&tag[at..]);
}

fn escape_html(out: &mut String, value: &str) {
    for ch in value.chars() {
        match ch {
            '&' => out.push_str("&amp;"),
            '<' => out.push_str("&lt;"),
            '>' => out.push_str("&gt;"),
            other => out.push(other),
        }
    }
}

fn escape_attribute(out: &mut String, value: &str) {
    for ch in value.chars() {
        match ch {
            '&' => out.push_str("&amp;"),
            '<' => out.push_str("&lt;"),
            '>' => out.push_str("&gt;"),
            '"' => out.push_str("&quot;"),
            '\'' => out.push_str("&#39;"),
            other => out.push(other),
        }
    }
}

const TAB: u16 = 9;
const LF: u16 = 10;
const CR: u16 = 13;
const SPACE: u16 = 32;
const BANG: u16 = 33;
const DOLLAR: u16 = 36;
const PAREN_OPEN: u16 = 40;
const PAREN_CLOSE: u16 = 41;
const GREATER: u16 = 62;
const LESS: u16 = 60;
const BRACKET_OPEN: u16 = 91;
const BACKSLASH: u16 = 92;
const BRACKET_CLOSE: u16 = 93;
const BACKTICK: u16 = 96;
const TILDE: u16 = 126;

/// The next position of a needle, remembered. The old code asks for positions that never go
/// back, so the answer of the last search holds until the position passes it, and the scan
/// stays linear on text with many openers and no closer.
struct Finder {
    needle: Vec<u16>,
    cached: Cached,
}

#[derive(Clone, Copy)]
enum Cached {
    Unset,
    Missing,
    At(usize),
}

impl Finder {
    fn new(needle: &str) -> Self {
        Self {
            needle: needle.encode_utf16().collect(),
            cached: Cached::Unset,
        }
    }

    fn find(&mut self, text: &[u16], from: usize) -> Option<usize> {
        match self.cached {
            Cached::Missing => return None,
            Cached::At(at) if at >= from => return Some(at),
            _ => {}
        }
        match index_of(text, &self.needle, from) {
            Some(at) => {
                self.cached = Cached::At(at);
                Some(at)
            }
            None => {
                self.cached = Cached::Missing;
                None
            }
        }
    }
}

fn index_of(text: &[u16], needle: &[u16], from: usize) -> Option<usize> {
    let tail = text.get(from..)?;
    let found = match needle {
        [one] => tail.iter().position(|unit| unit == one),
        _ => tail
            .windows(needle.len())
            .position(|window| window == needle),
    };
    found.map(|at| at + from)
}

#[derive(Clone, Copy)]
enum Closer {
    Dollar = 0,
    DoubleDollar = 1,
    Paren = 2,
    Bracket = 3,
}

struct Scan<'a> {
    text: &'a [u16],
    n: usize,
    i: usize,
    copied: usize,
    out: Vec<u16>,
    segments: Vec<String>,
    closers: [Finder; 4],
    environments: Vec<(Vec<u16>, Finder)>,
    next_newline: Option<usize>,
    line_start: usize,
}

impl<'a> Scan<'a> {
    fn new(text: &'a [u16]) -> Self {
        Self {
            text,
            n: text.len(),
            i: 0,
            copied: 0,
            out: Vec::new(),
            segments: Vec::new(),
            closers: [
                Finder::new("$"),
                Finder::new("$$"),
                Finder::new("\\)"),
                Finder::new("\\]"),
            ],
            environments: Vec::new(),
            next_newline: index_of(text, &[LF], 0),
            line_start: 0,
        }
    }

    fn finish(mut self) -> Guard {
        self.out.extend_from_slice(&self.text[self.copied..]);
        Guard {
            text: String::from_utf16_lossy(&self.out),
            segments: self.segments,
        }
    }

    fn at(&self, position: usize) -> Option<u16> {
        self.text.get(position).copied()
    }

    fn starts_with(&self, needle: &str, position: usize) -> bool {
        let mut at = position;
        for unit in needle.encode_utf16() {
            if self.at(at) != Some(unit) {
                return false;
            }
            at += 1;
        }
        true
    }

    fn find(&mut self, closer: Closer, from: usize) -> Option<usize> {
        let text = self.text;
        self.closers[closer as usize].find(text, from)
    }

    fn is_escaped(&self, position: usize) -> bool {
        let mut backslashes = 0;
        while position > backslashes && self.text[position - 1 - backslashes] == BACKSLASH {
            backslashes += 1;
        }
        backslashes % 2 == 1
    }

    /// The first close at or after `from` that no backslash escapes.
    fn find_unescaped(&mut self, closer: Closer, from: usize) -> Option<usize> {
        let mut close = self.find(closer, from);
        while let Some(at) = close {
            if !self.is_escaped(at) {
                break;
            }
            close = self.find(closer, at + 1);
        }
        close
    }

    fn start_of_line(&mut self, position: usize) -> usize {
        while let Some(newline) = self.next_newline {
            if newline >= position {
                break;
            }
            self.line_start = newline + 1;
            self.next_newline = index_of(self.text, &[LF], self.line_start);
        }
        self.line_start
    }

    fn quote_depth(&self, from: usize, limit: usize) -> usize {
        let mut depth = 0;
        let mut p = from;
        loop {
            let mut spaces = 0;
            while p < limit && spaces < 3 && self.at(p) == Some(SPACE) {
                p += 1;
                spaces += 1;
            }
            if p >= limit || self.at(p) != Some(GREATER) {
                return depth;
            }
            depth += 1;
            p += 1;
            if self.at(p) == Some(SPACE) {
                p += 1;
            }
        }
    }

    /// A formula inside a block quote keeps the `>` markers of its later lines in the source.
    /// They are not part of the formula.
    fn formula_text(&mut self, start: usize, end: usize) -> String {
        let raw = &self.text[start..end];
        if !raw.contains(&LF) {
            return String::from_utf16_lossy(raw);
        }
        let depth = {
            let line = self.start_of_line(start);
            self.quote_depth(line, start)
        };
        if depth == 0 {
            return String::from_utf16_lossy(raw);
        }
        let mut joined: Vec<u16> = Vec::with_capacity(raw.len());
        for (k, line) in raw.split(|unit| *unit == LF).enumerate() {
            if k > 0 {
                joined.push(LF);
                joined.extend_from_slice(strip_quote_markers(line, depth));
            } else {
                joined.extend_from_slice(line);
            }
        }
        String::from_utf16_lossy(&joined)
    }

    fn emit(&mut self, start: usize, end: usize) {
        self.out.extend_from_slice(&self.text[self.copied..start]);
        let token = format!("{SLOT_PREFIX}{}{SLOT_SUFFIX}", self.segments.len());
        self.out.extend(token.encode_utf16());
        let formula = self.formula_text(start, end);
        self.segments.push(formula);
        self.copied = end;
        self.i = end;
    }

    fn crosses_blank_line(&self, start: usize, end: usize) -> bool {
        let range = &self.text[start..end];
        let mut k = 0;
        while k < range.len() {
            if range[k] == LF {
                let mut p = k + 1;
                while p < range.len() && matches!(range[p], SPACE | TAB) {
                    p += 1;
                }
                if p < range.len() && range[p] == CR {
                    p += 1;
                }
                if p < range.len() && range[p] == LF {
                    return true;
                }
            }
            k += 1;
        }
        false
    }

    /// The end of a fenced code block that starts on the line at `line_start`, or `None` when
    /// the line does not open one. An unclosed fence runs to the end of the text.
    fn skip_fence(&self, line_start: usize) -> Option<usize> {
        let n = self.n;
        let mut p = line_start;
        while p < n && p - line_start < 3 && self.text[p] == SPACE {
            p += 1;
        }
        let marker = self.at(p)?;
        if marker != BACKTICK && marker != TILDE {
            return None;
        }
        let mut q = p;
        while q < n && self.text[q] == marker {
            q += 1;
        }
        let run = q - p;
        if run < 3 {
            return None;
        }
        let mut eol = index_of(self.text, &[LF], q);
        let info_end = eol.unwrap_or(n);
        if marker == BACKTICK && self.text[q..info_end].contains(&BACKTICK) {
            return None;
        }
        while let Some(line_end) = eol {
            let next = line_end + 1;
            let mut r = next;
            while r < n && r - next < 3 && self.text[r] == SPACE {
                r += 1;
            }
            let mut s = r;
            while s < n && self.text[s] == marker {
                s += 1;
            }
            if s - r >= run {
                let mut t = s;
                while t < n && matches!(self.text[t], SPACE | TAB | CR) {
                    t += 1;
                }
                if t >= n || self.text[t] == LF {
                    return Some(t);
                }
            }
            eol = index_of(self.text, &[LF], next);
        }
        Some(n)
    }

    fn skip_code_span(&self, start: usize) -> usize {
        let n = self.n;
        let mut q = start;
        while q < n && self.text[q] == BACKTICK {
            q += 1;
        }
        let run = q - start;
        let mut p = q;
        loop {
            let Some(k) = index_of(self.text, &[BACKTICK], p) else {
                return q;
            };
            let mut e = k;
            while e < n && self.text[e] == BACKTICK {
                e += 1;
            }
            if e - k == run {
                return if self.crosses_blank_line(start, k) {
                    q
                } else {
                    e
                };
            }
            p = e;
        }
    }

    fn skip_link_destination(&self, start: usize) -> usize {
        let mut p = start;
        let mut depth = 1;
        while p < self.n && p - start < 2000 {
            let code = self.text[p];
            if code == BACKSLASH {
                p += 2;
                continue;
            }
            if is_space(code) {
                break;
            }
            if code == PAREN_OPEN {
                depth += 1;
            } else if code == PAREN_CLOSE {
                depth -= 1;
                if depth == 0 {
                    break;
                }
            }
            p += 1;
        }
        p
    }

    fn skip_image(&self, start: usize) -> Option<usize> {
        let mut p = start + 2;
        while p < self.n && p - start < 500 {
            let code = self.text[p];
            if code == BACKSLASH {
                p += 2;
                continue;
            }
            if code == LF || code == BRACKET_CLOSE {
                break;
            }
            p += 1;
        }
        if self.at(p) != Some(BRACKET_CLOSE) || self.at(p + 1) != Some(PAREN_OPEN) {
            return None;
        }
        Some(self.skip_link_destination(p + 2))
    }

    fn is_url_start(&self, position: usize) -> bool {
        ["http://", "https://", "ftp://", "www."]
            .iter()
            .any(|prefix| self.starts_with(prefix, position))
    }

    fn skip_bare_url(&self, start: usize) -> usize {
        let mut p = start;
        while p < self.n {
            let code = self.text[p];
            if is_space(code) || code == LESS || code == GREATER {
                break;
            }
            p += 1;
        }
        p
    }

    fn try_enclosed(&mut self, start: usize, closer: Closer) -> bool {
        let Some(close) = self.find_unescaped(closer, start + 2) else {
            return false;
        };
        if close - start > MAX_DISPLAY {
            return false;
        }
        if self.text[start + 2..close]
            .iter()
            .all(|unit| jstext::is_space_unit(*unit))
        {
            return false;
        }
        self.emit(start, close + 2);
        true
    }

    fn try_environment(&mut self, start: usize) -> bool {
        let Some(name_end) = index_of(self.text, &[u16::from(b'}')], start + 7) else {
            return false;
        };
        if name_end - start > 24 {
            return false;
        }
        let name = &self.text[start + 7..name_end];
        if !is_display_environment(name) {
            return false;
        }
        let end_marker: Vec<u16> = "\\end{"
            .encode_utf16()
            .chain(name.iter().copied())
            .chain(std::iter::once(u16::from(b'}')))
            .collect();
        let slot = match self.environments.iter().position(|(key, _)| key == name) {
            Some(slot) => slot,
            None => {
                let text = String::from_utf16_lossy(&end_marker);
                self.environments.push((name.to_vec(), Finder::new(&text)));
                self.environments.len() - 1
            }
        };
        let text = self.text;
        let mut close = self.environments[slot].1.find(text, name_end + 1);
        while let Some(at) = close {
            if !self.is_escaped(at) {
                break;
            }
            close = self.environments[slot].1.find(text, at + 1);
        }
        let Some(close) = close else {
            return false;
        };
        if close - start > MAX_DISPLAY {
            return false;
        }
        self.emit(start, close + end_marker.len());
        true
    }

    fn try_display_dollars(&mut self, start: usize) -> bool {
        let Some(close) = self.find_unescaped(Closer::DoubleDollar, start + 2) else {
            return false;
        };
        if close - start > MAX_DISPLAY {
            return false;
        }
        if self.text[start + 2..close]
            .iter()
            .all(|unit| jstext::is_space_unit(*unit))
        {
            return false;
        }
        self.emit(start, close + 2);
        true
    }

    fn try_inline_dollar(&mut self, start: usize) -> bool {
        let Some(close) = self.find_unescaped(Closer::Dollar, start + 1) else {
            return false;
        };
        if close - start > MAX_INLINE {
            return false;
        }
        if is_space(self.text[close - 1]) || self.at(close + 1).is_some_and(is_digit) {
            return false;
        }
        if self.crosses_blank_line(start, close) {
            return false;
        }
        self.emit(start, close + 1);
        true
    }

    fn run(&mut self) {
        while self.i < self.n {
            let i = self.i;
            if (i == 0 || self.text[i - 1] == LF)
                && let Some(end) = self.skip_fence(i)
            {
                self.i = end;
                continue;
            }
            match self.text[i] {
                BACKTICK => self.i = self.skip_code_span(i),
                BACKSLASH => {
                    let handled = match self.at(i + 1) {
                        Some(PAREN_OPEN) => self.try_enclosed(i, Closer::Paren),
                        Some(BRACKET_OPEN) => self.try_enclosed(i, Closer::Bracket),
                        Some(98) if self.starts_with("\\begin{", i) => self.try_environment(i),
                        _ => false,
                    };
                    if !handled {
                        self.i += 2;
                    }
                }
                DOLLAR => {
                    let next = self.at(i + 1);
                    if next == Some(DOLLAR) {
                        if self.at(i + 2) == Some(DOLLAR) {
                            while self.i < self.n && self.text[self.i] == DOLLAR {
                                self.i += 1;
                            }
                            continue;
                        }
                        if !self.try_display_dollars(i) {
                            self.i += 2;
                        }
                    } else {
                        let handled =
                            next.is_some_and(|unit| !is_space(unit)) && self.try_inline_dollar(i);
                        if !handled {
                            self.i += 1;
                        }
                    }
                }
                BANG if self.at(i + 1) == Some(BRACKET_OPEN) => {
                    self.i = self.skip_image(i).unwrap_or(i + 1);
                }
                BRACKET_CLOSE if self.at(i + 1) == Some(PAREN_OPEN) => {
                    self.i = self.skip_link_destination(i + 2);
                }
                104 | 102 | 119
                    if self.is_url_start(i)
                        && (i == 0 || !is_ascii_alphanumeric(self.text[i - 1])) =>
                {
                    self.i = self.skip_bare_url(i);
                }
                _ => self.i += 1,
            }
        }
    }
}

fn strip_quote_markers(line: &[u16], depth: usize) -> &[u16] {
    let mut p = 0;
    for _ in 0..depth {
        let mut q = p;
        while q < line.len() && q - p < 3 && line[q] == SPACE {
            q += 1;
        }
        if line.get(q) != Some(&GREATER) {
            break;
        }
        q += 1;
        if line.get(q) == Some(&SPACE) {
            q += 1;
        }
        p = q;
    }
    &line[p..]
}

fn is_space(code: u16) -> bool {
    matches!(code, SPACE | TAB | LF | CR)
}

fn is_digit(code: u16) -> bool {
    (48..=57).contains(&code)
}

fn is_ascii_alphanumeric(code: u16) -> bool {
    u8::try_from(code).is_ok_and(|byte| byte.is_ascii_alphanumeric())
}

/// `^(?:align|alignat|equation|flalign|gather|multline|eqnarray)\*?$`.
fn is_display_environment(name: &[u16]) -> bool {
    let base = match name.split_last() {
        Some((&last, head)) if last == u16::from(b'*') => head,
        _ => name,
    };
    DISPLAY_ENVIRONMENTS
        .iter()
        .any(|known| known.encode_utf16().eq(base.iter().copied()))
}

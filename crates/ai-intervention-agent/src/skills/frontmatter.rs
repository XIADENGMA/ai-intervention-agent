//! The front matter of a `SKILL.md` or a command file.
//!
//! Only the top-level scalars of a small part of YAML survive: plain values, single quoted and
//! double quoted values, and the `|` and `>` block scalars, whose line breaks turn into spaces.
//! Nested mappings, lists and flow collections are skipped.
//!
//! The parser is written by hand and does not use the `regex` crate. The `re` module of Python
//! reads `\s` as every character that `str.isspace` knows, and `$` as the end or the place
//! before a final line break. Each rule below copies the exact set that the Python pattern
//! accepts.

use indexmap::IndexMap;

use crate::pycompat::{is_space, rstrip, split_whitespace, strip};

/// Split a Markdown document into the scalars of its front matter and its body (`parse_frontmatter`).
///
/// A document that does not start with a `---` line has no front matter: the result is no scalar
/// and the whole text. A fence that is never closed, such as a file cut at the read limit, is
/// read up to the end. The first occurrence of a key wins.
pub fn parse_frontmatter(text: &str) -> (IndexMap<String, String>, String) {
    // `lstrip("\ufeff")` takes every leading byte order mark, not one.
    let without_mark = text.trim_start_matches('\u{feff}');
    let normalized = without_mark.replace("\r\n", "\n").replace('\r', "\n");
    let lines: Vec<&str> = normalized.split('\n').collect();
    if rstrip(lines.first().copied().unwrap_or("")) != "---" {
        return (IndexMap::new(), normalized);
    }
    let end = lines
        .iter()
        .enumerate()
        .skip(1)
        .find(|(_, line)| matches!(rstrip(line), "---" | "..."))
        .map_or(lines.len(), |(index, _)| index);
    let body = lines
        .get(end + 1..)
        .map(|rest| rest.join("\n"))
        .unwrap_or_default();
    (parse_mapping(&lines[1..end]), body)
}

fn is_key_char(c: char) -> bool {
    c.is_ascii_alphanumeric() || matches!(c, '_' | '.' | '-')
}

fn lstrip(text: &str) -> &str {
    text.trim_start_matches(is_space)
}

/// `_KEY_RE`: `name:` or `name: value`. A value needs a space or a tab after the colon, so
/// `name:value` is not a key. The value is empty when there is none.
fn match_key(line: &str) -> Option<(&str, &str)> {
    let name_end = line.find(|c: char| !is_key_char(c)).unwrap_or(line.len());
    if name_end == 0 {
        return None;
    }
    let (name, rest) = line.split_at(name_end);
    let rest = rest.trim_start_matches([' ', '\t']).strip_prefix(':')?;
    if rest.is_empty() {
        return Some((name, ""));
    }
    let value = rest.strip_prefix([' ', '\t'])?;
    Some((name, value.trim_start_matches([' ', '\t'])))
}

/// `_NESTED_START_RE`: the first line under an empty value that opens a list or a mapping.
fn starts_nested_value(text: &str) -> bool {
    let at_break = |rest: &str| rest.is_empty() || rest.starts_with([' ', '\t']);
    if let Some(rest) = text.strip_prefix('-')
        && at_break(rest)
    {
        return true;
    }
    let name_end = text.find(|c: char| !is_key_char(c)).unwrap_or(text.len());
    if name_end == 0 {
        return false;
    }
    text[name_end..]
        .trim_start_matches([' ', '\t'])
        .strip_prefix(':')
        .is_some_and(at_break)
}

fn parse_mapping(lines: &[&str]) -> IndexMap<String, String> {
    let mut result = IndexMap::new();
    let mut index = 0;
    while index < lines.len() {
        let line = lines[index];
        index += 1;
        if strip(line).is_empty() || line.starts_with([' ', '\t']) || lstrip(line).starts_with('#')
        {
            continue;
        }
        let Some((name, first)) = match_key(rstrip(line)) else {
            continue;
        };
        let mut continuation = Vec::new();
        while index < lines.len()
            && (strip(lines[index]).is_empty() || lines[index].starts_with([' ', '\t']))
        {
            continuation.push(lines[index]);
            index += 1;
        }
        if let Some(value) = parse_scalar(strip(first), &continuation)
            && !result.contains_key(name)
        {
            // `\s+` to one space, then `strip()`: the same as `" ".join(value.split())`.
            let collapsed = split_whitespace(&value).collect::<Vec<_>>().join(" ");
            result.insert(name.to_owned(), collapsed);
        }
    }
    result
}

fn parse_scalar(first: &str, continuation: &[&str]) -> Option<String> {
    let folded: Vec<&str> = continuation
        .iter()
        .map(|part| strip(part))
        .filter(|part| !part.is_empty())
        .collect();
    match first.chars().next() {
        Some('|' | '>') => Some(folded.join(" ")),
        Some('[' | '{') => None,
        None => {
            let head = folded.first()?;
            if starts_nested_value(head) {
                return None;
            }
            Some(join_without_comments(folded.iter().copied()))
        }
        Some('\'' | '"') => {
            let mut parts = vec![first];
            parts.extend(&folded);
            Some(parse_quoted(&parts.join(" ")))
        }
        Some(_) => Some(join_without_comments(
            std::iter::once(first).chain(folded.iter().copied()),
        )),
    }
}

fn join_without_comments<'a>(parts: impl Iterator<Item = &'a str>) -> String {
    parts.map(strip_comment).collect::<Vec<_>>().join(" ")
}

/// `_strip_comment`: cut at the first `#` that follows a space or a tab. A `#` at the start of
/// the text is part of the value.
fn strip_comment(text: &str) -> &str {
    let cut = text
        .as_bytes()
        .windows(2)
        .position(|pair| matches!(pair[0], b' ' | b'\t') && pair[1] == b'#');
    strip(cut.map_or(text, |at| &text[..at]))
}

/// `_parse_quoted`: the text up to the closing quote. What follows the closing quote is dropped.
/// A quote that is never closed takes the rest of the text.
fn parse_quoted(text: &str) -> String {
    let chars: Vec<char> = text.chars().collect();
    let quote = chars.first().copied().unwrap_or('"');
    let mut out = String::new();
    let mut index = 1;
    while index < chars.len() {
        let c = chars[index];
        if quote == '\'' {
            if c == '\'' {
                if chars.get(index + 1) == Some(&'\'') {
                    out.push('\'');
                    index += 2;
                    continue;
                }
                break;
            }
            out.push(c);
            index += 1;
            continue;
        }
        if c == '"' {
            break;
        }
        if c == '\\' && index + 1 < chars.len() {
            let (escaped, next) = parse_escape(&chars, index + 1);
            out.push(escaped);
            index = next;
            continue;
        }
        out.push(c);
        index += 1;
    }
    out
}

/// `_parse_escape`: the character after a backslash in a double quoted value, and the index after
/// the escape. A hex escape that is too short, is not hex or names a code point beyond U+10FFFF
/// is not an escape: the letter stays and the digits are read as plain text.
///
/// A code point in the surrogate range is a valid `str` in Python and no `String` in Rust. It
/// becomes U+FFFD, as every other surrogate in the program does (decision D1).
fn parse_escape(chars: &[char], at: usize) -> (char, usize) {
    let c = chars[at];
    let simple = match c {
        'n' => Some('\n'),
        't' => Some('\t'),
        'r' => Some('\r'),
        '0' => Some('\0'),
        '"' | '\\' | '/' | ' ' => Some(c),
        _ => None,
    };
    if let Some(simple) = simple {
        return (simple, at + 1);
    }
    let width = match c {
        'x' => 2,
        'u' => 4,
        'U' => 8,
        _ => return (c, at + 1),
    };
    if let Some(digits) = chars.get(at + 1..at + 1 + width)
        && digits.iter().all(char::is_ascii_hexdigit)
    {
        let code = digits.iter().fold(0_u32, |code, digit| {
            code * 16 + digit.to_digit(16).unwrap_or(0)
        });
        match char::from_u32(code) {
            Some(decoded) => return (decoded, at + 1 + width),
            None if code <= 0xFFFF => return ('\u{fffd}', at + 1 + width),
            None => {}
        }
    }
    (c, at + 1)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn meta(text: &str) -> Vec<(String, String)> {
        parse_frontmatter(text).0.into_iter().collect()
    }

    fn pairs(items: &[(&str, &str)]) -> Vec<(String, String)> {
        items
            .iter()
            .map(|(key, value)| ((*key).to_owned(), (*value).to_owned()))
            .collect()
    }

    #[test]
    fn a_document_without_a_fence_has_no_front_matter_and_keeps_its_text() {
        let (found, body) = parse_frontmatter("\u{feff}\u{feff}hello\r\nworld\rend");
        assert!(found.is_empty());
        assert_eq!(body, "hello\nworld\nend");
    }

    #[test]
    fn the_fence_ends_at_three_dashes_or_three_dots_and_the_rest_is_the_body() {
        for closer in ["---", "...", "---  ", "...\t"] {
            let (found, body) = parse_frontmatter(&format!("---\nname: a\n{closer}\nbody\nmore"));
            assert_eq!(
                found.get("name").map(String::as_str),
                Some("a"),
                "{closer:?}"
            );
            assert_eq!(body, "body\nmore", "{closer:?}");
        }
    }

    #[test]
    fn an_open_fence_is_read_to_the_end_with_an_empty_body() {
        let (found, body) = parse_frontmatter("---\nname: a\ndescription: b");
        assert_eq!(found.len(), 2);
        assert_eq!(body, "");
    }

    #[test]
    fn table_of_scalars() {
        let cases: &[(&str, &[(&str, &str)])] = &[
            ("a: plain value", &[("a", "plain value")]),
            ("a:value", &[]),
            ("a:", &[]),
            ("a: 'it''s'", &[("a", "it's")]),
            // The escaped tab is a space in the end: every run of white space collapses.
            ("a: \"x\\ty\\u00e9\\x41\"", &[("a", "x y\u{e9}A")]),
            ("a: \"x\\q\"", &[("a", "xq")]),
            ("a: \"x\\U00110000\"", &[("a", "xU00110000")]),
            ("a: \"x\\ud800\"", &[("a", "x\u{fffd}")]),
            ("a: \"open", &[("a", "open")]),
            ("a: \"x\" trailing", &[("a", "x")]),
            ("a: b # comment", &[("a", "b")]),
            ("a: b#kept", &[("a", "b#kept")]),
            ("a: [1, 2]", &[]),
            ("a: {x: 1}", &[]),
            ("a:\n  - x\n  - y", &[]),
            ("a:\n  b: c", &[]),
            ("a:\n  folded\n  text", &[("a", "folded text")]),
            ("a: |\n  one\n\n  two", &[("a", "one two")]),
            ("a: >-\n  one\n  two", &[("a", "one two")]),
            ("a: 1\na: 2", &[("a", "1")]),
            ("a: [x]\na: 2", &[("a", "2")]),
            ("  a: indented", &[]),
            ("# a: comment", &[]),
            ("a b: spaced key", &[]),
            ("a-b.c_d: ok", &[("a-b.c_d", "ok")]),
            ("a : spaced colon", &[("a", "spaced colon")]),
            ("a:\u{a0}text", &[]),
            ("a:  \u{a0}text", &[("a", "text")]),
        ];
        for (input, expected) in cases {
            let document = format!("---\n{input}\n---\n");
            assert_eq!(meta(&document), pairs(expected), "{input:?}");
        }
    }

    #[test]
    fn a_comment_line_inside_a_plain_value_is_kept_as_text() {
        assert_eq!(
            meta("---\na: one\n  # two\n---"),
            pairs(&[("a", "one # two")])
        );
    }
}

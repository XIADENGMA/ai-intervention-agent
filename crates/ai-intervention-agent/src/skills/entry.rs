//! One picker row from one file: the checks that hide a file, the clipped texts and the token that
//! goes after the `/`.
//!
//! The patterns of the Python module use `\s` and the flag `IGNORECASE`. Both reach beyond ASCII.
//! `\s` is every character that `str.isspace` knows. `IGNORECASE` lets `i` also match U+0130 and
//! U+0131, `s` match U+017F and `k` match U+212A, so `[A-Za-z0-9]` takes those four as well. The
//! functions here write those sets out, and a recorded sweep of every code point pins them.

use super::frontmatter::parse_frontmatter;
use super::{Kind, MAX_DESCRIPTION_LENGTH, MAX_NAME_LENGTH, SkillEntry};
use crate::pycompat::{is_space, rstrip, strip};

/// `_clip`: at most `limit` characters. A longer text loses its tail and its trailing white
/// space, and ends with `…`. `limit` is at least 1.
pub fn clip(text: &str, limit: usize) -> String {
    if text.chars().count() <= limit {
        return text.to_owned();
    }
    let head: String = text.chars().take(limit.saturating_sub(1)).collect();
    format!("{}\u{2026}", rstrip(&head))
}

/// `[\x00-\x1f\x7f]`.
pub fn is_control(c: char) -> bool {
    matches!(c, '\u{0}'..='\u{1f}' | '\u{7f}')
}

/// `_clean_token`: a token made from a text that is no valid token as it is. Controls go. Runs
/// of white space, `/` and `\` become one `-`. No `-` is left at either end, also after the
/// cut at 64 characters.
fn clean_token(text: &str) -> String {
    let without_controls: String = text.chars().filter(|c| !is_control(*c)).collect();
    let mut joined = String::new();
    let mut in_separator = false;
    for c in strip(&without_controls).chars() {
        if is_space(c) || c == '/' || c == '\\' {
            if !in_separator {
                joined.push('-');
            }
            in_separator = true;
        } else {
            joined.push(c);
            in_separator = false;
        }
    }
    let cut: String = joined
        .trim_matches('-')
        .chars()
        .take(MAX_NAME_LENGTH)
        .collect();
    cut.trim_matches('-').to_owned()
}

/// `[^\s/\\\x00-\x1f\x7f]`: a character that may stand in a token as it is.
pub fn is_slash_safe(c: char) -> bool {
    !(is_space(c) || c == '/' || c == '\\' || is_control(c))
}

/// Whether `c` is the ASCII letter `letter` (lower case) under `IGNORECASE`. Only `i` has twins
/// among the letters of `trigger name`: the dotted capital and the dotless small letter.
pub fn ignorecase_is(c: char, letter: char) -> bool {
    c.to_ascii_lowercase() == letter || (letter == 'i' && matches!(c, '\u{130}' | '\u{131}'))
}

/// `[A-Za-z0-9]` under `IGNORECASE`.
pub fn is_trigger_start(c: char) -> bool {
    c.is_ascii_alphanumeric() || matches!(c, '\u{130}' | '\u{131}' | '\u{17f}' | '\u{212a}')
}

/// `[A-Za-z0-9_.:\-]` under `IGNORECASE`.
pub fn is_trigger_continue(c: char) -> bool {
    is_trigger_start(c) || matches!(c, '_' | '.' | ':' | '-')
}

/// The end of the match of the literal `word` (ASCII, lower case) at `at`, case-blind.
fn match_word(chars: &[char], at: usize, word: &str) -> Option<usize> {
    let mut index = at;
    for letter in word.chars() {
        if !ignorecase_is(*chars.get(index)?, letter) {
            return None;
        }
        index += 1;
    }
    Some(index)
}

fn skip_blanks(chars: &[char], mut at: usize) -> usize {
    while matches!(chars.get(at), Some(' ' | '\t')) {
        at += 1;
    }
    at
}

/// The token after `触发名:` or `trigger name:` (`_TRIGGER_NAME_RE.search`). The label may be
/// followed by blanks, then `:`, `：` or `=`, then blanks, an optional quote and the token. A
/// token is a letter or digit and up to 63 more characters of `A-Za-z0-9_.:-`.
fn trigger_token(description: &str) -> Option<String> {
    let chars: Vec<char> = description.chars().collect();
    (0..chars.len()).find_map(|start| trigger_token_at(&chars, start))
}

fn trigger_token_at(chars: &[char], start: usize) -> Option<String> {
    let after_label = if chars.get(start..start + 3) == Some(&['触', '发', '名'][..]) {
        start + 3
    } else {
        let after_word = match_word(chars, start, "trigger")?;
        let after_blanks = skip_blanks(chars, after_word);
        if after_blanks == after_word {
            return None;
        }
        match_word(chars, after_blanks, "name")?
    };
    let at = skip_blanks(chars, after_label);
    if !matches!(chars.get(at), Some(':' | '\u{ff1a}' | '=')) {
        return None;
    }
    let mut at = skip_blanks(chars, at + 1);
    if matches!(chars.get(at), Some('`' | '\'' | '"')) {
        at += 1;
    }
    if !is_trigger_start(*chars.get(at)?) {
        return None;
    }
    // The first character and at most 63 more.
    let limit = chars.len().min(at + MAX_NAME_LENGTH);
    let end = (at + 1..limit)
        .find(|index| !is_trigger_continue(chars[*index]))
        .unwrap_or(limit);
    Some(chars[at..end].iter().collect())
}

/// The word that goes after the `/` for a skill or a command (`slash_token`). `name` is the name
/// from the front matter and `fallback` the name of the folder or the file.
///
/// A trigger name in the description wins. Then the name, then the fallback, as they are when
/// they have no white space, no slash and no control, and at most 64 characters. Last comes the
/// dash-joined form of the name, then of the fallback. The result is empty when nothing is
/// left.
pub fn slash_token(name: &str, description: &str, fallback: &str) -> String {
    if let Some(hinted) = trigger_token(description) {
        return hinted;
    }
    for candidate in [name, fallback] {
        if !candidate.is_empty()
            && candidate.chars().count() <= MAX_NAME_LENGTH
            && candidate.chars().all(is_slash_safe)
        {
            return candidate.to_owned();
        }
    }
    let cleaned = clean_token(name);
    if cleaned.is_empty() {
        clean_token(fallback)
    } else {
        cleaned
    }
}

fn is_false(value: Option<&String>) -> bool {
    value.is_some_and(|text| {
        matches!(
            strip(text).to_lowercase().as_str(),
            "false" | "no" | "off" | "0"
        )
    })
}

/// `_first_body_line`: the first line that has text after the `#` of a heading is removed.
fn first_body_line(body: &str) -> &str {
    body.split('\n')
        .map(|line| strip(strip(line).trim_start_matches('#')))
        .find(|line| !line.is_empty())
        .unwrap_or("")
}

/// A picker row from the head of a `SKILL.md` or a command file, or `None` to hide the file
/// (`build_entry`).
///
/// A skill needs front matter. A file with `user-invocable: false` (also `no`, `off`, `0`) is
/// hidden. The name is the front matter `name`, else `fallback_name`. The description is
/// `description`, else `when_to_use`. A command without a description shows its first line of
/// text. A file whose token comes out empty is hidden.
pub fn build_entry(
    text: &str,
    fallback_name: &str,
    kind: Kind,
    source: &str,
) -> Option<SkillEntry> {
    let (meta, body) = parse_frontmatter(text);
    if kind == Kind::Skill && meta.is_empty() {
        return None;
    }
    if is_false(meta.get("user-invocable")) {
        return None;
    }
    let present = |key: &str| meta.get(key).filter(|value| !value.is_empty());
    let raw_name = present("name").map_or(fallback_name, String::as_str);
    let mut description = present("description")
        .or_else(|| present("when_to_use"))
        .map_or("", String::as_str);
    if description.is_empty() && kind == Kind::Command {
        description = first_body_line(&body);
    }
    let token = slash_token(raw_name, description, fallback_name);
    if token.is_empty() {
        return None;
    }
    Some(SkillEntry {
        name: clip(raw_name, MAX_NAME_LENGTH),
        insert: token,
        description: clip(description, MAX_DESCRIPTION_LENGTH),
        kind,
        source: source.to_owned(),
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn clip_keeps_short_text_and_cuts_long_text_at_a_word_edge() {
        let cases = [
            ("short", 10, "short"),
            ("exactly10!", 10, "exactly10!"),
            ("abcdefghijk", 10, "abcdefghi\u{2026}"),
            ("abc def  ghijk", 10, "abc def\u{2026}"),
            ("abcdefg\u{3000} ijkl", 10, "abcdefg\u{2026}"),
            (
                "\u{4f60}\u{597d}\u{4e16}\u{754c}\u{5440}",
                4,
                "\u{4f60}\u{597d}\u{4e16}\u{2026}",
            ),
        ];
        for (text, limit, expected) in cases {
            assert_eq!(clip(text, limit), expected, "{text:?} at {limit}");
        }
    }

    #[test]
    fn slash_token_table() {
        let cases = [
            ("plain", "", "folder", "plain"),
            ("has space", "", "folder", "folder"),
            ("has space", "", "also space", "has-space"),
            ("a/b", "", "c\\d", "a-b"),
            ("", "", "", ""),
            ("", "", "ok", "ok"),
            (
                "x",
                "\u{89e6}\u{53d1}\u{540d}: deploy-now",
                "f",
                "deploy-now",
            ),
            ("x", "Trigger Name = `Go.Now`", "f", "Go.Now"),
            ("x", "TRIGGER\tNAME\u{ff1a}\"q:1\" more", "f", "q:1"),
            ("x", "trigger name: -bad", "f", "x"),
            ("x", "triggername: nope", "f", "x"),
            (
                "x",
                "see trigger name:abc then trigger name: def",
                "f",
                "abc",
            ),
            ("\u{130}x", "", "f", "\u{130}x"),
        ];
        for (name, description, fallback, expected) in cases {
            assert_eq!(
                slash_token(name, description, fallback),
                expected,
                "{name:?} {description:?} {fallback:?}"
            );
        }
    }

    #[test]
    fn a_trigger_token_stops_after_64_characters() {
        let long = "a".repeat(80);
        let token = slash_token("x", &format!("trigger name: {long}"), "f");
        assert_eq!(token, "a".repeat(64));
    }

    #[test]
    fn a_long_name_becomes_a_clean_token_of_at_most_64_characters() {
        let name = format!("{}/{}", "a".repeat(63), "b".repeat(10));
        let token = slash_token(&name, "", "");
        assert_eq!(token, "a".repeat(63));
    }

    #[test]
    fn build_entry_table() {
        let skill = "---\nname: Deploy\ndescription: Ship it\n---\nbody";
        let hidden = "---\nname: Deploy\nuser-invocable: OFF\n---\n";
        let command = "# Run the tests\n\nmore";
        let cases = [
            (
                skill,
                "dir",
                Kind::Skill,
                Some(("Deploy", "Deploy", "Ship it")),
            ),
            (hidden, "dir", Kind::Skill, None),
            ("no front matter", "dir", Kind::Skill, None),
            (
                command,
                "run",
                Kind::Command,
                Some(("run", "run", "Run the tests")),
            ),
            (
                "---\nname: x\n---\n",
                "dir",
                Kind::Command,
                Some(("x", "x", "")),
            ),
            (
                "---\nwhen_to_use: later\n---\n",
                "dir",
                Kind::Skill,
                Some(("dir", "dir", "later")),
            ),
        ];
        for (text, fallback, kind, expected) in cases {
            let got = build_entry(text, fallback, kind, "src")
                .map(|entry| (entry.name, entry.insert, entry.description));
            let expected = expected.map(|(a, b, c)| (a.to_owned(), b.to_owned(), c.to_owned()));
            assert_eq!(got, expected, "{text:?}");
        }
    }
}

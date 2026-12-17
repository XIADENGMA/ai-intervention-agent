//! `NotificationManager.stripMarkdown`: lift fenced/inline code and escapes, strip markers, restore.
//!
//! Behaviour matches `crates/aiia-ui/src/notifications/strip_markdown.inc.js`. JavaScript `\w` /
//! `\W` are ASCII-only here; lookaround uses `fancy-regex`. On any regex error the raw input is
//! returned, as the page `catch` does.

use std::sync::LazyLock;

use fancy_regex::{Captures, Regex};

/// Private-use bookends for held segments (same code points as the page).
const HOLD_OPEN: char = '\u{E000}';
const HOLD_CLOSE: char = '\u{E001}';

/// ASCII word class matching JS `\w` without the `u` flag.
const AW: &str = r"A-Za-z0-9_";

struct Rules {
    fence: Regex,
    held: Regex,
    ticks: Regex,
    restore: Regex,
    rules: Vec<(Regex, RuleRepl)>,
}

enum RuleRepl {
    Empty,
    Group1,
    Group1Dash,
    Newline,
    TableRow,
    Groups1And2,
}

static RULES: LazyLock<Rules> = LazyLock::new(|| {
    // JS `\w` / `\W` → ASCII classes. `(?m)` / `(?i)` mirror the page flags.
    let fence = Regex::new(
        r"(?m)^[ \t]{0,3}(`{3,}|~{3,})[^`\n]*$(?:\n([\s\S]*?)(?:^[ \t]{0,3}\1[`~]*[ \t]*$|(?![\s\S])))?",
    )
    .expect("fence");
    let held =
        Regex::new(r"\\([\\`*_{}\[\]()#+\-.!~<>|])|(`+)([^`][\s\S]*?)\2(?!`)").expect("held");
    let ticks = Regex::new(r"`+").expect("ticks");
    let restore = Regex::new(&format!(r"{HOLD_OPEN}(\d+){HOLD_CLOSE}")).expect("restore");

    let mk = |pat: &str| Regex::new(pat).unwrap_or_else(|e| panic!("rule {pat}: {e}"));
    let rules = vec![
        (mk(r"(?m)^[ \t]{0,3}(?:>[ \t]?)+"), RuleRepl::Empty),
        (
            mk(r"(?m)^[ \t]*([-*_])(?:[ \t]*\1){2,}[ \t]*$"),
            RuleRepl::Empty,
        ),
        (
            mk(r"(?m)^(?=[^|\n]*\|)(?=[^\n-]*-)[|:\- \t]+$"),
            RuleRepl::Empty,
        ),
        (mk(r"(?m)^[ \t]*\|(.*)$"), RuleRepl::TableRow),
        (
            mk(r"(?m)^[ \t]{0,3}#{1,6}(?:[ \t]+(.*?))?(?:[ \t]+#+)?[ \t]*$"),
            RuleRepl::Group1,
        ),
        (
            mk(r"(?m)^([ \t]*)[-*+][ \t]+(?:\[[ xX]\][ \t]+)?"),
            RuleRepl::Group1Dash,
        ),
        (
            mk(r"!\[([^\]\n]*)\]\((?:(?:[^()\n]|\([^()\n]*\))*\)|[^\n]*(?![\s\S]))"),
            RuleRepl::Group1,
        ),
        (
            mk(r"\[([^\]\n]+)\]\((?:(?:[^()\n]|\([^()\n]*\))*\)|[^\n]*(?![\s\S]))"),
            RuleRepl::Group1,
        ),
        (mk(r"\[([^\]\n]+)\]\[[^\]\n]*\]"), RuleRepl::Group1),
        (
            mk(r"(?i)<((?:https?|ftp|mailto):[^>\s]+|[^<>\s@]+@[^<>\s@]+\.[^<>\s@]+)>"),
            RuleRepl::Group1,
        ),
        (mk(r"(?i)<br\s*/?>"), RuleRepl::Newline),
        (
            mk(
                r"(?i)</?(?:p|div|ul|ol|li|h[1-6]|blockquote|pre|table|thead|tbody|tr|td|th|hr|details|summary)\b[^<>\n]*(?:>|(?![\s\S]))",
            ),
            RuleRepl::Newline,
        ),
        (
            mk(
                r"(?i)</?(?:a|b|i|u|s|em|strong|del|ins|code|kbd|mark|small|sub|sup|span|img)\b[^<>\n]*(?:>|(?![\s\S]))",
            ),
            RuleRepl::Empty,
        ),
        (
            mk(&format!(
                r"(^|[^{AW}*])\*\*\*(?=[^\s*])([\s\S]*?[^\s*])\*\*\*(?!\*)"
            )),
            RuleRepl::Groups1And2,
        ),
        (
            mk(&format!(
                r"(^|[^{AW}*])\*\*(?=[^\s*)\]}}.,;:!?/\\|>=+-])([\s\S]*?[^\s*])\*\*(?!\*)"
            )),
            RuleRepl::Groups1And2,
        ),
        (
            mk(&format!(
                r"(^|[^{AW}])__(?=[^\s_)\]}}.,;:!?/\\|>=+-])([\s\S]*?[^\s_])__(?![{AW}/(]|\.[{AW}])"
            )),
            RuleRepl::Groups1And2,
        ),
        (
            mk(&format!(
                r"(^|[^{AW}*])\*(?=[^\s*)\]}}.,;:!?/\\|>=+-])([^*\n]*?[^\s*])\*(?![{AW}*])"
            )),
            RuleRepl::Groups1And2,
        ),
        (
            mk(&format!(
                r"(^|[^{AW}])_(?=[^\s_)\]}}.,;:!?/\\|>=+-])([^_\n]*?[^\s_])_(?![{AW}])"
            )),
            RuleRepl::Groups1And2,
        ),
        (mk(r"~~(?=[^\s~])([\s\S]*?[^\s~])~~"), RuleRepl::Group1),
        (
            mk(r"(^|[\s\u{0080}-\u{10FFFF}])\*\*(?=[^\s*_~)\]}.,;:!?/\\|>=+-])(?![^\n]*\*\*)"),
            RuleRepl::Group1,
        ),
        (
            mk(r"(^|[\s\u{0080}-\u{10FFFF}])__(?=[^\s*_~)\]}.,;:!?/\\|>=+-])(?![^\n]*__)"),
            RuleRepl::Group1,
        ),
        (
            mk(r"(^|[\s\u{0080}-\u{10FFFF}])~~(?=[^\s*_~)\]}.,;:!?/\\|>=+-])(?![^\n]*~~)"),
            RuleRepl::Group1,
        ),
        (
            mk(r"(^|[\s\u{0080}-\u{10FFFF}])\*(?=[^\s*_~)\]}.,;:!?/\\|>=+-])(?![^\n]*\*)"),
            RuleRepl::Group1,
        ),
        // No `m` / `g` in JS: only the end of the whole string, once.
        (mk(r"[ \t]+(?:\*\*|__|~~)[ \t]*$"), RuleRepl::Empty),
    ];

    Rules {
        fence,
        held,
        ticks,
        restore,
        rules,
    }
});

fn group<'a>(caps: &'a Captures<'a, str>, i: usize) -> &'a str {
    caps.get(i).map(|m| m.as_str()).unwrap_or("")
}

fn apply_rule(repl: &RuleRepl, caps: &Captures<'_, str>) -> String {
    match repl {
        RuleRepl::Empty => String::new(),
        RuleRepl::Group1 => group(caps, 1).to_owned(),
        RuleRepl::Group1Dash => format!("{}- ", group(caps, 1)),
        RuleRepl::Newline => "\n".to_owned(),
        RuleRepl::TableRow => group(caps, 1).replace('|', " "),
        RuleRepl::Groups1And2 => format!("{}{}", group(caps, 1), group(caps, 2)),
    }
}

fn strip_markdown_inner(raw: &str) -> Result<String, Box<fancy_regex::Error>> {
    let rules = &*RULES;
    let mut held: Vec<String> = Vec::new();
    let mut hold = |words: String| -> String {
        let index = held.len();
        held.push(words);
        format!("{HOLD_OPEN}{index}{HOLD_CLOSE}")
    };

    let mut text: String = raw
        .chars()
        .filter(|&c| c != HOLD_OPEN && c != HOLD_CLOSE)
        .collect();
    text = text.replace("\r\n", "\n").replace('\r', "\n");

    text = rules
        .fence
        .replace_all(&text, |caps: &Captures<'_, str>| {
            let code = group(caps, 2);
            let code = code.strip_suffix('\n').unwrap_or(code);
            hold(code.to_owned())
        })
        .into_owned();

    text = rules
        .held
        .replace_all(&text, |caps: &Captures<'_, str>| {
            if let Some(escaped) = caps.get(1) {
                hold(escaped.as_str().to_owned())
            } else {
                hold(group(caps, 3).trim().to_owned())
            }
        })
        .into_owned();

    text = rules.ticks.replace_all(&text, "").into_owned();

    for (pattern, repl) in &rules.rules {
        // Last rule has no `g` in JS; replace once. All others are global.
        text = if matches!(repl, RuleRepl::Empty)
            && pattern.as_str() == r"[ \t]+(?:\*\*|__|~~)[ \t]*$"
        {
            pattern
                .replace(&text, |caps: &Captures<'_, str>| apply_rule(repl, caps))
                .into_owned()
        } else {
            pattern
                .replace_all(&text, |caps: &Captures<'_, str>| apply_rule(repl, caps))
                .into_owned()
        };
    }

    let restored = rules
        .restore
        .replace_all(&text, |caps: &Captures<'_, str>| {
            let index: usize = group(caps, 1).parse().unwrap_or(usize::MAX);
            held.get(index)
                .cloned()
                .unwrap_or_else(|| format!("{HOLD_OPEN}{index}{HOLD_CLOSE}"))
        });
    Ok(restored.into_owned())
}

/// Strip Markdown markers for a notification body. Matches the page oracle; returns `raw` on error.
pub fn strip_markdown(raw: &str) -> String {
    match strip_markdown_inner(raw) {
        Ok(text) => text,
        Err(_) => raw.to_owned(),
    }
}

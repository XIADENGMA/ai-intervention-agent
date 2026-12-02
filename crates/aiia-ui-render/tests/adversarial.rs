//! Inputs that are built to be slow or to break a parser: the page must stay up on every one of
//! them, and the markup must stay safe.
//!
//! A message is cut off at 200,000 characters, so every case here is that long at most. The
//! old parser was quadratic on some of these shapes, and its page carried guards for them
//! (`cjkFriendlyEmphasis` in `dom-security.js`). The new one must not be, and a case that takes
//! many seconds even in a debug build is a failure.

use std::time::{Duration, Instant};

use aiia_ui_render::limits::{MARKDOWN_MAX_CHARS, exceeds_markdown_limit};
use aiia_ui_render::render;

/// What a debug build may take for one case. A quadratic parser needs minutes at this size.
const SLOW: Duration = Duration::from_secs(20);

/// `piece` repeated until the text is as long as the cap allows, counted in UTF-16 units.
fn repeated(piece: &str) -> String {
    after("", piece)
}

/// `prefix`, then `piece` repeated until the text is as long as the cap allows.
fn after(prefix: &str, piece: &str) -> String {
    let room = MARKDOWN_MAX_CHARS - prefix.encode_utf16().count();
    format!(
        "{prefix}{}",
        piece.repeat(room / piece.encode_utf16().count())
    )
}

fn nested(open: &str, close: &str, depth: usize) -> String {
    format!("{}x{}", open.repeat(depth), close.repeat(depth))
}

fn shapes() -> Vec<(&'static str, String)> {
    let mut table = String::from("|");
    table.push_str(&"a|".repeat(30_000));
    table.push_str("\n|");
    table.push_str(&"-|".repeat(30_000));
    table.push_str("\n|");
    table.push_str(&"b|".repeat(30_000));
    let mut staircase = String::new();
    for depth in 0..600 {
        staircase.push_str(&" ".repeat(depth.min(500)));
        staircase.push_str("- x\n");
    }
    vec![
        ("asterisks", repeated("*")),
        ("underscores", repeated("_")),
        ("tildes", repeated("~")),
        ("backticks", repeated("`")),
        ("backtick words", repeated("`a")),
        ("open brackets", repeated("[")),
        ("links that never close", repeated("[a](")),
        ("images that never close", repeated("![")),
        ("brackets and parentheses", repeated("[a]()")),
        ("open angle brackets", repeated("<")),
        ("open tags", repeated("<a ")),
        ("closed tags", repeated("<b>")),
        ("quote markers", repeated(">")),
        ("quote markers and spaces", repeated("> ")),
        ("bullet markers", repeated("- ")),
        ("ordered markers", repeated("1. ")),
        ("task markers", repeated("- [ ] ")),
        ("headings", repeated("#")),
        ("heading lines", repeated("# a\n")),
        ("blank lines", repeated("\n")),
        ("spaces", repeated(" ")),
        ("tabs", repeated("\t")),
        ("space and newline", repeated(" \n")),
        ("hard breaks", repeated("a  \n")),
        ("table of 30,000 columns", table),
        ("table rows", after("|a|b|\n|-|-|\n", "|1|2|\n")),
        ("definitions", repeated("[a]: b\n")),
        ("references", repeated("[a][b]")),
        (
            "definitions and references",
            after("[a]: http://x.test\n\n", "[a] "),
        ),
        ("slot tokens", repeated("%%AIIA_MATH_SLOT_0%%")),
        (
            "slot tokens with a formula",
            after("$a$ ", "%%AIIA_MATH_SLOT_0%%"),
        ),
        ("dollar signs", repeated("$")),
        ("dollar pairs", repeated("$a$ ")),
        ("double dollar pairs", repeated("$$a$$ ")),
        ("open dollars", repeated("$a ")),
        ("open parenthesis formulas", repeated("\\(")),
        ("open bracket formulas", repeated("\\[")),
        ("entities", repeated("&amp;")),
        ("entity starts", repeated("&#")),
        ("long entity names", repeated("&abcdefghijklmnopqrstuvwxyz")),
        ("web addresses", repeated("http://a.b/ ")),
        ("addresses without a scheme", repeated("www.a.b ")),
        ("mail addresses", repeated("a@b.c ")),
        ("at signs", repeated("a@")),
        ("nested emphasis", repeated("*a ")),
        ("nested strong", repeated("**a ")),
        ("mixed emphasis", repeated("*_a ")),
        ("emphasis in CJK", repeated("\u{4e2d}*\u{6587}*")),
        ("strike", repeated("~~a ")),
        ("single tilde", repeated("~a ")),
        ("fences", repeated("```\n")),
        ("fences with an info string", repeated("```js\n")),
        ("tilde fences", repeated("~~~\n")),
        ("indented code", repeated("    a\n")),
        ("setext lines", repeated("a\n===\n")),
        ("thematic breaks", repeated("---\n")),
        ("tag lines", repeated("<a>\n")),
        ("tag lines and underlines", repeated("<a>\n---\n")),
        ("tag lines in lists", repeated("- <a>\n  <b>\n")),
        ("tag lines indented with tabs", repeated("- a\n\t<b>\n")),
        ("tag lines above dashes", repeated("<a>\nb\n---\n")),
        ("definitions above dashes", repeated("[a]: b\n---\n")),
        ("block tag lines", repeated("<div>\n")),
        ("comments", repeated("<!--\n")),
        ("raw break tags", repeated("<br>")),
        ("backslashes", repeated("\\")),
        ("backslash escapes", repeated("\\*")),
        ("one long word", repeated("a")),
        ("one long CJK word", repeated("\u{4e2d}")),
        ("emoji", repeated("\u{1f600}")),
        ("replacement characters", repeated("\u{fffd}")),
        ("NUL characters", repeated("\u{0}")),
        ("carriage returns", repeated("\r")),
        ("carriage returns and line feeds", repeated("\r\n")),
        ("bidi controls", repeated("\u{202e}a")),
        ("zero-width joiners", repeated("a\u{200d}")),
        ("combining marks", after("a", "\u{301}")),
        (
            "percent signs in addresses",
            repeated("[a](http://x.test/%) "),
        ),
        (
            "long destinations",
            format!("[a](http://x.test/{})", "a".repeat(190_000)),
        ),
        (
            "long link text",
            format!("[{}](http://x.test)", "a".repeat(190_000)),
        ),
        (
            "long image alt",
            format!("![{}](http://x.test/a.png)", "a".repeat(190_000)),
        ),
        (
            "long title",
            format!("[a](http://x.test \"{}\")", "a".repeat(190_000)),
        ),
        (
            "long info string",
            format!("```{}\nx\n```", "a".repeat(190_000)),
        ),
        ("nested quotes", nested("> ", "", 90_000)),
        ("nested bullets", nested("- ", "", 90_000)),
        ("nested thematic marks", nested("- * ", "", 45_000)),
        (
            "blank lines in a deep fence",
            format!("{}```\n{}", "- ".repeat(70_000), "\n".repeat(50_000)),
        ),
        ("nested emphasis marks", nested("*a ", "", 60_000)),
        ("nested brackets", nested("[", "]", 90_000)),
        ("nested links", nested("[a](http://x.test) [", "]", 5_000)),
        ("nested parentheses", nested("[a](b(", "))", 24_000)),
        ("nested angle brackets", nested("<", ">", 90_000)),
        ("list staircase", staircase),
        ("alternating markers", repeated("> - 1. ")),
        ("quote then list", repeated("> - ")),
    ]
}

#[test]
fn every_shape_renders_within_the_time_and_stays_safe() {
    let mut slowest = (Duration::ZERO, "");
    for (name, text) in shapes() {
        assert!(
            !exceeds_markdown_limit(&text),
            "{name} is over the cap and would not be parsed"
        );
        let started = Instant::now();
        let out = render(&text);
        let took = started.elapsed();
        assert!(took < SLOW, "{name} took {took:?}");
        if took > slowest.0 {
            slowest = (took, name);
        }
        if took > Duration::from_millis(300) {
            eprintln!("{name}: {took:?}");
        }
        assert!(
            !out.html.contains("<script") && !out.html.contains("javascript:"),
            "{name}: unsafe markup"
        );
    }
    eprintln!("slowest: {} took {:?}", slowest.1, slowest.0);
}

#[test]
fn a_message_over_the_cap_is_never_parsed() {
    let over = "[a](".repeat(MARKDOWN_MAX_CHARS / 4 + 1);
    let started = Instant::now();
    let out = render(&over);
    assert!(started.elapsed() < Duration::from_secs(5));
    assert!(
        out.html
            .starts_with("<div class=\"code-block-container\"><pre class=\"aiia-plain-prompt\">")
    );
    assert_eq!(out.code_blocks.len(), 1);
    assert_eq!(out.code_blocks[0].text, over);
}

#[test]
fn the_cap_counts_utf16_units_as_the_old_page_does() {
    // A script reads `length` in UTF-16 units, so an emoji counts for two.
    let under = "\u{1f600}".repeat(MARKDOWN_MAX_CHARS / 2);
    let over = "\u{1f600}".repeat(MARKDOWN_MAX_CHARS / 2 + 1);
    assert!(!exceeds_markdown_limit(&under) && exceeds_markdown_limit(&over));
    assert!(render(&under).html.starts_with("<p>"));
    assert!(
        render(&over)
            .html
            .starts_with("<div class=\"code-block-container\">")
    );
}

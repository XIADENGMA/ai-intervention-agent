//! Replays `contract/vectors/ui_render_rules.json.gz`, `ui_render_math.json.gz` and
//! `ui_render_passes.json.gz`, recorded from the old page by
//! `tools/golden/js/ui_render_rules.mjs`.
//!
//! The corpus replay compares whole prompts, so a difference there can come from the Markdown
//! parser. These tests compare one rule at a time on the same inputs that the old functions got:
//! how a link and an image are classified, how a destination is cleaned, the strike rule, the
//! language of a code block, the size cap, the plain view, the math guard and its restore, and the
//! DOM passes on the markup of `marked`. The rules are plain functions, so every case must match.

mod common;

use std::collections::HashMap;

use aiia_contract::vectors::{self, Replay};
use aiia_ui_render::limits::{MARKDOWN_MAX_CHARS, exceeds_markdown_limit, plain_text_block};
use aiia_ui_render::links::{
    ImageKind, LinkKind, classify_prompt_image, classify_prompt_link, code_language,
};
use aiia_ui_render::math_slots;
use aiia_ui_render::passes;
use aiia_ui_render::strike::{self, Piece};
use aiia_ui_render::{HostUrlCheck, render};
use common::{Mode, Page, text_content, tokens};
use serde_json::{Value, json};

fn rules() -> Value {
    vectors::load("ui_render_rules").expect("load ui_render_rules")
}

fn list<'a>(data: &'a Value, key: &str) -> &'a [Value] {
    data[key].as_array().unwrap_or_else(|| panic!("{key} list"))
}

#[test]
fn links_are_classified_as_the_old_page_does() {
    let data = rules();
    let mut replay = Replay::new();
    for case in list(&data, "link_kinds") {
        let href = case["href"].as_str().expect("href");
        let kind = match classify_prompt_link(href) {
            LinkKind::Text => "text",
            LinkKind::Keep => "keep",
            LinkKind::NewTab => "new-tab",
        };
        replay.check("link", &json!(href), &json!(kind), &case["kind"]);
    }
    replay.finish("link classification");
}

#[test]
fn images_are_classified_as_the_old_page_does() {
    let data = rules();
    let mut replay = Replay::new();
    let mut idna = 0;
    for case in list(&data, "image_kinds") {
        let src = case["src"].as_str().expect("src");
        let kind = match classify_prompt_image(src, &HostUrlCheck) {
            ImageKind::Keep => "keep",
            ImageKind::Drop => "drop",
        };
        // The URL standard maps a host with non-ASCII characters through IDNA, and the host
        // check has no table for it, so it counts such a host as valid. The old page may drop
        // a source that the host check keeps, and only that, and only for a source with
        // non-ASCII text. The browser check of the page is exact.
        if kind == "keep" && case["kind"] == "drop" && !src.is_ascii() {
            idna += 1;
            continue;
        }
        replay.check("image", &json!(src), &json!(kind), &case["kind"]);
    }
    replay.finish("image classification");
    assert!(idna > 0, "the allowance is still needed");
}

fn escape_text(text: &str) -> String {
    text.replace('&', "&amp;")
        .replace('<', "&lt;")
        .replace('>', "&gt;")
}

/// `text` with every `%` that does not start an escape written as `%25`.
fn with_lone_percents_escaped(text: &str) -> String {
    let mut out = String::with_capacity(text.len());
    for (at, ch) in text.char_indices() {
        let starts_escape = text
            .as_bytes()
            .get(at + 1..at + 3)
            .is_some_and(|hex| hex.iter().all(u8::is_ascii_hexdigit));
        if ch == '%' && !starts_escape {
            out.push_str("%25");
        } else {
            out.push(ch);
        }
    }
    out
}

/// The address of a web link is what `cleanUrl` of `marked` wrote, except that a `%` which does
/// not start an escape is written as `%25` (the accepted class `lone-percent`). The base keeps
/// every string a web link, so that the passes leave the address in place.
#[test]
fn destinations_are_written_as_marked_wrote_them() {
    const BASE: &str = "http://x.test/";
    let data = rules();
    let mut replay = Replay::new();
    let mut lone = 0;
    for case in list(&data, "clean_urls") {
        let href = case["href"].as_str().expect("href");
        // A destination between angle brackets holds no line end, no bracket and no backslash.
        if href.contains(['\n', '\r', '<', '>', '\\']) {
            continue;
        }
        // Two other accepted classes: `comrak` trims blanks at the end of a destination, and it
        // reads a NUL as U+FFFD.
        if href.contains('\0') || href.ends_with([' ', '\t']) {
            continue;
        }
        let cleaned = case["cleaned"].as_str().expect("cleaned");
        let address = with_lone_percents_escaped(&format!("{BASE}{cleaned}"));
        lone += usize::from(address != format!("{BASE}{cleaned}"));
        let want = format!(
            "<p><a href=\"{}\" target=\"_blank\" rel=\"noopener noreferrer\">a</a></p>\n",
            escape_text(&address).replace('"', "&quot;")
        );
        let shown = render(&format!("[a](<{BASE}{href}>)"));
        replay.check(
            "destination",
            &json!(href),
            &json!(tokens(&shown.html, Mode::Strict, Page::Keep)),
            &json!(tokens(&want, Mode::Strict, Page::Keep)),
        );
    }
    replay.finish("destination");
    assert!(lone > 0, "the lone percent is still a difference");
}

#[test]
fn strike_rule_matches_the_old_page() {
    let data = rules();
    let mut replay = Replay::new();
    for case in list(&data, "strike") {
        let text = case["text"].as_str().expect("text");
        let mut html = String::from("<p>");
        for piece in strike::split(text) {
            match piece {
                Piece::Text(part) => html.push_str(&escape_text(part)),
                Piece::Deleted(part) => {
                    html.push_str("<del>");
                    html.push_str(&escape_text(part));
                    html.push_str("</del>");
                }
            }
        }
        html.push_str("</p>");
        let want = case["html"].as_str().expect("html");
        replay.check(
            "strike",
            &json!(text),
            &json!(tokens(&html, Mode::Strict, Page::Keep)),
            &json!(tokens(want, Mode::Strict, Page::Keep)),
        );
    }
    replay.finish("strike");
}

#[test]
fn code_language_matches_the_toolbar_label() {
    let data = rules();
    let mut replay = Replay::new();
    for case in list(&data, "code_language") {
        let class_name = case["class_name"].as_str().expect("class_name");
        let language = code_language(class_name);
        let label = (language != "text").then(|| language.to_uppercase());
        replay.check(
            "code_language",
            &json!(class_name),
            &json!(label),
            &case["label"],
        );
    }
    replay.finish("code_language");
}

#[test]
fn size_cap_matches_the_old_page() {
    let data = rules();
    let mut replay = Replay::new();
    for case in list(&data, "limit") {
        let chunk = case["chunk"].as_str().expect("chunk");
        let times = usize::try_from(case["times"].as_u64().expect("times")).expect("times fits");
        let text = chunk.repeat(times);
        replay.check(
            "limit",
            &json!({ "chunk": chunk, "times": times }),
            &json!(exceeds_markdown_limit(&text)),
            &case["exceeds"],
        );
    }
    replay.finish("size cap");
    assert_eq!(MARKDOWN_MAX_CHARS, 200_000);
}

#[test]
fn a_message_over_the_cap_is_one_plain_block() {
    let text = format!("# not a heading\n{}", "a".repeat(MARKDOWN_MAX_CHARS));
    let shown = render(&text);
    assert_eq!(shown.html, plain_text_block(&text));
    assert!(!shown.has_math);
    assert_eq!(shown.code_blocks.len(), 1);
    assert_eq!(shown.code_blocks[0].language, "text");
    assert_eq!(shown.code_blocks[0].text, text);
    assert!(shown.images.is_empty());
    let at_the_cap = format!(
        "# heading{}",
        "a".repeat(MARKDOWN_MAX_CHARS - "# heading".len())
    );
    assert!(render(&at_the_cap).html.starts_with("<h1>"));
}

/// The tokens of a plain view with its text run replaced by a mark. The recorded page holds the
/// text in its DOM, and a serialized copy of it changes a carriage return when it is parsed, so
/// the text is compared on its own.
fn shell(markup: &str, page: Page) -> Vec<String> {
    tokens(markup, Mode::Strict, page)
        .into_iter()
        .map(|token| {
            if token.starts_with('"') {
                "text".to_owned()
            } else {
                token
            }
        })
        .collect()
}

#[test]
fn plain_view_matches_the_old_page() {
    let data = rules();
    let mut replay = Replay::new();
    for case in list(&data, "plain") {
        let text = case["text"].as_str().expect("text");
        let block = plain_text_block(text);
        replay.check(
            "plain structure",
            &json!(text),
            &json!(shell(&block, Page::Keep)),
            &json!(shell(
                case["html"].as_str().expect("html"),
                Page::DropAdditions
            )),
        );
        // The parser of a page drops a NUL from text. The recorded DOM has it, so it is
        // compared without it.
        let held = case["code_text"]
            .as_str()
            .expect("code_text")
            .replace('\0', "");
        replay.check(
            "plain text",
            &json!(text),
            &json!(text_content(&block)),
            &json!(held),
        );
        replay.check("plain copy", &json!(text), &json!(text), &case["copied"][0]);
    }
    replay.finish("plain view");
}

/// The prompts of the corpus and the random documents, by case name.
fn prompts() -> HashMap<String, String> {
    let mut all = HashMap::new();
    for (file, set) in [
        ("ui_render_corpus", "corpus"),
        ("ui_render_corpus", "extra"),
        ("ui_render_fuzz", "fuzz"),
    ] {
        let data = vectors::load(file).expect("load vectors");
        for case in data[set].as_array().expect("cases") {
            all.insert(
                case["name"].as_str().expect("name").to_owned(),
                case["text"].as_str().expect("text").to_owned(),
            );
        }
    }
    all
}

fn segments_of(value: &Value) -> Vec<String> {
    value
        .as_array()
        .expect("segments")
        .iter()
        .map(|one| one.as_str().expect("segment").to_owned())
        .collect()
}

#[test]
fn math_guard_matches_the_old_page() {
    let data = vectors::load("ui_render_math").expect("load ui_render_math");
    let prompts = prompts();
    let mut replay = Replay::new();
    for case in list(&data, "guard") {
        let name = case["name"].as_str().expect("name");
        let text = prompts.get(name).expect("prompt of the case");
        let guard = math_slots::protect(text);
        let want_text = case["guarded"].as_str().unwrap_or(text);
        replay.check(
            "guarded text",
            &json!(name),
            &json!(guard.text),
            &json!(want_text),
        );
        replay.check(
            "segments",
            &json!(name),
            &json!(guard.segments),
            &case["segments"],
        );
    }
    replay.finish("math guard");
}

#[test]
fn math_restore_matches_the_old_page() {
    let data = vectors::load("ui_render_math").expect("load ui_render_math");
    let mut replay = Replay::new();
    let cases = list(&data, "restore");
    assert!(cases.len() > 100, "the set holds restores");
    for case in cases {
        let name = case["name"].as_str().expect("name");
        let raw = case["raw"].as_str().expect("raw");
        let restored = math_slots::restore(raw, &segments_of(&case["segments"]));
        replay.check(
            "restored markup",
            &json!(name),
            &json!(restored.html),
            &case["restored"],
        );
    }
    replay.finish("math restore");
}

/// Markup that the old page keeps and the passes drop on purpose: the passes write only what the
/// formatter of the page writes. Prism puts a class on a `pre` and spans inside a `code`, and
/// the page does that after this crate. A class on a `code` that does not start with
/// `language-` is not written by the formatter either.
const DROPPED_ON_PURPOSE: [&str; 4] = [
    "fragment:code_with_inline_markup",
    "fragment:code_with_span_tokens",
    "fragment:code_pre_with_class",
    "fragment:code_language_none",
];

#[test]
fn dom_passes_match_the_old_page() {
    let data = vectors::load("ui_render_passes").expect("load ui_render_passes");
    let mut replay = Replay::new();
    let mut seen_on_purpose = 0;
    for case in list(&data, "cases") {
        let name = case["name"].as_str().expect("name");
        let markup = case["markup"].as_str().expect("markup");
        let done = passes::apply(markup, &HostUrlCheck);
        let want = tokens(
            case["html"].as_str().expect("html"),
            Mode::Strict,
            Page::DropAdditions,
        );
        let got = tokens(&done.html, Mode::Strict, Page::Keep);
        if DROPPED_ON_PURPOSE.contains(&name) {
            assert_ne!(got, want, "{name} is no longer different");
            seen_on_purpose += 1;
            continue;
        }
        replay.check(
            "markup",
            &json!({ "name": name, "markup": markup }),
            &json!(got),
            &json!(want),
        );
        let copied: Vec<&str> = done
            .code_blocks
            .iter()
            .map(|block| block.text.as_str())
            .collect();
        replay.check("copy texts", &json!(name), &json!(copied), &case["copied"]);
        let zoomable: Vec<Value> = done
            .images
            .iter()
            .filter(|image| image.zoomable)
            .map(|image| json!({ "src": image.src, "alt": image.alt }))
            .collect();
        replay.check(
            "zoomable images",
            &json!(name),
            &json!(zoomable),
            &case["zoomable"],
        );
    }
    replay.finish("dom passes");
    assert_eq!(seen_on_purpose, DROPPED_ON_PURPOSE.len());
}

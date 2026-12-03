//! The words of the new-task hint go into the page as text, never as markup.
//!
//! The old page built the card with `textContent` for the words and with `innerHTML` for its
//! hand-written icon only. A translation that held a tag must show as a tag. The card of the Rust
//! page is built in `tabs/hint.rs`, which only runs in a browser, so this test holds the two
//! facts that make the rule: the label is kept as it is (no escaping, no stripping), and the
//! file sets markup in one place, for the icon that is a constant of the file.
//!
//! Python test: `test_multi_task_new_task_hint_xss_r452.py`. Its text-not-HTML and its source
//! checks are these two tests. The replacement of a hint that shows and its timer are rows B-14 of
//! `tools/browser/s3_tabs.mjs`, and the English words without a translation are in `ui_task_diff`.

use std::path::PathBuf;

use aiia_ui_core::task_diff::hint_label;

#[test]
fn a_translation_with_markup_is_kept_as_it_is() {
    for text in [
        "<img src=x onerror=alert(1)>",
        "<b>3</b> neue Fragen",
        "a &amp; b",
        "</span><script>1</script>",
    ] {
        assert_eq!(hint_label(text, 3), text);
    }
}

#[test]
fn the_card_sets_markup_for_its_icon_and_nothing_else() {
    let path = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("src/tabs/hint.rs");
    let source = std::fs::read_to_string(path).expect("the hint source is readable");
    let calls: Vec<&str> = source
        .lines()
        .filter(|line| line.contains("set_html(") || line.contains("set_inner_html("))
        .collect();
    assert_eq!(
        calls.len(),
        1,
        "markup is set in more than one place: {calls:?}"
    );
    assert!(
        calls[0].contains("TrustedHtml::new(ICON"),
        "the one place sets something other than the icon: {}",
        calls[0]
    );
    assert!(
        source.contains("const ICON: &str = include_str!(\"new_task_icon.svg\")"),
        "the icon is no longer a file of the crate"
    );
    assert!(
        source.contains("dom::set_text(&text, label)"),
        "the words of the hint no longer go in as text"
    );
}

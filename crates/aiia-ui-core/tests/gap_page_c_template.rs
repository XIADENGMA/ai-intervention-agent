//! Facts of the page template that other scripts rely on.
//!
//! The Python tests read `web_ui.html` as text (`test_bug6_config_path_input_i18n_override.py`,
//! `test_i18n_dynamic_content_guard_r709.py`, `test_feat_cycle10_theme_cross_tab_sync.py`). The
//! template is rewritten for the Rust page, so these are the facts that the rewrite has to keep.

use aiia_ui_core::theme::STORAGE_KEY;

const TEMPLATE: &str = include_str!("../../../src/ai_intervention_agent/templates/web_ui.html");

/// The value of the attribute `name` of the tag that holds `id="…"`.
fn attribute_of(html: &str, id: &str, name: &str) -> Option<String> {
    let start = html.find(&format!("id=\"{id}\""))?;
    let tag_start = html[..start].rfind('<')?;
    let tag_end = start + html[start..].find('>')?;
    let tag = &html[tag_start..tag_end];
    let at = tag.find(&format!("{name}=\""))? + name.len() + 2;
    let end = at + tag[at..].find('"')?;
    Some(tag[at..end].to_owned())
}

/// (id, attribute, key): a placeholder that the first translation pass turns into text. The
/// script that writes the real content takes the attribute away again, so the template must
/// carry it for the first screen to follow the language.
const PLACEHOLDERS: [(&str, &str, &str); 2] = [
    ("description", "data-i18n", "page.loading"),
    ("config-file-path", "data-i18n-value", "page.loading"),
];

#[test]
fn the_loading_placeholders_carry_the_key_that_the_first_pass_translates() {
    for (id, name, want) in PLACEHOLDERS {
        assert_eq!(
            attribute_of(TEMPLATE, id, name).as_deref(),
            Some(want),
            "#{id} {name}"
        );
    }
}

#[test]
fn the_countdown_text_is_written_by_the_script_and_not_by_the_template() {
    for needle in ["id=\"countdown-text\"", "data-i18n=\"page.countdown\""] {
        assert!(!TEMPLATE.contains(needle), "the template holds {needle}");
    }
}

#[test]
fn the_script_of_the_first_paint_reads_the_key_that_the_page_writes() {
    // test_uses_same_storage_key_as_anti_fouc: the inline script sets `data-theme` before the page
    // draws, from the same storage key that the theme manager writes.
    let read = format!("localStorage.getItem(\"{STORAGE_KEY}\")");
    assert!(
        TEMPLATE.contains(&read),
        "the template does not hold {read}"
    );
}

#[test]
fn the_helper_reads_the_attribute_of_the_tag_with_the_id_and_no_other() {
    let html = "<p data-i18n=\"a\"></p><div\n id=\"x\"\n data-i18n=\"b\"\n></div><i data-i18n=\"c\" id=\"y\"/>";
    assert_eq!(attribute_of(html, "x", "data-i18n").as_deref(), Some("b"));
    assert_eq!(attribute_of(html, "y", "data-i18n").as_deref(), Some("c"));
    assert_eq!(attribute_of(html, "x", "data-i18n-value"), None);
    assert_eq!(attribute_of(html, "z", "data-i18n"), None);
}

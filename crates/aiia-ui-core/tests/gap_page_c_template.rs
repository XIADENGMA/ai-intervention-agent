//! Facts of the page template that other scripts rely on.
//!
//! The Python tests read `web_ui.html` as text (`test_bug6_config_path_input_i18n_override.py`,
//! `test_i18n_dynamic_content_guard_r709.py`, `test_feat_cycle10_theme_cross_tab_sync.py`,
//! `test_bark_loopback_pwa_redirect_r42.py` and the locale keys of
//! `test_language_route_says_when_the_file_cannot_take_the_change_r1069.py`). The template is
//! rewritten for the Rust page, so these are the facts that the rewrite has to keep.

use aiia_ui_core::theme::STORAGE_KEY;
use serde_json::Value;

const TEMPLATE: &str = include_str!("../../../src/ai_intervention_agent/templates/web_ui.html");
const EN: &str = include_str!("../../../src/ai_intervention_agent/static/locales/en.json");
const ZH_CN: &str = include_str!("../../../src/ai_intervention_agent/static/locales/zh-CN.json");
const ZH_TW: &str = include_str!("../../../src/ai_intervention_agent/static/locales/zh-TW.json");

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
fn the_template_holds_the_status_block_of_the_base_url_check() {
    // test_pwa_template_has_status_block: the four elements that the page script binds, and the
    // key that the translation pass needs to name the block.
    for id in [
        "bark-base-url-status-item",
        "bark-base-url-status-message",
        "bark-base-url-copy-btn",
        "bark-base-url-recheck-btn",
    ] {
        assert!(
            TEMPLATE.contains(&format!("id=\"{id}\"")),
            "the template has no #{id}"
        );
    }
    assert!(TEMPLATE.contains("settings.baseUrlStatusTitle"));
}

/// The texts of the base URL check, under `settings` in the locale files of the page.
const BASE_URL_KEYS: [&str; 9] = [
    "baseUrlStatusTitle",
    "baseUrlStatusOk",
    "baseUrlStatusLoopback",
    "baseUrlStatusUnreachable",
    "baseUrlSuggestLan",
    "baseUrlSuggestNoLan",
    "baseUrlCopyLan",
    "baseUrlCopied",
    "baseUrlRecheck",
];

#[test]
fn both_languages_of_the_page_have_the_texts_of_the_base_url_check() {
    // The page half of test_locale_keys_present_in_zh_cn_and_en. The VS Code locale files belong
    // to the panel, which stays JS.
    for (language, raw) in [("en", EN), ("zh-CN", ZH_CN)] {
        let locale: Value = serde_json::from_str(raw).expect("a locale file is JSON");
        for key in BASE_URL_KEYS {
            assert!(
                locale["settings"][key].is_string(),
                "{language}.json has no settings.{key}"
            );
        }
    }
}

#[test]
fn the_status_and_the_warning_name_the_address_with_the_placeholder() {
    // test_pwa_locale_url_placeholder: the script puts the address into `{url}`.
    for (language, raw) in [("en", EN), ("zh-CN", ZH_CN)] {
        let locale: Value = serde_json::from_str(raw).expect("a locale file is JSON");
        for key in ["baseUrlStatusOk", "baseUrlStatusLoopback"] {
            let text = locale["settings"][key].as_str().unwrap_or_default();
            assert!(
                text.contains("{url}"),
                "{language}.json settings.{key} has no {{url}}: {text:?}"
            );
        }
    }
}

#[test]
fn the_note_that_the_file_was_not_written_has_a_text_in_every_language() {
    // test_the_key_exists_in_every_language: the page says it with `t("settings.configNotPersisted")`.
    for (language, raw) in [("en", EN), ("zh-CN", ZH_CN), ("zh-TW", ZH_TW)] {
        let locale: Value = serde_json::from_str(raw).expect("a locale file is JSON");
        let text = locale["settings"]["configNotPersisted"]
            .as_str()
            .unwrap_or_default();
        assert!(
            !text.trim().is_empty(),
            "{language}.json has no settings.configNotPersisted"
        );
    }
}

#[test]
fn the_helper_reads_the_attribute_of_the_tag_with_the_id_and_no_other() {
    let html = "<p data-i18n=\"a\"></p><div\n id=\"x\"\n data-i18n=\"b\"\n></div><i data-i18n=\"c\" id=\"y\"/>";
    assert_eq!(attribute_of(html, "x", "data-i18n").as_deref(), Some("b"));
    assert_eq!(attribute_of(html, "y", "data-i18n").as_deref(), Some("c"));
    assert_eq!(attribute_of(html, "x", "data-i18n-value"), None);
    assert_eq!(attribute_of(html, "z", "data-i18n"), None);
}

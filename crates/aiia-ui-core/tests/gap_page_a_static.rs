//! The cases of the shortcut and dialog tests that read files which stay in the repository after
//! the cutover: the locale texts, `main.css`, and the tables of the cheat sheet (slice
//! `gap-page-a`). Each test makes the assertions of a Python test and names it in a comment.
//!
//! - `test_keyboard_shortcut_help_r144.py`: constants, locale keys, CSS selectors;
//! - `test_feat_ux_cycle22_unify_help_entrypoints_r267.py`: the rows of the table;
//! - `test_shortcuts_notification_body_completeness_invariant_r228.py`: `shortcuts.notifyBody`;
//! - `test_help_hint_says_what_the_key_does_r959.py`: the settings hint and the subtitle;
//! - `test_image_mime_whitelist_r122.py`: the page half of the whitelist.
//!
//! Cases with no test here, and why:
//!
//! - r144 `test_js_file_exists`, `test_iife_pattern`, the six `TestApiSurface` cases,
//!   `TestHtmlIntegration` (script tag with `defer` and a nonce), `TestTemplateContextWiring` and
//!   the three `TestSafeDomConstruction` cases read the source form of the old script, its tag in
//!   the template and the Python file that versions it. The Rust page has none of them. The
//!   behaviors that the forms stand for are locked elsewhere: the wasm export that opens the
//!   overlay (browser row D-24), the capture listener (browser row GPA-08 of
//!   `tools/browser/g_page_a.mjs`) and the text-only construction
//!   (`the_overlay_is_built_from_text_nodes_only` below).
//! - r228 `test_show_help_invokes_send_notification_with_notify_body` reads the console and
//!   notification fallback of `showHelp`, which runs only when the overlay script is missing. The
//!   Rust page always has the overlay, and no Rust code reads `shortcuts.notifyBody`.
//! - r122 has three sites of the whitelist. `image-upload.js` and `validation-utils.js` are one
//!   constant in Rust. `webview-ui.js` is the VS Code panel half.

use std::fs;
use std::path::{Path, PathBuf};

use aiia_ui_core::image_rules::SUPPORTED_IMAGE_TYPES;
use aiia_ui_core::shortcut_help::{OVERLAY_ID, SHORTCUTS, TRIGGER_KEY, overlay};
use serde_json::Value;

fn root() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("../..")
}

fn read(relative: &str) -> String {
    let path = root().join(relative);
    fs::read_to_string(&path).unwrap_or_else(|error| panic!("read {}: {error}", path.display()))
}

fn locale(name: &str) -> Value {
    let text = read(&format!(
        "src/ai_intervention_agent/static/locales/{name}.json"
    ));
    serde_json::from_str(&text).unwrap_or_else(|error| panic!("parse {name}.json: {error}"))
}

/// The dotted names of every leaf of a locale file, as `_load_flat` of r144 walks them.
fn flat(value: &Value) -> Vec<String> {
    fn walk(prefix: &str, value: &Value, out: &mut Vec<String>) {
        match value {
            Value::Object(map) => {
                for (key, inner) in map {
                    let name = if prefix.is_empty() {
                        key.clone()
                    } else {
                        format!("{prefix}.{key}")
                    };
                    walk(&name, inner, out);
                }
            }
            _ => out.push(prefix.to_owned()),
        }
    }
    let mut out = Vec::new();
    walk("", value, &mut out);
    out
}

fn text_at(data: &Value, section: &str, name: &str) -> String {
    data[section][name]
        .as_str()
        .unwrap_or_else(|| panic!("{section}.{name} is not text"))
        .to_owned()
}

// ---- r144: the constants and the table ----------------------------------------------------

// `test_overlay_id_constant` and `test_trigger_key_constant`.
#[test]
fn the_overlay_has_the_id_and_the_trigger_key_of_the_old_script() {
    assert_eq!(OVERLAY_ID, "aiia-keyboard-shortcut-help-overlay");
    assert_eq!(TRIGGER_KEY, "?");
}

fn table_keys() -> Vec<&'static str> {
    SHORTCUTS.iter().map(|row| row.i18n_key).collect()
}

// `test_shortcuts_array_names_the_core_keys`.
#[test]
fn the_table_names_the_core_keys() {
    for key in [
        "shortcuts.showHelp",
        "shortcuts.closeModal",
        "shortcuts.submitCtrlEnter",
        "shortcuts.submitEnter",
        "shortcuts.newline",
    ] {
        assert!(table_keys().contains(&key), "{key} is in the table");
    }
}

// r267 `test_shortcuts_array_contains_open_settings`, `..._next_task`, `..._prev_task`,
// `..._toggle_theme`. The four `_resolveShortcutLabel` cases read the literal branches of the
// console fallback, a source form that has no Rust counterpart.
#[test]
fn the_table_has_the_system_shortcuts() {
    for key in [
        "shortcuts.openSettings",
        "shortcuts.nextTask",
        "shortcuts.prevTask",
        "shortcuts.toggleTheme",
    ] {
        assert!(table_keys().contains(&key), "{key} is in the table");
    }
}

// r959 `test_the_cheatsheet_lists_the_binding_as_a_row`: the row of the binding is `Ctrl` `/`.
#[test]
fn the_table_lists_the_slash_binding_as_a_row() {
    assert!(
        SHORTCUTS
            .iter()
            .any(|row| row.keys == ["Ctrl", "/"] && row.i18n_key == "shortcuts.showHelp")
    );
}

// r144 `TestSafeDomConstruction`: the old script builds the overlay with `createElement` and
// `textContent`, never with markup. The tree of the overlay here is text and elements only, so a
// translation that holds markup stays text. The same text goes in as the title.
#[test]
fn the_overlay_is_built_from_text_nodes_only() {
    let markup = "<img src=x onerror=alert(1)>";
    let tree = overlay(false, &|_| markup.to_owned());
    fn walk(
        element: &aiia_ui_core::shortcut_help::Element,
        count: &mut usize,
        texts: &mut Vec<String>,
    ) {
        *count += 1;
        assert!(
            !["img", "script", "iframe", "style", "svg"].contains(&element.tag),
            "an element of the tree is <{}>",
            element.tag
        );
        if let Some(text) = &element.text {
            texts.push(text.clone());
        }
        for child in &element.children {
            walk(child, count, texts);
        }
    }
    let mut count = 0;
    let mut texts = Vec::new();
    walk(&tree, &mut count, &mut texts);
    assert!(
        count >= 5,
        "the overlay has at least five elements, as the old script made"
    );
    assert!(
        texts.iter().any(|text| text == markup),
        "the translation is text"
    );
}

// ---- r144: the locales ---------------------------------------------------------------------

// `test_zh_cn_has_new_keys`, `test_en_has_new_keys`.
#[test]
fn the_locales_have_the_new_keys_of_the_cheat_sheet() {
    for name in ["zh-CN", "en"] {
        let keys = flat(&locale(name));
        for key in [
            "shortcuts.helpSubtitle",
            "shortcuts.helpEscHint",
            "shortcuts.submitCtrlEnter",
            "shortcuts.submitEnter",
            "shortcuts.newline",
        ] {
            assert!(
                keys.iter().any(|have| have == key),
                "{name} is missing {key}"
            );
        }
    }
}

// `test_legacy_keys_still_present`.
#[test]
fn the_locales_keep_the_legacy_keys() {
    for name in ["zh-CN", "en"] {
        let keys = flat(&locale(name));
        for key in [
            "shortcuts.helpTitle",
            "shortcuts.showHelp",
            "shortcuts.closeModal",
        ] {
            assert!(
                keys.iter().any(|have| have == key),
                "must reuse legacy key {key} in {name}"
            );
        }
    }
}

// ---- r144: the CSS --------------------------------------------------------------------------

fn main_css() -> String {
    read("src/ai_intervention_agent/static/css/main.css")
}

/// `@media\s*\(max-width:\s*480px\)\s*\{[^}]*\.aiia-kshelp-card\s*\{` of r144, by hand.
fn has_480_collapse_of_the_card(css: &str) -> bool {
    let skip = |text: &str| text.trim_start().to_owned();
    css.match_indices("@media").any(|(at, _)| {
        let rest = skip(&css[at + "@media".len()..]);
        let Some(rest) = rest.strip_prefix("(max-width:") else {
            return false;
        };
        let rest = skip(rest);
        let Some(rest) = rest.strip_prefix("480px)") else {
            return false;
        };
        let rest = skip(rest);
        let Some(body) = rest.strip_prefix('{') else {
            return false;
        };
        // `[^}]*` cannot cross a closing brace.
        let head = body.split('}').next().unwrap_or("");
        head.match_indices(".aiia-kshelp-card")
            .any(|(at, selector)| skip(&head[at + selector.len()..]).starts_with('{'))
    })
}

// `test_overlay_selector_present`, `test_card_selector_present`, `test_key_selector_present`.
#[test]
fn main_css_styles_the_overlay_the_card_and_the_key() {
    let css = main_css();
    for selector in [
        ".aiia-kshelp-overlay {",
        ".aiia-kshelp-card {",
        ".aiia-kshelp-key {",
    ] {
        assert!(css.contains(selector), "main.css has {selector}");
    }
}

// `test_uses_css_variables_with_fallback`: `var(--text-primary, #` for portable theming.
#[test]
fn main_css_uses_variables_with_a_fallback_color() {
    let css = main_css();
    let found = css
        .match_indices("var(--text-primary,")
        .any(|(at, word)| css[at + word.len()..].trim_start().starts_with('#'));
    assert!(
        found,
        "var(--text-primary, #fallback) is the pattern for portable theming"
    );
}

// `test_responsive_breakpoint_present`: the card tightens its padding below 480 px.
#[test]
fn main_css_collapses_the_card_below_480_pixels() {
    assert!(has_480_collapse_of_the_card(&main_css()));
    // The scan sees a difference: a media query of another width or another rule is not it.
    assert!(!has_480_collapse_of_the_card(
        "@media (max-width: 600px) { .aiia-kshelp-card { padding: 1px } }"
    ));
    assert!(!has_480_collapse_of_the_card(
        "@media (max-width: 480px) { .other { a: b } } .aiia-kshelp-card { padding: 1px }"
    ));
    assert!(has_480_collapse_of_the_card(
        "@media  (max-width:  480px)  {\n .aiia-kshelp-card  {\n padding: 1px }\n}"
    ));
}

// ---- r228: shortcuts.notifyBody --------------------------------------------------------------

/// The bindings that the body must mention: `(fragment, name)` of `_REQUIRED_BINDINGS`.
const REQUIRED_BINDINGS: [(&str, &str); 7] = [
    ("Enter", "submit / Ctrl+Enter"),
    (",", "settings / Ctrl+,"),
    ("/", "help / Ctrl+/"),
    ("T", "toggle theme / T"),
    ("[", "previous task / ["),
    ("]", "next task / ]"),
    ("Esc", "close modal / Esc"),
];

/// `_MAX_BODY_LENGTH`: a notification widget truncates what is longer.
const MAX_BODY_LENGTH: usize = 250;

/// What is wrong with a body: one line for each rule of the five classes of r228. `chinese` says
/// that the console may be named `控制台`.
fn notify_body_problems(body: &str, chinese: bool) -> Vec<String> {
    let mut problems = Vec::new();
    if body.trim().is_empty() {
        problems.push("the body is empty".to_owned());
    }
    let missing: Vec<&str> = REQUIRED_BINDINGS
        .iter()
        .filter(|(fragment, _)| !body.contains(fragment))
        .map(|(_, name)| *name)
        .collect();
    if !missing.is_empty() {
        problems.push(format!("does not mention the bindings {missing:?}"));
    }
    let lower = body.to_lowercase();
    let console = lower.contains("console") || (chinese && body.contains("控制台"));
    if !console {
        problems.push("does not point at the console".to_owned());
    }
    let length = body.chars().count();
    if length > MAX_BODY_LENGTH {
        problems.push(format!("{length} characters is over {MAX_BODY_LENGTH}"));
    }
    if !body.contains("{{mod}}") {
        problems.push("lost the {{mod}} placeholder".to_owned());
    }
    problems
}

// `TestBodyExists`, `TestBodyMentionsEveryBinding`, `TestBodyMentionsConsole`,
// `TestBodyLengthSane` and `TestModPlaceholderPreserved`, each for `en` and `zh-CN`.
#[test]
fn the_notify_body_of_both_languages_is_complete() {
    for (name, chinese) in [("en", false), ("zh-CN", true)] {
        let body = text_at(&locale(name), "shortcuts", "notifyBody");
        assert_eq!(
            notify_body_problems(&body, chinese),
            Vec::<String>::new(),
            "{name}"
        );
    }
}

// The checks above see each fault that the five classes of r228 name.
#[test]
fn the_notify_body_check_sees_each_fault() {
    let good = "{{mod}}+Enter send, {{mod}}+, settings, {{mod}}+/ help, T theme, [ ] tasks, Esc close; see the console";
    assert!(notify_body_problems(good, false).is_empty());
    assert!(
        notify_body_problems("", false)
            .iter()
            .any(|p| p.contains("empty"))
    );
    assert!(
        notify_body_problems(&good.replace("Esc close;", ""), false)
            .iter()
            .any(|p| p.contains("Esc") || p.contains("close modal"))
    );
    assert!(
        notify_body_problems(&good.replace("see the console", ""), false)
            .iter()
            .any(|p| p.contains("console"))
    );
    assert!(
        notify_body_problems(&format!("{good}{}", "x".repeat(250)), false)
            .iter()
            .any(|p| p.contains("over"))
    );
    assert!(
        notify_body_problems(&good.replace("{{mod}}", "Ctrl"), false)
            .iter()
            .any(|p| p.contains("placeholder"))
    );
    // The Chinese body may name the console in Chinese. The English one may not.
    assert!(notify_body_problems("{{mod}} Enter , / T [ ] Esc 控制台", true).is_empty());
    assert!(!notify_body_problems("{{mod}} Enter , / T [ ] Esc 控制台", false).is_empty());
}

// ---- r959: the hints -------------------------------------------------------------------------

// `test_every_language_names_the_cheatsheet_and_the_text_field_exception`.
#[test]
fn the_settings_hint_says_what_the_key_does_in_every_language() {
    for (name, cheatsheet, field) in [
        ("en", "more shortcuts", "text box"),
        ("zh-CN", "更多快捷键", "输入框"),
        ("zh-TW", "更多快捷鍵", "輸入框"),
    ] {
        let text = text_at(&locale(name), "settings", "shortcutsFullHelpHint");
        assert!(text.contains(cheatsheet), "{name}: {text}");
        assert!(text.contains(field), "{name}: {text}");
        assert!(!text.to_lowercase().contains("console"), "{name}: {text}");
        assert!(!text.contains("控制台"), "{name}: {text}");
        for binding in ["Ctrl+/", "Cmd+/", "?"] {
            assert!(text.contains(binding), "{name} names {binding}: {text}");
        }
    }
}

// `test_every_language_names_the_binding_and_the_question_mark`.
#[test]
fn the_subtitle_of_the_cheat_sheet_names_both_ways_to_open_it() {
    for name in ["en", "zh-CN", "zh-TW"] {
        let text = text_at(&locale(name), "shortcuts", "helpSubtitle");
        for binding in ["Ctrl+/", "Cmd+/", "?"] {
            assert!(text.contains(binding), "{name} names {binding}: {text}");
        }
    }
}

// ---- r122: the whitelist of the page --------------------------------------------------------

/// `EXPECTED_MIME_WHITELIST`, in the literal order of the old script.
const EXPECTED_MIME_WHITELIST: [&str; 6] = [
    "image/jpeg",
    "image/jpg",
    "image/png",
    "image/gif",
    "image/webp",
    "image/bmp",
];

// `test_image_upload_js_matches_expected` and `test_validation_utils_js_matches_expected`: the two
// sites of the page are one constant here. `test_image_upload_js_has_no_svg` and
// `test_validation_utils_js_has_no_svg`: no SVG, because it can carry script.
// `test_image_upload_js_has_jpg_alias` and `test_validation_utils_js_has_jpg_alias`: both `jpeg`
// and `jpg`, because a few browsers and clipboards report `.jpg` files as `image/jpg`.
#[test]
fn the_whitelist_of_the_page_is_the_expected_list_without_svg_and_with_the_jpg_alias() {
    assert_eq!(SUPPORTED_IMAGE_TYPES, EXPECTED_MIME_WHITELIST);
    assert!(!SUPPORTED_IMAGE_TYPES.contains(&"image/svg+xml"));
    assert!(SUPPORTED_IMAGE_TYPES.contains(&"image/jpeg"));
    assert!(SUPPORTED_IMAGE_TYPES.contains(&"image/jpg"));
}

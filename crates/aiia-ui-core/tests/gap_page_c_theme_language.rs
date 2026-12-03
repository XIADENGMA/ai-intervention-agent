//! The theme button after a language switch.
//!
//! `test_language_switch_refreshes_script_built_texts_r885.py`, `TestThemeButton`. The translation
//! pass writes one generic sentence over the button. The page then asks the core what the button
//! shows, and the core answers with the label of the current setting. The words of the label come
//! from the locale files, which stay as they are.

use aiia_ui_core::theme::{InitInput, Label, Op, Theme, ThemeCore};
use serde_json::Value;

const EN: &str = include_str!("../../../src/ai_intervention_agent/static/locales/en.json");
const ZH_CN: &str = include_str!("../../../src/ai_intervention_agent/static/locales/zh-CN.json");

/// What `t(key)` answers for a dotted key of a locale file.
fn word(locale: &Value, key: &str) -> String {
    let found = key
        .split('.')
        .try_fold(locale, |at, part| at.get(part))
        .and_then(Value::as_str);
    found.unwrap_or_default().to_owned()
}

fn core_with(setting: &str, prefers_light: bool) -> ThemeCore {
    let mut core = ThemeCore::new();
    core.init(InitInput {
        prefers_light: Some(prefers_light),
        saved: Some(setting),
        default: &Theme::Auto,
        bound: &[],
    });
    core
}

/// (setting, the system prefers light, class `is-light`, class `is-auto`, label, key of the words)
const STATES: [(&str, bool, bool, bool, Label, &str); 5] = [
    ("auto", false, false, true, Label::Auto, "theme.auto"),
    ("auto", true, true, true, Label::Auto, "theme.auto"),
    ("light", false, true, false, Label::Light, "theme.light"),
    ("dark", true, false, false, Label::Dark, "theme.dark"),
    ("dark", false, false, false, Label::Dark, "theme.dark"),
];

#[test]
fn a_language_switch_asks_for_the_label_of_the_setting_and_for_nothing_else() {
    for (setting, system, light, auto, label, _) in STATES {
        let ops = core_with(setting, system).language_changed();
        assert_eq!(
            ops,
            vec![Op::Buttons { light, auto, label }],
            "{setting}, system prefers light: {system}"
        );
    }
}

#[test]
fn every_setting_is_named_in_the_language_that_the_page_switched_to() {
    for locale in [EN, ZH_CN] {
        let locale: Value = serde_json::from_str(locale).expect("a locale file is JSON");
        for (setting, system, _, _, label, key) in STATES {
            let ops = core_with(setting, system).language_changed();
            let [Op::Buttons { label: asked, .. }] = ops.as_slice() else {
                panic!("one write of the buttons, got {ops:?}");
            };
            assert_eq!(*asked, label);
            let shown = asked.text(|key| word(&locale, key));
            assert_eq!(shown, word(&locale, key), "{setting}");
            assert!(!shown.is_empty(), "{setting} has words in both languages");
        }
    }
}

#[test]
fn the_two_languages_name_each_setting_differently() {
    let en: Value = serde_json::from_str(EN).expect("a locale file is JSON");
    let zh: Value = serde_json::from_str(ZH_CN).expect("a locale file is JSON");
    for label in [Label::Auto, Label::Light, Label::Dark] {
        assert_ne!(
            label.text(|key| word(&en, key)),
            label.text(|key| word(&zh, key)),
            "{label:?}"
        );
    }
}

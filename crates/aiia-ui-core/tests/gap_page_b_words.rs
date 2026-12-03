//! The words, the shipped assets and the constants that the Python page tests of notifications,
//! sound and copy buttons read from files.
//!
//! The locale files, the HTML template and the style sheet stay after the cutover, and so do the
//! rules of `aiia_ui_core::{notify, sound}`. Each test names the Python file and the cases that it
//! keeps. The behavior of the page is locked elsewhere: `vectors_ui_gap_page_b_rules.rs` and the
//! `ui_gap_page_b` scenarios replay the exact inputs of the Python tests.

use std::fs;
use std::path::PathBuf;

use aiia_ui_core::notify::{self, NewTasks, Wording};
use aiia_ui_core::sound;
use serde_json::Value;

fn static_dir() -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../src/ai_intervention_agent")
}

fn text_of(relative: &str) -> String {
    let path = static_dir().join(relative);
    fs::read_to_string(&path).unwrap_or_else(|error| panic!("{}: {error}", path.display()))
}

fn locale(name: &str) -> Value {
    serde_json::from_str(&text_of(&format!("static/locales/{name}"))).expect("a locale file")
}

fn word<'a>(table: &'a Value, path: &str) -> &'a str {
    path.split('.')
        .fold(Some(table), |node, key| node.and_then(|node| node.get(key)))
        .and_then(Value::as_str)
        .unwrap_or_else(|| panic!("no text at {path}"))
}

fn has_word(table: &Value, path: &str) -> bool {
    path.split('.')
        .fold(Some(table), |node, key| node.and_then(|node| node.get(key)))
        .is_some_and(Value::is_string)
}

fn is_cjk(c: char) -> bool {
    ('\u{3400}'..='\u{9fff}').contains(&c)
}

const LANGUAGES: [&str; 3] = ["en", "zh-CN", "zh-TW"];

fn language(name: &str) -> Value {
    locale(&format!("{name}.json"))
}

/// `test_the_test_notification_says_what_happened_r1070.py::TestTheWords` (12 cases).
#[test]
fn the_sentence_of_a_test_that_showed_nothing_is_in_every_language() {
    for name in LANGUAGES {
        let table = language(name);
        let text = word(&table, "status.testNotifyNotShown");
        assert!(text.chars().count() > 20, "{name}");
        assert!(!text.contains('{') && !text.contains('}'), "{name}");
        assert_eq!(text.chars().any(is_cjk), name != "en", "{name}");
        let needles: [&str; 2] = match name {
            "en" => ["Settings", "browser"],
            "zh-CN" => ["设置", "浏览器"],
            _ => ["設定", "瀏覽器"],
        };
        for needle in needles {
            assert!(text.contains(needle), "{name}: {needle}");
        }
        assert!(has_word(&table, "status.testNotifySent"), "{name}");
        assert!(has_word(&table, "status.testNotifyFailed"), "{name}");
    }
    assert_ne!(
        word(&language("zh-TW"), "status.testNotifyNotShown"),
        word(&language("zh-CN"), "status.testNotifyNotShown"),
    );
}

/// `test_bark_test_page_says_it_opened_r1030.py::TestTheWordsAreInTheLanguageFiles` (3 of 4 cases;
/// the fourth reads the source of the old script).
#[test]
fn the_bark_test_toast_has_its_words_in_every_language_file() {
    const ENGLISH: &str = "You opened the Bark test push, and the page loaded fine.";
    for name in ["en.json", "zh-CN.json", "zh-TW.json", "_pseudo/pseudo.json"] {
        let table = locale(name);
        assert!(
            !word(&table, "status.barkTestOpened").trim().is_empty(),
            "{name}"
        );
    }
    assert_eq!(word(&language("en"), "status.barkTestOpened"), ENGLISH);
    for name in ["zh-CN", "zh-TW"] {
        let words = word(&language(name), "status.barkTestOpened").to_owned();
        assert_ne!(words, ENGLISH, "{name}");
        assert!(words.chars().any(is_cjk), "{name}");
        assert!(words.contains("Bark"), "{name}");
    }
}

/// `test_new_task_notification_language_r822.py::TestTheLocaleTables` (5 cases) and
/// `::test_the_english_counts_are_the_text_of_the_english_locale`.
#[test]
fn the_named_request_sentence_takes_the_id_and_the_english_counts_follow_the_locale() {
    for name in LANGUAGES {
        let text = word(&language(name), "notify.newTask").to_owned();
        assert!(!text.trim().is_empty(), "{name}");
        assert!(text.contains("{id}"), "{name}");
    }
    let en = language("en");
    assert_eq!(word(&en, "notify.newTask"), "New question: {id}");
    for name in ["zh-CN", "zh-TW"] {
        assert_ne!(
            word(&language(name), "notify.newTask"),
            word(&en, "notify.newTask"),
            "{name}"
        );
    }

    let message = word(&en, "page.noContent.newTasks");
    let (head, rest) = message
        .split_once("{count, plural, one {")
        .expect("a one/other plural");
    let (one, rest) = rest.split_once("} other {").expect("a one/other plural");
    let other = rest.strip_suffix("}}").expect("a one/other plural");
    for count in [1.0_f64, 2.0, 3.0, 10.0] {
        let template = if count == 1.0 { one } else { other };
        let sentence = format!("{head}{}", template.replace('#', &format!("{count}")));
        assert_eq!(Wording::Counted(count).english(), sentence, "{count}");
    }
    let event = NewTasks {
        ids: vec!["task-a".to_owned()],
        count: 1.0,
    };
    assert_eq!(event.wording("").english(), "New question: task-a");
}

/// `test_custom_sound_takes_m4a_as_browsers_report_it_r963.py::TestTheTextsNameTheSameFormats`.
#[test]
fn the_upload_hint_and_the_error_name_every_format_in_every_language() {
    for name in LANGUAGES {
        let table = language(name);
        for path in [
            "settings.customSound.uploadTitle",
            "settings.customSound.errors.invalidMime",
        ] {
            let text = word(&table, path);
            for format in ["mp3", "wav", "ogg", "m4a", "flac"] {
                assert!(text.contains(format), "{name} {path}: {format}");
            }
        }
    }
}

const FALLBACK_KEYS: [&str; 5] = [
    "notifFallbackPermDenied",
    "notifFallbackPermDefault",
    "notifFallbackPermDisabled",
    "notifFallbackUnsupported",
    "notifFallbackInsecure",
];

/// `test_notification_fallback_toast_invariant_r214.py::TestNotificationFallbackI18nLocaleParity`
/// (4 cases).
#[test]
fn the_five_fallback_sentences_are_in_both_languages_and_say_what_to_do() {
    let en = language("en");
    let zh = language("zh-CN");
    for key in FALLBACK_KEYS {
        let path = format!("status.{key}");
        assert!(has_word(&en, &path) && has_word(&zh, &path), "{key}");
        let english = word(&en, &path);
        let chinese = word(&zh, &path);
        let lower = english.to_lowercase();
        assert!(
            [
                "enable",
                "browser",
                "settings",
                "fallback",
                "hint",
                "permission"
            ]
            .iter()
            .any(|needle| lower.contains(needle)),
            "{key}: {english}"
        );
        assert!(
            ["通知", "降级", "浏览器", "设置", "提示", "权限"]
                .iter()
                .any(|needle| chinese.contains(needle)),
            "{key}: {chinese}"
        );
        let (en_len, zh_len) = (english.chars().count(), chinese.chars().count());
        assert!(en_len > 30 && zh_len > 15, "{key}: {en_len} {zh_len}");
        let ratio = zh_len as f64 / en_len as f64;
        assert!((0.3..=2.0).contains(&ratio), "{key}: {ratio}");
    }
}

/// `test_feat_custom_sound.py::TestNotificationManagerApiSurface` (the two constants) and the
/// refusal rules that the error codes stand on.
#[test]
fn the_custom_sound_constants_and_the_mime_list_are_the_ones_of_the_old_script() {
    assert_eq!(sound::STORAGE_KEY, "aiia.notif.customSound.v1");
    assert_eq!(sound::MAX_BYTES, 700.0 * 1024.0);
    assert_eq!(sound::MAX_DURATION_SECONDS, 30.0);
    for mime in [
        "audio/mpeg",
        "audio/wav",
        "audio/ogg",
        "audio/webm",
        "audio/aac",
        "audio/mp4",
        "audio/flac",
    ] {
        assert!(sound::check_file("clip.bin", mime, 10.0).is_ok(), "{mime}");
    }
    assert!(sound::check_file("clip.bin", "text/plain", 10.0).is_err());
}

/// `test_feat_custom_sound.py::TestHtmlControls` (3 cases).
#[test]
fn the_settings_page_has_the_custom_sound_controls() {
    let html = text_of("templates/web_ui.html");
    assert!(html.contains("id=\"custom-sound-input\""));
    assert!(html.contains("accept=\"audio/*\""));
    for id in [
        "custom-sound-test",
        "custom-sound-clear",
        "custom-sound-status",
    ] {
        assert!(html.contains(&format!("id=\"{id}\"")), "{id}");
    }
    for key in [
        "settings.customSound.label",
        "settings.customSound.upload",
        "settings.customSound.test",
        "settings.customSound.clear",
        "settings.customSound.notUploaded",
    ] {
        assert!(html.contains(&format!("data-i18n=\"{key}\"")), "{key}");
    }
}

/// The regular expression of the Python test: after `prefers-reduced-motion` comes a rule of one
/// of the two button classes, and after it a `transition: none`.
fn quiets_the_buttons(css: &str) -> bool {
    css.match_indices("prefers-reduced-motion").any(|(at, _)| {
        let block = &css[at..];
        ["upload-btn-label", "custom-sound-btn"]
            .iter()
            .any(|class| {
                block.find(class).is_some_and(|found| {
                    let after = &block[found..];
                    after.match_indices("transition:").any(|(start, _)| {
                        after[start + "transition:".len()..]
                            .trim_start()
                            .starts_with("none")
                    })
                })
            })
    })
}

/// `test_feat_custom_sound.py::TestCssAndLocales` (4 cases).
#[test]
fn the_style_sheet_and_the_locales_know_the_custom_sound() {
    let css = text_of("static/css/main.css");
    for class in [
        ".custom-sound-row",
        ".custom-sound-status",
        ".custom-sound-input",
        ".upload-btn-label",
        ".custom-sound-btn",
        ".custom-sound-btn-danger",
    ] {
        assert!(css.contains(class), "{class}");
    }
    assert!(
        quiets_the_buttons(&css),
        "no transition: none for the buttons under reduced motion"
    );

    let en = language("en");
    for key in [
        "label",
        "upload",
        "uploadTitle",
        "test",
        "clear",
        "uploaded",
        "notUploaded",
    ] {
        assert!(
            has_word(&en, &format!("settings.customSound.{key}")),
            "en {key}"
        );
    }
    let zh = language("zh-CN");
    for key in [
        "invalidMime",
        "tooLarge",
        "storageFailed",
        "decodeFailed",
        "durationTooLong",
    ] {
        let path = format!("settings.customSound.errors.{key}");
        assert!(has_word(&en, &path), "en {key}");
        if key != "storageFailed" {
            assert!(has_word(&zh, &path), "zh-CN {key}");
        }
    }
}

/// `test_copy_button_label_i18n_r773.py::TestTheKeysTheButtonUsesExist`, for every language file
/// of the page, and the status words of `test_feat_one_click_copy_taskid.py::TestI18nKeysExist`.
#[test]
fn every_language_has_the_copy_labels_and_the_copy_statuses() {
    let mut files = 0;
    for entry in fs::read_dir(static_dir().join("static/locales")).unwrap() {
        let path = entry.unwrap().path();
        let name = path.file_name().unwrap().to_string_lossy().into_owned();
        if !name.ends_with(".json") || name.starts_with('_') {
            continue;
        }
        files += 1;
        let table = locale(&name);
        for key in ["copyCode", "copied", "copyFailed"] {
            assert!(
                !word(&table, &format!("page.{key}")).is_empty(),
                "{name} {key}"
            );
        }
    }
    assert_eq!(files, 3);
    for name in ["en", "zh-CN"] {
        let table = language(name);
        assert!(has_word(&table, "status.copied"), "{name}");
        assert!(has_word(&table, "status.copyFailed"), "{name}");
    }
    assert_eq!(word(&language("zh-CN"), "page.copyCode"), "复制代码");
    assert_eq!(word(&language("en"), "page.copyCode"), "Copy code");
}

/// `test_feat_copy_hint_tooltip.py::TestI18nKeys` (3 cases).
#[test]
fn the_tab_hint_names_the_double_click_and_the_modifier() {
    let en = language("en");
    let zh = language("zh-CN");
    let english = word(&en, "page.taskTabCopyHint");
    let chinese = word(&zh, "page.taskTabCopyHint");
    assert!(english.contains("Double-click") && english.contains("Shift"));
    assert!(chinese.contains("双击") && chinese.contains("Shift"));
    assert_ne!(english, chinese);
}

/// `text_or` is the rule of `tOrFallback` that the manager and the test buttons share:
/// `test_new_task_notification_language_r822.py::TestTheTranslationHelperKeepsItsContract` and
/// `test_notification_fallback_survives_page_order_r884.py::TestTheFallbackSurvivesTheRealScriptOrder`.
#[test]
fn a_missing_translation_gives_way_to_the_fallback_and_nothing_else_does() {
    const KEY: &str = "page.noContent.newTasks";
    assert_eq!(notify::text_or(KEY, KEY, Some("Received 2")), "Received 2");
    assert_eq!(notify::text_or("", KEY, Some("Received 2")), "Received 2");
    assert_eq!(notify::text_or("Zwei", KEY, Some("Received 2")), "Zwei");
    assert_eq!(notify::text_or(KEY, KEY, None), KEY);
    assert_eq!(notify::text_or("", KEY, None), "");
}

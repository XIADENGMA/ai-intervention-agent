//! Host tests for page cases of the Python tests of the slice `gap-page-c` that no other test in
//! this crate asserts. Each test names the Python test that it stands for. The tests of the two
//! lists are written once per list where the Python tests ran against both.

use super::*;
use crate::settings::page::FieldTexts;

/// The three lines of a table of suffixes that the Python tests use.
fn three_presets() -> Value {
    json!([
        { "phase": "review", "label": "", "suffix": "\nCheck the diff" },
        { "phase": "", "label": "Auth", "suffix": "" },
        { "phase": "plan", "label": "Auth", "suffix": "Plan first" },
    ])
}

fn feedback_with(overrides: Value) -> Value {
    let mut config = default_feedback();
    if let (Some(base), Some(extra)) = (config.as_object_mut(), overrides.as_object()) {
        for (key, value) in extra {
            base.insert(key.clone(), value.clone());
        }
    }
    config
}

/// A rig that has read these reply settings and shows the dialog.
fn rig_with(overrides: Value) -> Rig {
    let rig = Rig::new();
    rig.handles.http.answer(
        FEEDBACK_GET,
        200,
        &feedback_config(&feedback_with(overrides)),
    );
    rig.manager.boot();
    rig.handles.settle();
    rig.open();
    rig
}

/// The body of the save that goes out after the quiet time, or `None` when nothing is queued.
fn queued(rig: &Rig) -> Option<Value> {
    let before = rig.posts(FEEDBACK_SET).len();
    rig.handles.advance(FEEDBACK_DEBOUNCE_MS);
    rig.posts(FEEDBACK_SET).get(before).cloned()
}

/// The boxes of the rows of a list, row by row.
fn boxes(rig: &Rig, kind: PromptKind) -> Vec<Vec<String>> {
    rig.page.rows_of(kind)
}

/// The first box of each followup row.
fn sentences(rig: &Rig) -> Vec<String> {
    boxes(rig, PromptKind::Followups)
        .into_iter()
        .map(|row| row[0].clone())
        .collect()
}

/// The phase, or the label when there is no phase, of each line.
fn line_names(rig: &Rig) -> Vec<String> {
    boxes(rig, PromptKind::Presets)
        .into_iter()
        .map(|row| {
            if row[0].is_empty() {
                row[1].clone()
            } else {
                row[0].clone()
            }
        })
        .collect()
}

/// Texts that show the number of a row, so that a renumbering can be read off the page.
fn numbered_texts(rig: &Rig) {
    let mut texts = rig.text.texts.borrow_mut();
    for (key, text) in [
        ("settings.followupRound", "R{{number}}"),
        ("settings.followupMoveUp", "up{{number}}"),
        ("settings.followupMoveDown", "down{{number}}"),
        ("settings.followupRemove", "remove{{number}}"),
        ("settings.presetLine", "L{{number}}"),
        ("settings.promptListCount", "{{count}} of {{max}}"),
    ] {
        texts.insert(key.to_owned(), text.to_owned());
    }
}

fn title_of(rig: &Rig, kind: PromptKind, index: usize) -> String {
    rig.page
        .sync_of(kind, index)
        .map(|sync| sync.title)
        .unwrap_or_default()
}

// --- test_volume_label_follows_the_slider_r1039

fn label(rig: &Rig) -> Option<String> {
    rig.page.first_match_text(".volume-value")
}

fn stored(rig: &Rig) -> String {
    rig.handles.local.get(STORAGE_KEY).unwrap_or_default()
}

#[test]
fn the_volume_number_changes_while_the_slider_is_dragged() {
    // test_the_number_changes_while_the_slider_is_dragged
    let rig = Rig::booted();
    rig.open();
    assert_eq!(label(&rig).as_deref(), Some("80%"));
    rig.page.type_into("sound-volume", "35");
    assert_eq!(label(&rig).as_deref(), Some("35%"));
}

#[test]
fn a_drag_stores_and_sends_nothing_until_it_is_let_go() {
    // test_a_drag_stores_and_sends_nothing_until_it_is_let_go
    let rig = Rig::booted();
    rig.open();
    let (kept, sent) = (stored(&rig), rig.posts(NOTIFY_SET).len());
    for value in ["70", "60", "50", "40", "30"] {
        rig.page.type_into("sound-volume", value);
    }
    rig.handles.settle();
    assert_eq!(label(&rig).as_deref(), Some("30%"));
    assert_eq!(stored(&rig), kept);
    assert_eq!(rig.posts(NOTIFY_SET).len(), sent);
    assert_eq!(rig.settings().sound_volume, 80.0);
}

#[test]
fn letting_go_stores_and_sends_the_final_value_once() {
    // test_letting_go_stores_and_sends_the_final_value_once
    let rig = Rig::booted();
    rig.open();
    let (kept, sent) = (stored(&rig), rig.posts(NOTIFY_SET).len());
    for value in ["70", "60", "50", "40", "30"] {
        rig.page.type_into("sound-volume", value);
    }
    rig.page.edit("sound-volume", "30");
    rig.handles.settle();
    assert_eq!(label(&rig).as_deref(), Some("30%"));
    assert_ne!(stored(&rig), kept);
    assert!(
        stored(&rig).contains("\"soundVolume\":30"),
        "{}",
        stored(&rig)
    );
    let posts = rig.posts(NOTIFY_SET);
    assert_eq!(posts.len(), sent + 1);
    assert_eq!(posts[sent]["soundVolume"], json!(30));
    assert_eq!(rig.settings().sound_volume, 30.0);
}

#[test]
fn a_key_press_on_the_slider_saves_one_step_once() {
    // test_a_key_press_on_the_slider_still_works: an arrow key sends `input` and then `change`.
    let rig = Rig::booted();
    rig.open();
    let sent = rig.posts(NOTIFY_SET).len();
    rig.page.type_into("sound-volume", "81");
    rig.page.edit("sound-volume", "81");
    rig.handles.settle();
    assert_eq!(label(&rig).as_deref(), Some("81%"));
    assert_eq!(rig.posts(NOTIFY_SET).len(), sent + 1);
    assert_eq!(rig.settings().sound_volume, 81.0);
    assert!(
        stored(&rig).contains("\"soundVolume\":81"),
        "{}",
        stored(&rig)
    );
}

#[test]
fn the_typing_in_another_field_does_not_touch_the_volume_number() {
    // test_other_fields_do_not_touch_the_number
    let rig = Rig::booted();
    rig.open();
    for id in ["bark-url", "bark-icon", "feedback-resubmit-prompt"] {
        rig.page.type_into(id, "x");
    }
    assert_eq!(label(&rig).as_deref(), Some("80%"));
}

// --- test_language_select_shows_the_saved_preference_r1018

/// What the language box shows when the dialog is opened on a page that holds `saved` and shows
/// `page_lang`, and the box offers `offered`.
fn language_box(saved: Option<&str>, page_lang: Lang, offered: &[&str]) -> String {
    let rig = Rig::booted();
    rig.text.lang.set(page_lang);
    rig.page.set_options("language-select", offered);
    if let Some(saved) = saved {
        rig.page.set_config_lang(saved);
    }
    rig.manager.update_ui();
    rig.page.value_of("language-select")
}

const ALL_LANGUAGES: [&str; 4] = ["auto", "en", "zh-CN", "zh-TW"];

#[test]
fn a_saved_auto_shows_auto_and_not_the_language_it_resolved_to() {
    // test_a_saved_auto_shows_auto_not_the_language_it_resolved_to
    for lang in [Lang::ZhCn, Lang::En, Lang::ZhTw] {
        assert_eq!(language_box(Some("auto"), lang, &ALL_LANGUAGES), "auto");
    }
}

#[test]
fn no_saved_language_shows_auto() {
    // test_no_saved_value_means_auto
    assert_eq!(language_box(None, Lang::ZhCn, &ALL_LANGUAGES), "auto");
    assert_eq!(language_box(Some(""), Lang::En, &ALL_LANGUAGES), "auto");
}

#[test]
fn a_saved_language_shows_that_language_also_when_the_page_shows_another() {
    // test_a_saved_language_shows_that_language, test_a_saved_language_shows_even_when_the_page_shows_another
    for (saved, lang) in [
        ("en", Lang::En),
        ("zh-CN", Lang::ZhCn),
        ("zh-TW", Lang::ZhTw),
        ("zh-TW", Lang::En),
    ] {
        assert_eq!(language_box(Some(saved), lang, &ALL_LANGUAGES), saved);
    }
}

#[test]
fn a_saved_language_that_is_not_offered_falls_back_to_the_page_language_and_then_to_auto() {
    // test_a_saved_value_that_is_not_offered_falls_back_to_the_page_language,
    // test_and_to_auto_when_the_page_language_is_not_offered_either
    assert_eq!(language_box(Some("fr"), Lang::En, &ALL_LANGUAGES), "en");
    assert_eq!(
        language_box(Some("zh_CN"), Lang::ZhCn, &ALL_LANGUAGES),
        "zh-CN"
    );
    assert_eq!(
        language_box(Some("fr"), Lang::ZhTw, &["auto", "en", "zh-CN"]),
        "auto"
    );
}

#[test]
fn a_box_that_reports_no_options_still_gets_the_saved_language() {
    // test_a_select_that_reports_no_options_still_gets_the_saved_value
    assert_eq!(language_box(Some("zh-TW"), Lang::En, &[]), "zh-TW");
}

/// The hook that the language module runs after a switch that was not overtaken.
fn switched(rig: &Rig, value: &str, lang: Lang) {
    rig.text.lang.set(lang);
    rig.manager.after_language_switch(&SwitchEvent {
        value: value.to_owned(),
        lang,
    });
    rig.handles.settle();
}

#[test]
fn reopening_the_dialog_after_a_switch_shows_the_new_language() {
    // test_reopening_after_a_switch_shows_the_new_language
    let rig = Rig::booted();
    rig.text.lang.set(Lang::ZhCn);
    rig.page.set_options("language-select", &ALL_LANGUAGES);
    rig.page.set_config_lang("zh-CN");
    rig.manager.update_ui();
    assert_eq!(rig.page.value_of("language-select"), "zh-CN");
    switched(&rig, "en", Lang::En);
    rig.manager.update_ui();
    assert_eq!(rig.page.value_of("language-select"), "en");
    assert_eq!(rig.page.config_lang().as_deref(), Some("en"));
}

#[test]
fn a_switch_to_auto_is_remembered_as_auto_and_two_switches_leave_the_last() {
    // test_a_switch_to_auto_is_remembered_as_auto, test_two_switches_in_a_row_leave_the_last_one
    let rig = Rig::booted();
    rig.page.set_options("language-select", &ALL_LANGUAGES);
    rig.page.set_config_lang("en");
    switched(&rig, "auto", Lang::ZhCn);
    rig.manager.update_ui();
    assert_eq!(rig.page.value_of("language-select"), "auto");
    assert_eq!(rig.page.config_lang().as_deref(), Some("auto"));

    switched(&rig, "en", Lang::En);
    rig.manager.update_ui();
    assert_eq!(rig.page.value_of("language-select"), "en");
    switched(&rig, "zh-TW", Lang::ZhTw);
    rig.manager.update_ui();
    assert_eq!(rig.page.value_of("language-select"), "zh-TW");
}

#[test]
fn each_choice_of_the_language_box_is_sent_to_the_server() {
    // test_the_choice_is_still_sent_to_the_server
    let rig = Rig::booted();
    switched(&rig, "en", Lang::En);
    switched(&rig, "auto", Lang::ZhCn);
    assert_eq!(
        rig.posts(LANGUAGE),
        [json!({ "language": "en" }), json!({ "language": "auto" })]
    );
}

// --- test_bug1_local_save_echo_suppression: the window is asked for before each request leaves

/// The echo window was asked for before the newest request to `url` went out, and it is the five
/// seconds.
fn echo_asked_before(rig: &Rig, url: &str) {
    let urls = rig.urls();
    let at = urls
        .iter()
        .rposition(|sent| sent == url)
        .unwrap_or_else(|| panic!("no request to {url}"));
    let windows = rig.echo.borrow().clone();
    let last = windows.last().expect("the echo was not suppressed");
    assert_eq!(
        last.1, at,
        "the window was asked for after the request to {url}"
    );
    assert_eq!(last.0, Some(f64::from(ECHO_WINDOW_MS)));
}

#[test]
fn the_echo_is_suppressed_before_a_reply_save_leaves() {
    // test_update_feedback_config_has_suppression
    let rig = Rig::booted();
    type_prompt(&rig, "x");
    rig.handles.advance(FEEDBACK_DEBOUNCE_MS);
    echo_asked_before(&rig, FEEDBACK_SET);
}

#[test]
fn the_echo_is_suppressed_before_a_reply_reset_leaves() {
    // test_reset_feedback_config_has_suppression
    let rig = Rig::booted();
    rig.page.click("reset-feedback-config-btn");
    rig.handles.settle();
    echo_asked_before(&rig, FEEDBACK_RESET);
}

#[test]
fn the_echo_is_suppressed_before_a_language_save_leaves() {
    // test_update_language_has_suppression
    let rig = Rig::booted();
    switched(&rig, "en", Lang::En);
    echo_asked_before(&rig, LANGUAGE);
}

#[test]
fn the_echo_is_suppressed_before_a_notification_save_leaves() {
    // test_update_notification_config_has_suppression
    let rig = Rig::booted();
    rig.page.toggle("sound-mute", true);
    rig.handles.settle();
    echo_asked_before(&rig, NOTIFY_SET);
}

// --- test_bug6_config_path_input_i18n_override

#[test]
fn the_path_box_keeps_the_real_path_when_the_language_changes() {
    // test_write_then_remove_pattern_present and its twin in settings-manager.js: the attribute
    // that the translation pass writes the loading text from is gone once the path is in.
    let rig = Rig::new();
    rig.page
        .set_attr("config-file-path", "data-i18n-value", Some("page.loading"));
    rig.handles.http.answer(
        FEEDBACK_GET,
        200,
        &json!({
            "status": "success",
            "config": default_feedback(),
            "meta": { "config_file": "/home/u/.config/aiia/config.toml" }
        })
        .to_string(),
    );
    rig.manager.boot();
    rig.handles.settle();
    rig.page.lang_changed();
    rig.handles.settle();
    assert_eq!(
        rig.page.value_of("config-file-path"),
        "/home/u/.config/aiia/config.toml"
    );
    assert_eq!(
        rig.page.attr_of("config-file-path", "data-i18n-value"),
        None
    );
}

// --- test_language_switch_refreshes_script_built_texts_r885 (the dialog half)

#[test]
fn the_open_in_editor_title_is_written_again_after_the_translation_pass_reset_it() {
    // test_the_open_in_ide_title_is_written_again_after_translatedom_reset_it
    let rig = Rig::booted();
    let title = rig.page.attr_of("open-config-file-btn", "title");
    assert_eq!(title.as_deref(), Some("Open with Cursor"));
    rig.page
        .set_attr("open-config-file-btn", "title", Some("generic sentence"));
    rig.text.texts.borrow_mut().insert(
        "settings.openConfigInIdeReady".to_owned(),
        "Open with {editor} (zh)".to_owned(),
    );
    rig.page.lang_changed();
    rig.handles.settle();
    assert_eq!(
        rig.page.attr_of("open-config-file-btn", "title").as_deref(),
        Some("Open with Cursor (zh)")
    );
    // test_switching_back_restores_the_first_language
    rig.text
        .texts
        .borrow_mut()
        .remove("settings.openConfigInIdeReady");
    rig.page.lang_changed();
    rig.handles.settle();
    assert_eq!(rig.page.attr_of("open-config-file-btn", "title"), title);
}

#[test]
fn a_blocked_editor_check_gives_its_reason_in_the_new_language() {
    // test_a_blocked_open_in_ide_gives_its_reason_in_the_new_language
    let rig = Rig::booted();
    rig.handles.http.answer(INFO, 403, "{}");
    rig.text.texts.borrow_mut().insert(
        "settings.openConfigInIdeRemoteBlocked".to_owned(),
        "blocked (zh)".to_owned(),
    );
    rig.page.lang_changed();
    rig.handles.settle();
    assert_eq!(
        rig.page.attr_of("open-config-file-btn", "title").as_deref(),
        Some("blocked (zh)")
    );
    assert_eq!(rig.page.text_of("open-config-file-status"), "blocked (zh)");
}

#[test]
fn the_language_event_is_heard_once_however_often_the_dialog_is_wired() {
    // test_the_listener_is_installed_once_however_often_the_panel_wires_up
    let rig = Rig::booted();
    rig.manager.boot();
    rig.handles.settle();
    let infos = rig.handles.http.count(INFO);
    rig.page.lang_changed();
    rig.handles.settle();
    assert_eq!(rig.handles.http.count(INFO), infos + 1);
}

#[test]
fn a_dialog_without_its_panels_is_left_alone_by_a_language_change() {
    // test_a_page_without_the_two_panels_is_left_alone
    let rig = Rig::booted();
    for id in [
        "browser-support-status",
        "notification-permission-status",
        "audio-status",
        "notification-secure-context-status",
        "open-config-file-btn",
        "open-config-file-status",
    ] {
        rig.page.remove(id);
    }
    rig.page.lang_changed();
    rig.handles.settle();
    assert!(rig.page.errors().is_empty());
}

// --- test_prompt_switching_page_r1100: loading through the readers

fn defaults_of(rig: &Rig) {
    let config = rig.manager.feedback_config();
    assert_eq!(config.frontend_countdown, 240.0);
    assert_eq!(config.resubmit_prompt, "");
    assert_eq!(config.prompt_suffix, "");
    assert!(config.resubmit_followups.is_empty());
    assert_eq!(config.resubmit_mode, "escalate");
    assert!(config.prompt_suffix_presets.is_empty());
    // test_no_settings_at_all_draws_two_empty_lists: what is held is what is drawn.
    rig.manager.update_feedback_ui();
    assert!(boxes(rig, PromptKind::Followups).is_empty());
    assert!(boxes(rig, PromptKind::Presets).is_empty());
    assert_eq!(rig.page.value_of("feedback-resubmit-mode"), "escalate");
}

#[test]
fn the_three_settings_are_read_through_the_readers() {
    // TestLoading.test_the_three_settings_are_read_through_the_readers
    let rig = Rig::new();
    rig.handles.http.answer(
        FEEDBACK_GET,
        200,
        &feedback_config(&json!({
            "frontend_countdown": 60, "resubmit_prompt": "P", "prompt_suffix": "S",
            "resubmit_followups": ["a", "  ", 5, "b"],
            "resubmit_mode": " Rotate ",
            "prompt_suffix_presets": [{ "phase": " p ", "label": "", "suffix": "s" }, {}, 3],
        })),
    );
    rig.manager.boot();
    rig.handles.settle();
    let config = rig.manager.feedback_config();
    assert_eq!(config.resubmit_followups, ["a", "b"]);
    assert_eq!(config.resubmit_mode, "rotate");
    assert_eq!(config.prompt_suffix_presets.len(), 1);
    assert_eq!(config.prompt_suffix_presets[0].phase, "p");
    assert_eq!(config.prompt_suffix_presets[0].label, "");
    assert_eq!(config.prompt_suffix_presets[0].suffix, "s");
    assert_eq!(
        (config.frontend_countdown, config.resubmit_prompt.as_str()),
        (60.0, "P")
    );
    assert_eq!(config.prompt_suffix, "S");
}

#[test]
fn an_old_server_without_the_new_keys_gives_their_defaults() {
    // TestLoading.test_an_old_server_that_has_none_of_the_keys_gives_the_defaults
    let rig = Rig::new();
    rig.handles.http.answer(
        FEEDBACK_GET,
        200,
        &feedback_config(&json!({
            "frontend_countdown": 60, "resubmit_prompt": "P", "prompt_suffix": "S",
        })),
    );
    rig.manager.boot();
    rig.handles.settle();
    let config = rig.manager.feedback_config();
    assert!(config.resubmit_followups.is_empty());
    assert_eq!(config.resubmit_mode, "escalate");
    assert!(config.prompt_suffix_presets.is_empty());
    assert_eq!(config.resubmit_prompt, "P");
}

#[test]
fn a_server_that_fails_gives_the_defaults_for_all_of_them() {
    // TestLoading.test_a_server_that_fails_gives_the_defaults_for_all_of_them
    let rig = Rig::new();
    rig.handles
        .http
        .fail(FEEDBACK_GET, network(FEEDBACK_GET, "network down"));
    rig.manager.boot();
    rig.handles.settle();
    defaults_of(&rig);

    for (status, body) in [
        (500, r#"{"status":"success","config":{}}"#),
        (200, r#"{"status":"error"}"#),
        (200, r#"{"status":"success"}"#),
    ] {
        let rig = Rig::new();
        rig.handles.http.answer(FEEDBACK_GET, status, body);
        rig.manager.boot();
        rig.handles.settle();
        defaults_of(&rig);
    }
}

// --- TestDrawingTheRows: what the page decides, as the rules give it to the page

#[test]
fn a_draw_gives_the_titles_the_edges_the_counts_and_the_notes_of_the_rows() {
    // TestDrawingTheRows: the followups with their titles and buttons, the two ends are marked and
    // the middle is not, a single row can neither move up nor down, the counts, the badges and the
    // empty notes follow the rows
    let rig = rig_with(json!({
        "resubmit_followups": ["a", "b", "c", "d"], "prompt_suffix_presets": [],
    }));
    numbered_texts(&rig);
    rig.page.lang_changed();
    rig.handles.settle();
    let edges: Vec<(bool, bool)> = (0..4)
        .map(|at| {
            let sync = rig.page.sync_of(PromptKind::Followups, at).expect("row");
            (sync.up_at_edge, sync.down_at_edge)
        })
        .collect();
    assert_eq!(
        edges,
        [(true, false), (false, false), (false, false), (false, true)]
    );
    let titles: Vec<String> = (0..4)
        .map(|at| title_of(&rig, PromptKind::Followups, at))
        .collect();
    assert_eq!(titles, ["R2", "R3", "R4", "R5"]);
    let up = rig.page.sync_of(PromptKind::Followups, 1).expect("row").up;
    assert_eq!(up, "up3");
    assert_eq!(rig.page.text_of("resubmit-followups-count"), "4 of 20");
    assert_eq!(rig.page.text_of("suffix-presets-count"), "0 of 20");
    assert!(rig.page.hidden_of("resubmit-followups-empty"));
    assert!(!rig.page.hidden_of("suffix-presets-empty"));
    assert!(rig.page.hidden_of("suffix-presets-badge"));
    assert!(!rig.page.disabled_of("resubmit-followups-add"));

    let one = rig_with(json!({ "resubmit_followups": ["only"] }));
    let sync = one.page.sync_of(PromptKind::Followups, 0).expect("row");
    assert!((sync.up_at_edge, sync.down_at_edge) == (true, true));
}

#[test]
fn a_full_list_has_no_add_button_and_gets_it_back_when_a_row_goes() {
    // TestDrawingTheRows.test_the_add_button_is_off_when_the_list_is_full and
    // TestTheButtons.test_removing_a_row_of_a_full_list_gives_the_add_button_back
    let full: Vec<String> = (0..20).map(|at| format!("s{at}")).collect();
    let rig = rig_with(json!({ "resubmit_followups": full }));
    assert_eq!(boxes(&rig, PromptKind::Followups).len(), 20);
    assert!(rig.page.disabled_of("resubmit-followups-add"));
    assert_eq!(rig.page.text_of("resubmit-followups-badge"), "20");
    rig.page
        .press_row(PromptKind::Followups, 0, RowAction::Remove);
    assert!(!rig.page.disabled_of("resubmit-followups-add"));
}

#[test]
fn drawing_again_replaces_the_rows_and_an_empty_row_is_not_drawn_again() {
    // TestDrawingTheRows.test_drawing_again_replaces_the_rows_and_does_not_add_to_them and
    // test_a_row_the_person_left_empty_is_not_drawn_again
    let rig = rig_with(json!({ "resubmit_followups": ["a", "b"] }));
    rig.manager.update_feedback_ui();
    rig.manager.update_feedback_ui();
    assert_eq!(sentences(&rig), ["a", "b"]);
    rig.page.click("resubmit-followups-add");
    assert_eq!(sentences(&rig).len(), 3);
    rig.manager.update_feedback_ui();
    assert_eq!(sentences(&rig), ["a", "b"]);
}

#[test]
fn the_mode_box_shows_the_mode_the_server_gave_in_any_spelling() {
    // TestDrawingTheRows.test_the_mode_select_shows_the_mode
    let rig = rig_with(json!({ "resubmit_mode": " ROTATE " }));
    assert_eq!(rig.page.value_of("feedback-resubmit-mode"), "rotate");
    let other = rig_with(json!({ "resubmit_mode": "bogus" }));
    assert_eq!(other.page.value_of("feedback-resubmit-mode"), "escalate");
}

// --- TestEditing

#[test]
fn a_blank_sentence_is_left_out_of_the_save_and_the_box_keeps_what_was_typed() {
    // TestEditing.test_typing_a_sentence_queues_the_list_as_the_server_will_keep_it
    let rig = rig_with(json!({ "resubmit_followups": ["a", "b", "c"] }));
    rig.page
        .type_row(PromptKind::Followups, 1, BoxField::Text, "   ");
    assert_eq!(
        queued(&rig),
        Some(json!({ "resubmit_followups": ["a", "c"] }))
    );
    assert_eq!(sentences(&rig), ["a", "   ", "c"]);
}

#[test]
fn a_sentence_is_sent_as_typed_with_its_line_breaks() {
    // TestEditing.test_a_sentence_is_sent_as_typed_with_its_line_breaks
    let rig = rig_with(json!({ "resubmit_followups": ["a"] }));
    rig.page.type_row(
        PromptKind::Followups,
        0,
        BoxField::Text,
        "\n  Please look again.  \n",
    );
    assert_eq!(
        queued(&rig),
        Some(json!({ "resubmit_followups": ["\n  Please look again.  \n"] }))
    );
}

#[test]
fn typing_in_a_line_queues_the_lines_as_the_server_will_keep_them() {
    // TestEditing.test_typing_in_a_line_queues_the_lines_as_the_server_will_keep_them
    let lines = three_presets();
    let rig = rig_with(json!({ "prompt_suffix_presets": [lines[0], lines[1]] }));
    rig.page
        .type_row(PromptKind::Presets, 0, BoxField::Suffix, "\nNew suffix ");
    assert_eq!(
        queued(&rig),
        Some(json!({ "prompt_suffix_presets": [
            { "phase": "review", "label": "", "suffix": "\nNew suffix " },
            { "phase": "", "label": "Auth", "suffix": "" },
        ] }))
    );
}

#[test]
fn a_line_with_nothing_in_it_is_not_sent_and_a_suffix_alone_is() {
    // TestEditing.test_a_line_with_nothing_in_it_is_not_sent_and_a_suffix_alone_is
    let lines = three_presets();
    let rig = rig_with(json!({
        "prompt_suffix_presets": [{ "phase": "p", "label": "", "suffix": "s" }, lines[1]],
    }));
    rig.page
        .type_row(PromptKind::Presets, 0, BoxField::Suffix, "");
    rig.page
        .type_row(PromptKind::Presets, 0, BoxField::Phase, "");
    assert_eq!(
        queued(&rig),
        Some(json!({ "prompt_suffix_presets": [{ "phase": "", "label": "Auth", "suffix": "" }] }))
    );
    rig.page
        .type_row(PromptKind::Presets, 1, BoxField::Suffix, "only a suffix");
    rig.page
        .type_row(PromptKind::Presets, 1, BoxField::Label, "");
    assert_eq!(
        queued(&rig),
        Some(json!({ "prompt_suffix_presets": [
            { "phase": "", "label": "", "suffix": "only a suffix" },
        ] }))
    );
}

#[test]
fn leaving_the_condition_boxes_shows_what_the_server_keeps_and_cuts_at_code_points() {
    // TestEditing.test_leaving_a_condition_box_shows_what_the_server_keeps and
    // test_a_condition_box_cuts_at_the_limit_in_code_points
    let rig = rig_with(json!({
        "prompt_suffix_presets": [{ "phase": "p", "label": "l", "suffix": "s" }],
    }));
    rig.page.leave_row(
        PromptKind::Presets,
        0,
        BoxField::Phase,
        "   review \u{3000}",
    );
    rig.page
        .leave_row(PromptKind::Presets, 0, BoxField::Label, "\u{a0}Auth\u{a0}");
    let row = boxes(&rig, PromptKind::Presets)[0].clone();
    assert_eq!((row[0].as_str(), row[1].as_str()), ("review", "Auth"));
    let body = queued(&rig).expect("a save");
    assert_eq!(body["prompt_suffix_presets"][0]["phase"], "review");
    assert_eq!(body["prompt_suffix_presets"][0]["label"], "Auth");

    rig.page
        .leave_row(PromptKind::Presets, 0, BoxField::Phase, &"😀".repeat(40));
    rig.page
        .leave_row(PromptKind::Presets, 0, BoxField::Label, &"😀".repeat(30));
    let row = boxes(&rig, PromptKind::Presets)[0].clone();
    assert_eq!(row[0].chars().count(), 32);
    assert_eq!(row[1].chars().count(), 16);
}

#[test]
fn the_text_in_a_box_is_not_changed_while_the_person_is_typing() {
    // TestEditing.test_the_text_in_a_box_is_not_changed_while_the_person_is_typing
    let rig = rig_with(json!({
        "prompt_suffix_presets": [{ "phase": "p", "label": "l", "suffix": "s" }],
    }));
    rig.page
        .type_row(PromptKind::Presets, 0, BoxField::Phase, " still typing ");
    assert_eq!(boxes(&rig, PromptKind::Presets)[0][0], " still typing ");
}

#[test]
fn both_lists_and_the_mode_go_out_in_one_save() {
    // TestEditing.test_both_lists_and_the_mode_go_out_in_one_save
    let rig = rig_with(json!({
        "resubmit_followups": ["a"],
        "prompt_suffix_presets": [{ "phase": "p", "label": "l", "suffix": "s" }],
    }));
    rig.page
        .type_row(PromptKind::Followups, 0, BoxField::Text, "a2");
    rig.page
        .type_row(PromptKind::Presets, 0, BoxField::Suffix, "s2");
    rig.page.edit("feedback-resubmit-mode", "rotate");
    assert_eq!(
        queued(&rig),
        Some(json!({
            "resubmit_followups": ["a2"],
            "prompt_suffix_presets": [{ "phase": "p", "label": "l", "suffix": "s2" }],
            "resubmit_mode": "rotate",
        }))
    );
    assert_eq!(rig.posts(FEEDBACK_SET).len(), 1);
}

#[test]
fn a_saved_list_is_what_the_page_remembers_afterwards() {
    // TestEditing.test_a_saved_list_is_what_the_page_remembers_afterwards
    let rig = rig_with(json!({ "resubmit_followups": ["a"] }));
    rig.page
        .type_row(PromptKind::Followups, 0, BoxField::Text, "b");
    rig.handles.advance(FEEDBACK_DEBOUNCE_MS);
    rig.handles.settle();
    assert_eq!(rig.manager.feedback_config().resubmit_followups, ["b"]);
}

#[test]
fn a_mode_nobody_knows_goes_back_to_the_default_in_the_box_and_in_the_save() {
    // TestEditing.test_a_mode_nobody_knows_goes_back_to_the_default_in_the_box_and_in_the_save
    let rig = rig_with(json!({ "resubmit_mode": "rotate" }));
    rig.page.edit("feedback-resubmit-mode", "bogus");
    assert_eq!(rig.page.value_of("feedback-resubmit-mode"), "escalate");
    assert_eq!(queued(&rig), Some(json!({ "resubmit_mode": "escalate" })));
}

// --- TestTheButtons

#[test]
fn a_row_moved_up_or_down_is_renumbered_saved_and_keeps_the_focus_on_its_button() {
    // TestTheButtons.test_move_up_swaps_the_rows_renumbers_them_and_saves_the_order and
    // test_move_down_swaps_the_rows_and_keeps_the_focus_on_the_button
    let rig = rig_with(json!({ "resubmit_followups": ["a", "b", "c"] }));
    numbered_texts(&rig);
    rig.page.press_row(PromptKind::Followups, 1, RowAction::Up);
    assert_eq!(sentences(&rig), ["b", "a", "c"]);
    let titles: Vec<String> = (0..3)
        .map(|at| title_of(&rig, PromptKind::Followups, at))
        .collect();
    assert_eq!(titles, ["R2", "R3", "R4"]);
    let edges: Vec<bool> = (0..3)
        .map(|at| {
            rig.page
                .sync_of(PromptKind::Followups, at)
                .expect("row")
                .up_at_edge
        })
        .collect();
    assert_eq!(edges, [true, false, false], "now the first row");
    assert_eq!(
        queued(&rig),
        Some(json!({ "resubmit_followups": ["b", "a", "c"] }))
    );
    assert_eq!(
        rig.page.focus_log(PromptKind::Followups),
        [Focus::Button {
            row: 0,
            action: RowAction::Up
        }]
    );

    let rig = rig_with(json!({ "resubmit_followups": ["a", "b", "c"] }));
    rig.page
        .press_row(PromptKind::Followups, 0, RowAction::Down);
    assert_eq!(sentences(&rig), ["b", "a", "c"]);
    assert_eq!(
        queued(&rig),
        Some(json!({ "resubmit_followups": ["b", "a", "c"] }))
    );
    assert_eq!(
        rig.page.focus_log(PromptKind::Followups),
        [Focus::Button {
            row: 1,
            action: RowAction::Down
        }]
    );
    assert!(
        !rig.page
            .sync_of(PromptKind::Followups, 1)
            .expect("row")
            .up_at_edge
    );
}

#[test]
fn the_lines_move_and_save_like_the_sentences_and_the_last_one_cannot_move_down() {
    // TestTheButtons.test_the_lines_move_and_save_like_the_sentences and
    // test_moving_the_last_line_down_does_not_throw_and_changes_nothing
    let rig = rig_with(json!({ "prompt_suffix_presets": three_presets() }));
    numbered_texts(&rig);
    rig.page.press_row(PromptKind::Presets, 2, RowAction::Up);
    assert_eq!(line_names(&rig), ["review", "plan", "Auth"]);
    let body = queued(&rig).expect("a save");
    let saved: Vec<&str> = body["prompt_suffix_presets"]
        .as_array()
        .expect("lines")
        .iter()
        .map(|line| {
            let phase = line["phase"].as_str().unwrap_or("");
            if phase.is_empty() {
                line["label"].as_str().unwrap_or("")
            } else {
                phase
            }
        })
        .collect();
    assert_eq!(saved, ["review", "plan", "Auth"]);
    let titles: Vec<String> = (0..3)
        .map(|at| title_of(&rig, PromptKind::Presets, at))
        .collect();
    assert_eq!(titles, ["L1", "L2", "L3"]);

    let lines = three_presets();
    let rig = rig_with(json!({ "prompt_suffix_presets": [lines[0], lines[1]] }));
    rig.page.press_row(PromptKind::Presets, 1, RowAction::Down);
    assert_eq!(line_names(&rig), ["review", "Auth"]);
    assert_eq!(queued(&rig), None);
}

#[test]
fn a_removed_row_is_saved_renumbered_and_counted_and_the_focus_goes_where_a_keyboard_user_expects()
{
    // TestTheButtons.test_remove_takes_the_row_away_saves_and_focuses_the_row_that_took_its_place,
    // test_removing_the_last_row_focuses_the_one_before, test_removing_a_line_focuses_its_first_box
    let rig = rig_with(json!({ "resubmit_followups": ["a", "b", "c"] }));
    numbered_texts(&rig);
    rig.page
        .press_row(PromptKind::Followups, 1, RowAction::Remove);
    assert_eq!(sentences(&rig), ["a", "c"]);
    assert_eq!(
        queued(&rig),
        Some(json!({ "resubmit_followups": ["a", "c"] }))
    );
    let titles: Vec<String> = (0..2)
        .map(|at| title_of(&rig, PromptKind::Followups, at))
        .collect();
    assert_eq!(titles, ["R2", "R3"]);
    assert_eq!(
        rig.page.focus_log(PromptKind::Followups),
        [Focus::FirstBox(1)]
    );
    assert_eq!(rig.page.text_of("resubmit-followups-count"), "2 of 20");
    assert_eq!(rig.page.text_of("resubmit-followups-badge"), "2");

    let rig = rig_with(json!({ "resubmit_followups": ["a", "b"] }));
    rig.page
        .press_row(PromptKind::Followups, 1, RowAction::Remove);
    assert_eq!(
        rig.page.focus_log(PromptKind::Followups),
        [Focus::FirstBox(0)]
    );

    let rig = rig_with(json!({ "prompt_suffix_presets": three_presets() }));
    rig.page
        .press_row(PromptKind::Presets, 0, RowAction::Remove);
    assert_eq!(
        rig.page.focus_log(PromptKind::Presets),
        [Focus::FirstBox(0)]
    );
    let body = queued(&rig).expect("a save");
    assert_eq!(
        body["prompt_suffix_presets"].as_array().map(Vec::len),
        Some(2)
    );
}

#[test]
fn a_line_is_added_empty_focused_counted_and_saved_only_when_it_holds_something() {
    // TestTheButtons.test_the_add_button_of_the_lines_adds_a_line,
    // test_add_to_an_empty_list_hides_the_note_and_focuses_the_row,
    // test_what_is_typed_in_the_new_row_is_saved, and the sentence form of the first two
    let lines = three_presets();
    let rig = rig_with(json!({ "prompt_suffix_presets": [lines[0]] }));
    rig.page.click("suffix-presets-add");
    assert_eq!(
        boxes(&rig, PromptKind::Presets),
        vec![
            vec![
                "review".to_owned(),
                String::new(),
                "\nCheck the diff".to_owned()
            ],
            vec![String::new(), String::new(), String::new()],
        ]
    );
    assert_eq!(
        queued(&rig),
        None,
        "an empty line changes nothing the server keeps"
    );

    let rig = rig_with(json!({ "prompt_suffix_presets": [] }));
    numbered_texts(&rig);
    assert!(!rig.page.hidden_of("suffix-presets-empty"));
    rig.page.click("suffix-presets-add");
    assert!(rig.page.hidden_of("suffix-presets-empty"));
    assert_eq!(
        rig.page.focus_log(PromptKind::Presets),
        [Focus::FirstBox(0)]
    );
    assert_eq!(title_of(&rig, PromptKind::Presets, 0), "L1");

    let rig = rig_with(json!({ "resubmit_followups": ["a"] }));
    numbered_texts(&rig);
    rig.page.click("resubmit-followups-add");
    assert_eq!(sentences(&rig), ["a", ""]);
    assert_eq!(title_of(&rig, PromptKind::Followups, 1), "R3");
    assert_eq!(rig.page.text_of("resubmit-followups-count"), "2 of 20");
    assert!(rig.page.hidden_of("resubmit-followups-empty"));
    rig.page
        .type_row(PromptKind::Followups, 1, BoxField::Text, "b");
    assert_eq!(
        queued(&rig),
        Some(json!({ "resubmit_followups": ["a", "b"] }))
    );
}

#[test]
fn a_press_on_a_row_that_is_not_there_does_nothing() {
    // TestTheButtons.test_a_press_on_a_button_of_a_row_that_is_gone_does_nothing
    let rig = rig_with(json!({ "resubmit_followups": ["a", "b"] }));
    for action in RowAction::ALL {
        rig.page.press_row(PromptKind::Followups, 7, action);
    }
    assert_eq!(sentences(&rig), ["a", "b"]);
    assert_eq!(queued(&rig), None);
    assert!(rig.page.focus_log(PromptKind::Followups).is_empty());
}

#[test]
fn a_list_that_is_not_in_the_page_is_neither_saved_nor_a_reason_to_stop() {
    // TestTheButtons.test_a_list_that_is_not_in_the_page_is_neither_saved_nor_a_reason_to_throw
    let rig = rig_with(json!({ "resubmit_followups": ["a", "b"] }));
    rig.page.set_list_present(PromptKind::Followups, false);
    rig.page.click("resubmit-followups-add");
    rig.page
        .press_row(PromptKind::Followups, 0, RowAction::Remove);
    rig.page.press_row(PromptKind::Followups, 0, RowAction::Up);
    rig.page
        .type_row(PromptKind::Followups, 0, BoxField::Text, "c");
    rig.page.lang_changed();
    rig.manager.update_feedback_ui();
    assert_eq!(queued(&rig), None);
    assert!(rig.page.errors().is_empty());
}

#[test]
fn the_two_lists_do_not_touch_each_other() {
    // TestTheButtons.test_the_two_lists_do_not_touch_each_other
    let lines = three_presets();
    let rig = rig_with(json!({
        "resubmit_followups": ["a", "b"], "prompt_suffix_presets": [lines[0]],
    }));
    rig.page
        .press_row(PromptKind::Followups, 0, RowAction::Remove);
    assert_eq!(sentences(&rig), ["b"]);
    assert_eq!(line_names(&rig), ["review"]);
    assert_eq!(queued(&rig), Some(json!({ "resubmit_followups": ["b"] })));
}

// --- TestResetAndLanguage

#[test]
fn a_reset_that_fails_leaves_the_rows_and_the_mode_alone() {
    // TestResetAndLanguage.test_a_reset_that_fails_leaves_the_rows_alone
    let rig = rig_with(json!({ "resubmit_followups": ["a", "b"], "resubmit_mode": "rotate" }));
    rig.handles
        .http
        .answer(FEEDBACK_RESET, 400, r#"{"status":"error","message":"no"}"#);
    rig.page.click("reset-feedback-config-btn");
    rig.handles.settle();
    assert_eq!(sentences(&rig), ["a", "b"]);
    assert_eq!(rig.page.value_of("feedback-resubmit-mode"), "rotate");
}

#[test]
fn the_confirmation_of_a_reset_names_the_new_settings_and_a_refusal_sends_nothing() {
    // TestResetAndLanguage.test_the_confirmation_names_what_is_reset
    let rig = rig_with(json!({ "resubmit_followups": ["a"] }));
    rig.page.set_confirm(false);
    rig.page.click("reset-feedback-config-btn");
    rig.handles.settle();
    let asked = rig.page.confirms();
    assert_eq!(asked.len(), 1);
    for words in ["2nd auto-reply", "different text for some questions"] {
        assert!(asked[0].contains(words), "{words} is not in {}", asked[0]);
    }
    assert!(
        rig.posts(FEEDBACK_RESET).is_empty(),
        "a refusal sends nothing"
    );
    assert_eq!(sentences(&rig), ["a"]);
}

#[test]
fn a_reset_empties_both_lists_and_puts_back_the_mode() {
    // TestResetAndLanguage.test_a_reset_empties_both_lists_and_the_mode
    let rig = rig_with(json!({
        "resubmit_followups": ["a", "b"], "resubmit_mode": "rotate",
        "prompt_suffix_presets": three_presets(),
    }));
    assert_eq!(rig.page.value_of("feedback-resubmit-mode"), "rotate");
    rig.page.click("reset-feedback-config-btn");
    rig.handles.settle();
    assert_eq!(rig.posts(FEEDBACK_RESET).len(), 1);
    assert!(boxes(&rig, PromptKind::Followups).is_empty());
    assert!(boxes(&rig, PromptKind::Presets).is_empty());
    assert_eq!(rig.page.value_of("feedback-resubmit-mode"), "escalate");
    assert!(!rig.page.hidden_of("resubmit-followups-empty"));
    assert!(!rig.page.hidden_of("suffix-presets-empty"));
    assert_eq!(
        rig.last_status().map(|status| status.1),
        Some(StatusKind::Success)
    );
}

#[test]
fn a_language_change_writes_the_texts_of_the_rows_again_and_keeps_what_was_typed() {
    // TestResetAndLanguage.test_switching_the_language_writes_the_texts_again_without_rebuilding
    // (that the row nodes stay the same nodes is checked in the browser: tools/browser/g_page_c.mjs)
    let lines = three_presets();
    let rig = rig_with(json!({
        "resubmit_followups": ["a", "b"], "prompt_suffix_presets": [lines[0]],
    }));
    rig.page
        .type_row(PromptKind::Followups, 0, BoxField::Text, "typed since");
    {
        let mut texts = rig.text.texts.borrow_mut();
        for (key, text) in [
            ("settings.followupRound", "ZH round {{number}}"),
            ("settings.followupMoveUp", "ZH up {{number}}"),
            ("settings.followupPlaceholder", "ZH placeholder"),
            ("settings.presetLine", "ZH line {{number}}"),
            ("settings.presetSuffix", "ZH suffix"),
            ("settings.promptListCount", "ZH {{count}} of {{max}}"),
        ] {
            texts.insert(key.to_owned(), text.to_owned());
        }
    }
    rig.page.lang_changed();
    rig.handles.settle();
    assert_eq!(sentences(&rig), ["typed since", "b"]);
    assert_eq!(title_of(&rig, PromptKind::Followups, 0), "ZH round 2");
    assert_eq!(
        rig.page.sync_of(PromptKind::Followups, 1).expect("row").up,
        "ZH up 3"
    );
    assert_eq!(title_of(&rig, PromptKind::Presets, 0), "ZH line 1");
    assert_eq!(rig.page.text_of("resubmit-followups-count"), "ZH 2 of 20");
    match rig.page.fields_of(PromptKind::Followups) {
        Some(FieldTexts::Followups { placeholder }) => assert_eq!(placeholder, "ZH placeholder"),
        other => panic!("the followup boxes have no texts: {other:?}"),
    }
    match rig.page.fields_of(PromptKind::Presets) {
        Some(FieldTexts::Presets { suffix, .. }) => assert_eq!(suffix, "ZH suffix"),
        other => panic!("the line boxes have no texts: {other:?}"),
    }
}

#[test]
fn a_missing_list_does_not_stop_the_other_language_refreshes() {
    // TestResetAndLanguage.test_a_missing_list_does_not_stop_the_other_language_refreshes
    let rig = rig_with(json!({ "resubmit_followups": ["a"] }));
    rig.page.set_list_present(PromptKind::Followups, false);
    rig.page.set_list_present(PromptKind::Presets, false);
    let infos = rig.handles.http.count(INFO);
    rig.page.lang_changed();
    rig.handles.settle();
    assert_eq!(rig.handles.http.count(INFO), infos + 1);
}

// --- test_bark_settings_display_r852 (the page script half)

#[test]
fn the_saved_bark_setting_decides_whether_the_group_is_open() {
    // TestWebScript.test_the_saved_setting_decides_whether_the_group_is_open: the group starts in
    // the state opposite to the setting, so only a write can change it.
    for (enabled, hidden) in [(false, true), (true, false)] {
        let rig = Rig::new();
        rig.handles.http.answer(
            NOTIFY_GET,
            200,
            &server_config(json!({ "bark_enabled": enabled })),
        );
        rig.manager.boot();
        rig.handles.settle();
        rig.page.set_hidden("bark-settings-fields", !hidden);
        rig.manager.update_ui();
        assert_eq!(rig.page.hidden_of("bark-settings-fields"), hidden);
    }
}

#[test]
fn the_key_toggle_takes_the_translated_label_names_it_for_the_translation_pass_and_saves_nothing() {
    // TestWebScript.test_the_toggle_reveals_and_masks_and_saves_nothing and
    // test_the_toggle_label_is_translated_when_a_translation_exists
    let rig = Rig::booted();
    rig.text
        .texts
        .borrow_mut()
        .insert("settings.barkDeviceKeyHide".to_owned(), "T:Hide".to_owned());
    rig.page.click("bark-device-key-toggle");
    for name in ["aria-label", "title"] {
        assert_eq!(
            rig.page.attr_of("bark-device-key-toggle", name).as_deref(),
            Some("T:Hide")
        );
    }
    for name in ["data-i18n-title", "data-i18n-aria-label"] {
        assert_eq!(
            rig.page.attr_of("bark-device-key-toggle", name).as_deref(),
            Some("settings.barkDeviceKeyHide")
        );
    }
    rig.page.click("bark-device-key-toggle");
    for name in ["data-i18n-title", "data-i18n-aria-label"] {
        assert_eq!(
            rig.page.attr_of("bark-device-key-toggle", name).as_deref(),
            Some("settings.barkDeviceKeyShow")
        );
    }
    rig.handles.settle();
    assert!(rig.posts(NOTIFY_SET).is_empty());
}

#[test]
fn a_dialog_without_the_bark_group_still_saves_and_closes() {
    // TestWebScript.test_a_page_without_the_group_still_works
    let rig = Rig::booted();
    for id in [
        "bark-settings-fields",
        "bark-device-key",
        "bark-device-key-toggle",
    ] {
        rig.page.remove(id);
    }
    rig.open();
    rig.page.toggle("bark-notification-enabled", false);
    rig.handles.settle();
    rig.page.click("settings-close-btn");
    assert!(!rig.page.panel_open());
    let posts = rig.posts(NOTIFY_SET);
    assert_eq!(posts.len(), 1);
    assert_eq!(posts[0]["barkEnabled"], json!(false));
    assert!(rig.page.errors().is_empty());
}

#[test]
fn the_bark_status_is_written_again_in_the_new_language() {
    // test_the_bark_status_is_written_again_in_the_new_language
    let rig = Rig::booted();
    let url = "http://192.168.1.5:8080";
    assert_eq!(
        rig.page.text_of("bark-base-url-status-message"),
        BASE_OK.replace("{url}", url)
    );
    rig.text.texts.borrow_mut().insert(
        "settings.baseUrlStatusOk".to_owned(),
        "OK (zh) {url}".to_owned(),
    );
    rig.page.lang_changed();
    rig.handles.settle();
    assert_eq!(
        rig.page.text_of("bark-base-url-status-message"),
        format!("OK (zh) {url}")
    );
}

#[test]
fn the_warning_texts_of_the_bark_status_follow_too() {
    // test_the_warning_texts_of_the_bark_status_follow_too
    let rig = loopback_rig();
    rig.manager.boot();
    rig.handles.settle();
    let url = "http://127.0.0.1:8080";
    assert_eq!(
        rig.page.text_of("bark-base-url-status-message"),
        BASE_LOOPBACK.replace("{url}", url)
    );
    assert_eq!(
        rig.page.text_of("bark-base-url-status-suggestion"),
        BASE_SUGGEST_LAN
    );
    {
        let mut texts = rig.text.texts.borrow_mut();
        texts.insert(
            "settings.baseUrlStatusLoopback".to_owned(),
            "loopback (zh) {url}".to_owned(),
        );
        texts.insert(
            "settings.baseUrlSuggestLan".to_owned(),
            "suggestion (zh)".to_owned(),
        );
    }
    rig.page.lang_changed();
    rig.handles.settle();
    assert_eq!(
        rig.page.text_of("bark-base-url-status-message"),
        format!("loopback (zh) {url}")
    );
    assert_eq!(
        rig.page.text_of("bark-base-url-status-suggestion"),
        "suggestion (zh)"
    );
}

#[test]
fn the_four_status_rows_are_built_again_in_the_new_language() {
    // test_the_four_status_rows_are_built_again_in_the_new_language
    let rig = Rig::booted();
    rig.manager.update_status();
    let rows = [
        "browser-support-status",
        "notification-secure-context-status",
        "notification-permission-status",
        "audio-status",
    ];
    let first: Vec<String> = rows.iter().map(|id| rig.page.html_of(id)).collect();
    assert!(first.iter().all(|html| !html.is_empty()), "{first:?}");
    // The translation pass puts one generic sentence into each row before the hook runs.
    for id in rows {
        rig.page
            .set_html(id, &TrustedHtml::new("Detecting".to_owned()));
    }
    {
        let mut texts = rig.text.texts.borrow_mut();
        for key in [
            "env.supported",
            "env.permNotRequested",
            "env.audioUnavailable",
        ] {
            texts.insert(key.to_owned(), format!("{key} (zh)"));
        }
    }
    rig.page.lang_changed();
    rig.handles.settle();
    let after: Vec<String> = rows.iter().map(|id| rig.page.html_of(id)).collect();
    assert!(
        after.iter().all(|html| !html.contains("Detecting")),
        "{after:?}"
    );
    for (id, key) in [
        ("browser-support-status", "env.supported"),
        ("notification-permission-status", "env.permNotRequested"),
        ("audio-status", "env.audioUnavailable"),
    ] {
        assert!(
            rig.page.html_of(id).ends_with(&format!("{key} (zh)")),
            "{id}: {}",
            rig.page.html_of(id)
        );
    }
    // Switching back gives the rows that the first paint made.
    rig.text.texts.borrow_mut().clear();
    rig.page.lang_changed();
    rig.handles.settle();
    let back: Vec<String> = rows.iter().map(|id| rig.page.html_of(id)).collect();
    assert_eq!(back, first);
}

//! Replays `contract/vectors/ui_settings_dialog.json.gz`, recorded from `settings-manager.js` and
//! `dom-security.js` by `tools/golden/js/ui_settings_dialog.mjs`: the icons and rows of the status
//! block, the keys of the panel, the Tab trap and the fill of a template text.

mod common;

use std::sync::OnceLock;

use aiia_contract::vectors::{self, Replay};
use aiia_ui_core::settings_rules::dialog::{self, Focusable, Wrap};
use aiia_ui_core::settings_rules::status::{self, Env, Icon, Permission};
use common::cases;
use serde_json::{Value, json};

fn data() -> &'static Value {
    static DATA: OnceLock<Value> = OnceLock::new();
    DATA.get_or_init(|| vectors::load("ui_settings_dialog").expect("load vectors"))
}

fn str_of(value: &Value) -> &str {
    value.as_str().expect("a string")
}

/// The `t` of the recorder: the key, and the arguments in the order of their names.
fn say(key: &str, args: &[(&str, &str)]) -> String {
    if args.is_empty() {
        return key.to_owned();
    }
    let mut args = args.to_vec();
    args.sort_by_key(|(name, _)| *name);
    let inner: Vec<String> = args
        .iter()
        .map(|(name, value)| format!("{name}={value}"))
        .collect();
    format!("{key}{{{}}}", inner.join(","))
}

fn word_of(icon: Icon) -> &'static str {
    match icon {
        Icon::Success => "success",
        Icon::Error => "error",
        Icon::Warning => "warning",
        Icon::Paused => "paused",
    }
}

/// A row as the recorder writes it: the word of its icon and its text. The row must start with the
/// icon of that word, which `the_icons_are_the_ones_of_the_old_page` proves.
fn split_row(html: &str) -> Value {
    for icon in [Icon::Success, Icon::Error, Icon::Warning, Icon::Paused] {
        if let Some(text) = html.strip_prefix(icon.html()) {
            return json!({"icon": word_of(icon), "text": text});
        }
    }
    panic!("a row starts with no icon: {html}");
}

#[test]
fn the_icons_are_the_ones_of_the_old_page() {
    let mut replay = Replay::new();
    for case in cases(data(), "icons") {
        let word = str_of(&case["word"]);
        replay.check(
            "getStatusIcon",
            &case["word"],
            &json!(Icon::parse(word).html()),
            &case["html"],
        );
    }
    replay.finish("ui_settings_dialog icons");
}

#[test]
fn the_status_rows_say_what_the_old_page_says() {
    let mut replay = Replay::new();
    for case in cases(data(), "status") {
        let audio = case["audio"].as_str();
        let env = Env {
            supported: case["supported"] == json!(true),
            permission: Permission::parse(str_of(&case["permission"])),
            audio,
            secure: case["secure"].as_bool(),
            origin: str_of(&case["origin"]),
        };
        let rows = status::rows(&env, &say);
        let got = json!({
            "browser": split_row(&rows.browser),
            "permission": split_row(&rows.permission),
            "audio": split_row(&rows.audio),
            "secure": split_row(&rows.secure),
        });
        replay.check("updateStatus", case, &got, &case["rows"]);
    }
    replay.finish("ui_settings_dialog status");
}

#[test]
fn the_keydown_handler_ignores_composition_and_sorts_the_rest() {
    let mut replay = Replay::new();
    for case in cases(data(), "keys") {
        let composing = case["is_composing"] == json!(true);
        let key_code = case["key_code"].as_u64().unwrap_or(0) as u32;
        let key = str_of(&case["key"]);
        let calls: Vec<&str> = if dialog::is_composing_key(composing, key_code) {
            Vec::new()
        } else if key == "Escape" {
            vec!["hide"]
        } else {
            // Any other key goes to the trap, which looks only at Tab.
            vec!["trap"]
        };
        replay.check("keydown", case, &json!(calls), &case["calls"]);
    }
    replay.finish("ui_settings_dialog keys");
}

#[test]
fn the_tab_trap_wraps_where_the_old_one_does() {
    assert_eq!(
        str_of(&data()["trap_selector"]),
        "button:not([disabled]),[href],input:not([disabled]):not([type=\"hidden\"]),select:not([disabled]),textarea:not([disabled]),[tabindex]:not([tabindex=\"-1\"])",
    );
    let mut replay = Replay::new();
    for case in cases(data(), "trap") {
        let controls: Vec<Focusable> = case["controls"]
            .as_array()
            .expect("controls")
            .iter()
            .map(|control| Focusable {
                rendered: control["rendered"] == json!(true),
                aria_hidden: control["aria_hidden"] == json!(true),
            })
            .collect();
        let active = case["active"].as_u64().map(|place| place as usize);
        let shift = case["shift"] == json!(true);
        // The page asks the trap only for Tab. A key of another name never reaches it.
        let wrap = if str_of(&case["key"]) == "Tab" {
            dialog::trap_tab(&controls, active, shift)
        } else {
            Wrap::Stay
        };
        let got = match wrap {
            Wrap::Stay => json!({"prevented": false, "focused": null}),
            Wrap::ToFirst => {
                let first = controls
                    .iter()
                    .position(|control| control.rendered && !control.aria_hidden)
                    .expect("a first control");
                json!({"prevented": true, "focused": first})
            }
            Wrap::ToLast => {
                let last = controls
                    .iter()
                    .rposition(|control| control.rendered && !control.aria_hidden)
                    .expect("a last control");
                json!({"prevented": true, "focused": last})
            }
        };
        let want = json!({"prevented": case["prevented"], "focused": case["focused"]});
        replay.check("trapTabFocus", case, &got, &want);
    }
    replay.finish("ui_settings_dialog trap");
}

#[test]
fn a_template_is_filled_as_string_replace_fills_it() {
    let mut replay = Replay::new();
    for case in cases(data(), "replace") {
        let got = dialog::replace_first(
            str_of(&case["text"]),
            str_of(&case["pattern"]),
            str_of(&case["replacement"]),
        );
        replay.check("replace", case, &json!(got), &case["result"]);
    }
    replay.finish("ui_settings_dialog replace");
}

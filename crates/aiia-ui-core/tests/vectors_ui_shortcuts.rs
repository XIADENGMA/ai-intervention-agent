//! Replays `contract/vectors/ui_shortcuts.json.gz`, recorded from `keyboard-shortcuts.js` and the
//! page keys of `app.js` by `tools/golden/js/ui_shortcuts.mjs`.

mod common;

use aiia_contract::vectors::{self, Replay};
use aiia_ui_core::shortcuts::global::{self, PageAction, PageState};
use aiia_ui_core::shortcuts::{
    self, ACTIVE_TAB_CLASS, ButtonState, DefaultAction, KeyEvent, OPEN_MODAL_SELECTOR, Options,
    Registry, TASK_TAB_SELECTOR, Target,
};
use common::{cases, text};
use serde_json::{Value, json};

fn load() -> Value {
    vectors::load("ui_shortcuts").expect("load vectors")
}

/// A recorded string, or the empty text for what the page sees as a missing value.
fn text_or_empty(value: &Value) -> String {
    if value.is_string() || value.get("$utf16").is_some() {
        text(value)
    } else {
        String::new()
    }
}

/// A recorded flag. A missing field is recorded as `$undefined`, which is falsy.
fn flag(value: &Value) -> bool {
    value.as_bool().unwrap_or(false)
}

/// A recorded target. Only a string is a tag name, as in the page, which treats any other value
/// as the empty name.
fn target_of(spec: &Value) -> Option<Target> {
    if spec.is_null() {
        return None;
    }
    Some(Target {
        tag_name: spec["tag"].is_string().then(|| text(&spec["tag"])),
        is_content_editable: flag(&spec["editable"]),
    })
}

fn event_of(spec: &Value) -> KeyEvent {
    KeyEvent {
        key: text_or_empty(&spec["key"]),
        code: text_or_empty(&spec["code"]),
        ctrl: flag(&spec["ctrl"]),
        alt: flag(&spec["alt"]),
        shift: flag(&spec["shift"]),
        meta: flag(&spec["meta"]),
        repeat: flag(&spec["repeat"]),
        is_composing: false,
        key_code: 0,
    }
}

fn options_of(spec: &Value) -> Options {
    let defaults = Options::default();
    let pick =
        |name: &str, default: bool| spec.get(name).and_then(Value::as_bool).unwrap_or(default);
    Options {
        prevent_default: pick("preventDefault", defaults.prevent_default),
        stop_propagation: pick("stopPropagation", defaults.stop_propagation),
        allow_in_inputs: pick("allowInInputs", defaults.allow_in_inputs),
        allow_repeat: pick("allowRepeat", defaults.allow_repeat),
    }
}

fn options_json(options: &Options) -> Value {
    json!({
        "preventDefault": options.prevent_default,
        "stopPropagation": options.stop_propagation,
        "allowInInputs": options.allow_in_inputs,
        "allowRepeat": options.allow_repeat,
    })
}

#[test]
fn the_registry_asks_the_document_what_the_recorder_saw() {
    let data = load();
    let mut want: Vec<String> = data["constants"]["selectors"]
        .as_array()
        .expect("selectors")
        .iter()
        .map(text)
        .collect();
    want.sort();
    let mut got = vec![OPEN_MODAL_SELECTOR.to_owned(), TASK_TAB_SELECTOR.to_owned()];
    got.sort();
    assert_eq!(got, want);
    assert_eq!(
        data["constants"]["classes"],
        json!([ACTIVE_TAB_CLASS]),
        "the class that marks the selected tab"
    );
}

#[test]
fn shortcut_texts_parse_to_the_modifiers_and_the_key_of_the_page() {
    let data = load();
    let mut replay = Replay::new();
    for case in cases(&data, "parse") {
        let parsed = shortcuts::parse_shortcut(&text(&case["text"]));
        let got = json!({
            "ctrl": parsed.modifiers.ctrl,
            "alt": parsed.modifiers.alt,
            "shift": parsed.modifiers.shift,
            "meta": parsed.modifiers.meta,
            "key": parsed.key,
            "id": shortcuts::build_shortcut_id(parsed.modifiers, &parsed.key),
        });
        let want = json!({
            "ctrl": case["ctrl"],
            "alt": case["alt"],
            "shift": case["shift"],
            "meta": case["meta"],
            "key": case["key"],
            "id": case["id"],
        });
        replay.check("parse_shortcut", &case["text"], &got, &want);
    }
    for case in cases(&data, "register_ids") {
        let mut registry = Registry::new();
        registry.register(&text(&case["text"]), (), Options::default());
        let got: Vec<&str> = registry.ids().collect();
        replay.check("register", &case["text"], &json!(got), &case["ids"]);
    }
    for case in cases(&data, "normalize_key") {
        let got = shortcuts::normalize_key_for_id(&text(&case["key"]));
        replay.check(
            "normalize_key_for_id",
            &case["key"],
            &json!(got),
            &case["id"],
        );
    }
    replay.finish("ui_shortcuts parse");
}

#[test]
fn a_key_event_gets_the_id_of_the_page() {
    let data = load();
    let mut replay = Replay::new();
    for case in cases(&data, "event_ids") {
        let got = shortcuts::shortcut_id(&event_of(&case["event"]));
        replay.check("shortcut_id", &case["event"], &json!(got), &case["id"]);
    }
    replay.finish("ui_shortcuts event ids");
}

#[test]
fn a_typing_target_ignores_a_plain_shortcut() {
    let data = load();
    let mut replay = Replay::new();
    for case in cases(&data, "ignore") {
        let target = target_of(&case["target"]);
        let options = Options {
            allow_in_inputs: flag(&case["allow"]),
            ..Options::default()
        };
        let got = shortcuts::should_ignore(target.as_ref(), &options);
        replay.check(
            "should_ignore",
            &json!([case["target"], case["allow"]]),
            &json!(got),
            &case["ret"],
        );
    }
    let options = Options::default();
    replay.check(
        "should_ignore without a target",
        &json!(null),
        &json!(shortcuts::should_ignore(None, &options)),
        &data["ignore_no_target"]["ret"],
    );
    replay.finish("ui_shortcuts ignore");
}

#[test]
fn the_active_tab_is_the_first_one_with_the_class() {
    let data = load();
    let mut replay = Replay::new();
    for case in cases(&data, "tab_index") {
        let tabs: Vec<bool> = case["tabs"]
            .as_array()
            .expect("tabs")
            .iter()
            .map(flag)
            .collect();
        let got = shortcuts::active_tab_index(&tabs).map_or(-1, |i| i as i64);
        replay.check("active_tab_index", &case["tabs"], &json!(got), &case["ret"]);
    }
    replay.finish("ui_shortcuts tab index");
}

#[test]
fn init_registers_the_default_shortcuts_for_each_platform() {
    let data = load();
    let mut replay = Replay::new();
    for case in cases(&data, "defaults") {
        let platform = text(&case["platform"]);
        let table = shortcuts::default_shortcuts(shortcuts::is_mac_platform(&platform));
        let mut registry = Registry::new();
        for entry in &table {
            registry.register(&entry.shortcut, entry.action, entry.options);
        }
        let got: Vec<Value> = registry
            .iter()
            .map(|(id, _, options)| json!({ "id": id, "options": options_json(options) }))
            .collect();
        replay.check(
            "default shortcuts",
            &case["platform"],
            &json!(got),
            &case["entries"],
        );
        // `init` also starts to listen.
        assert_eq!(case["listening"], json!(true));
    }
    replay.finish("ui_shortcuts defaults");
}

/// What a registry entry runs in the replay: a default of the page, or a custom one that the
/// script registered.
#[derive(Debug, Clone, Copy)]
enum Action {
    Default(DefaultAction),
    Custom(u64),
}

/// The state of the fake page around the registry.
struct Page {
    modal: bool,
    tabs: Vec<bool>,
    submit: ButtonState,
    settings: bool,
    image_modal: String,
    close_fn: bool,
    theme: bool,
    help: bool,
}

impl Page {
    fn from(state: &Value) -> Self {
        Self {
            modal: flag(&state["modal"]),
            tabs: state["tabs"]
                .as_array()
                .expect("tabs")
                .iter()
                .map(flag)
                .collect(),
            submit: match state["submit"].as_str().expect("submit") {
                "enabled" => ButtonState::Enabled,
                "disabled" => ButtonState::Disabled,
                "missing" => ButtonState::Missing,
                other => panic!("unknown button state {other}"),
            },
            settings: flag(&state["settings"]),
            image_modal: state["imageModal"]
                .as_str()
                .expect("image modal")
                .to_owned(),
            close_fn: flag(&state["closeFn"]),
            theme: flag(&state["theme"]),
            help: flag(&state["help"]),
        }
    }
}

/// What the page does for a key: whether the default was prevented, whether the propagation was
/// stopped, and the effects of the callback that ran.
fn press(registry: &Registry<Action>, page: &Page, spec: &Value) -> Value {
    let event = event_of(spec);
    let target = target_of(&spec["target"]);
    let dispatch = registry.dispatch(&event, target.as_ref());
    let mut prevented = dispatch.prevent_default;
    let mut effects: Vec<String> = Vec::new();
    match dispatch.action {
        None => {}
        Some(Action::Custom(id)) => {
            let suffix = if event.repeat { ":repeat" } else { "" };
            effects.push(format!("custom:{id}{suffix}"));
        }
        Some(Action::Default(action)) => match action {
            DefaultAction::CloseImageModal => {
                if page.image_modal == "shown" {
                    effects.push(
                        if page.close_fn {
                            "close-image-modal"
                        } else {
                            "remove-class:show"
                        }
                        .to_owned(),
                    );
                }
            }
            DefaultAction::Submit => {
                if shortcuts::submit_may_click(event.repeat, page.modal, page.submit) {
                    effects.push("click:submit".to_owned());
                }
            }
            DefaultAction::ShowHelp => {
                if page.help {
                    effects.push("show-help".to_owned());
                }
            }
            DefaultAction::OpenSettings => {
                if page.settings {
                    effects.push("click:settings".to_owned());
                }
            }
            DefaultAction::ToggleTheme => {
                if page.theme {
                    effects.push("toggle-theme".to_owned());
                }
            }
            DefaultAction::NextTask | DefaultAction::PrevTask => {
                let step = action.task_step().expect("a task key has a step");
                if let Some(index) = shortcuts::task_switch(step, page.modal, &page.tabs) {
                    // The callback prevents the default itself, whatever the registration says.
                    prevented = true;
                    effects.push(format!("click:tab:{index}"));
                }
            }
        },
    }
    json!({
        "prevented": prevented,
        "stopped": dispatch.stop_propagation,
        "effects": effects,
    })
}

#[test]
fn scripts_of_registrations_and_keys_match_the_page() {
    let data = load();
    let mut replay = Replay::new();
    let mut keys = 0;
    for script in cases(&data, "scripts") {
        let name = script["name"].as_str().expect("name");
        let platform = text(&script["platform"]);
        let mut registry: Registry<Action> = Registry::new();
        for entry in shortcuts::default_shortcuts(shortcuts::is_mac_platform(&platform)) {
            registry.register(
                &entry.shortcut,
                Action::Default(entry.action),
                entry.options,
            );
        }
        let mut page = Page::from(&json!({
            "modal": false, "tabs": [], "submit": "enabled", "settings": true,
            "imageModal": "missing", "closeFn": true, "theme": true, "help": true,
        }));
        for (index, op) in script["ops"].as_array().expect("ops").iter().enumerate() {
            let what = format!("{name} op {index} {}", op["op"].as_str().expect("op"));
            let mut got = serde_json::Map::new();
            match op["op"].as_str().expect("op") {
                "state" => page = Page::from(&op["state"]),
                "register" => {
                    let replaced = registry.register(
                        &text(&op["text"]),
                        Action::Custom(op["custom"].as_u64().expect("custom id")),
                        options_of(&op["options"]),
                    );
                    got.insert("replaced".into(), json!(replaced));
                }
                "unregister" => {
                    registry.unregister(&text(&op["text"]));
                }
                "key" => {
                    keys += 1;
                    let result = press(&registry, &page, &op["spec"]);
                    for field in ["prevented", "stopped", "effects"] {
                        got.insert(field.into(), result[field].clone());
                    }
                }
                "all" => {}
                other => panic!("unknown op {other}"),
            }
            let ids: Vec<&str> = registry.ids().collect();
            got.insert("ids".into(), json!(ids));
            for (field, value) in &got {
                replay.check(
                    &format!("{what} {field}"),
                    &json!(null),
                    value,
                    &op[field.as_str()],
                );
            }
        }
    }
    assert!(keys > 1_500, "the scripts pressed {keys} keys");
    replay.finish("ui_shortcuts scripts");
}

#[test]
fn the_platform_and_the_phone_tests_match_the_page() {
    let data = load();
    let mut replay = Replay::new();
    for case in cases(&data, "platform") {
        let got = global::detect_platform(&text(&case["platform"]), &text(&case["user_agent"]));
        replay.check(
            "detect_platform",
            &json!([case["platform"], case["user_agent"]]),
            &json!(got.as_str()),
            &case["ret"],
        );
    }
    for case in cases(&data, "mobile") {
        let touch = case["touch"]
            .as_u64()
            .map_or(0, |n| u32::try_from(n).expect("touch"));
        let got =
            global::is_mobile_device(&text(&case["user_agent"]), touch, &text(&case["platform"]));
        replay.check(
            "is_mobile_device",
            &json!([case["user_agent"], case["touch"], case["platform"]]),
            &json!(got),
            &case["ret"],
        );
    }
    for case in cases(&data, "hints") {
        let is_mac = text(&case["platform"]) == "mac";
        let mut got = serde_json::Map::new();
        for hint in global::shortcut_hints(is_mac) {
            got.insert(hint.element_id.to_owned(), json!(hint.text));
        }
        replay.check(
            "shortcut_hints",
            &case["platform"],
            &Value::Object(got),
            &case["texts"],
        );
    }
    for case in cases(&data, "editable") {
        let target = target_of(&case["target"]);
        replay.check(
            "is_editable_target",
            &case["target"],
            &json!(global::is_editable_target(target.as_ref())),
            &case["ret"],
        );
    }
    replay.finish("ui_shortcuts platform");
}

#[test]
fn the_page_keys_do_what_handle_global_keydown_does() {
    let data = load();
    let mut replay = Replay::new();
    for case in cases(&data, "global_keys") {
        let page = &case["page"];
        let platform = global::detect_platform(&text(&page["platform"]), &text(&page["agent"]));
        let state = PageState {
            is_mac: platform.is_mac(),
            modal_open: flag(&case["modal"]),
            has_selected_images: case["images"].as_u64().is_some_and(|n| n > 0),
        };
        let target = target_of(&case["spec"]["target"]);
        let result =
            global::handle_global_keydown(&event_of(&case["spec"]), target.as_ref(), &state);
        let upload_present = case["upload"] == "present";
        let effects: Vec<&str> = match result.action {
            PageAction::None => vec![],
            PageAction::Submit => vec!["submit"],
            PageAction::InsertCodeFromClipboard => vec!["insert-code"],
            // The page clicks the button only when it exists and can click.
            PageAction::UploadImage if upload_present => vec!["click:upload"],
            PageAction::UploadImage => vec![],
            PageAction::ClearAllImages => vec!["clear-images"],
            PageAction::TestNotification => vec!["test-notification"],
        };
        replay.check(
            "handle_global_keydown",
            &json!([
                case["page"],
                case["spec"],
                case["images"],
                case["modal"],
                case["upload"]
            ]),
            &json!({ "prevented": result.prevent_default, "effects": effects }),
            &json!({ "prevented": case["prevented"], "effects": case["effects"] }),
        );
    }
    replay.finish("ui_shortcuts global keys");
}

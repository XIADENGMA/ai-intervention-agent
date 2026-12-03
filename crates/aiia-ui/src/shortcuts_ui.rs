//! The keys of the page (F-021, F-022).
//!
//! Three sets of rules answer a key, and the old page wires each on its own:
//!
//! - The registry of `keyboard-shortcuts.js`: Escape, `t`, the bracket keys, and Ctrl or Cmd with
//!   Enter, `/` and `,`. Other slices add keys with [`Shortcuts::register`].
//! - The page keys of `app.js`: send, insert code, upload, delete and the test notification.
//! - The answer box of `feedback_submit_mode.js`: a plain Enter sends in `enter` mode.
//!
//! The rules are plain functions in [`aiia_ui_core::shortcuts`]. This file reads the event, asks
//! the rules, and does what they say through the page or a seam. The event goes in as a
//! [`KeyHandle`] so that a host test sees the order of the calls.
//!
//! Both document listeners fire for Ctrl or Cmd with Enter, as they do on the old page: the
//! registry clicks the button and the page key calls the send function. The busy mark that the
//! first of them sets keeps the second from sending again.

use std::cell::RefCell;
use std::rc::Rc;

use aiia_ui_core::shortcuts::global::{
    PageAction, PageState, ShortcutHint, detect_platform, handle_global_keydown, is_mobile_device,
    shortcut_hints,
};
use aiia_ui_core::shortcuts::submit_mode::{SubmitModeStore, textarea_keydown};
use aiia_ui_core::shortcuts::{
    ACTIVE_TAB_CLASS, ButtonState, DefaultAction, KeyEvent, OPEN_MODAL_SELECTOR, Options, Registry,
    TASK_TAB_SELECTOR, Target, default_shortcuts, is_mac_platform, submit_may_click, task_switch,
};
use aiia_ui_core::storage::{Storage, StorageError};
use aiia_ui_web::dom;
use aiia_ui_web::els::Els;
use aiia_ui_web::events::{Listener, is_ime_key};
use aiia_ui_web::storage::Store;
use wasm_bindgen::JsCast;
use web_sys::{Element, HtmlElement, KeyboardEvent};

use crate::app_ctx::AppCtx;
use crate::seams::Shortcuts;
use crate::submit::Submit;

/// What a registered key does.
#[derive(Clone)]
pub enum Action {
    /// One of the keys that the page registers itself.
    Default(DefaultAction),
    /// A key that another part of the page registered.
    Custom(Rc<dyn Fn()>),
}

/// The part of a key event that the rules may change.
pub trait KeyHandle {
    fn prevent_default(&self);
    fn stop_propagation(&self);
}

impl KeyHandle for KeyboardEvent {
    fn prevent_default(&self) {
        web_sys::Event::prevent_default(self);
    }

    fn stop_propagation(&self) {
        web_sys::Event::stop_propagation(self);
    }
}

/// What the browser says about itself.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Navigator {
    /// `navigator.platform`.
    pub platform: String,
    /// `navigator.userAgent`.
    pub user_agent: String,
    /// `navigator.maxTouchPoints`.
    pub max_touch_points: u32,
}

/// What the keys read from the page and click on it.
pub trait KeysView {
    fn navigator(&self) -> Navigator;
    /// `OPEN_MODAL_SELECTOR` finds a dialog.
    fn modal_open(&self) -> bool;
    fn submit_button(&self) -> ButtonState;
    /// `#submit-btn.click()`.
    fn click_submit(&self);
    /// `#settings-btn.click()`.
    fn click_settings(&self);
    /// `#upload-image-btn.click()`.
    fn click_upload(&self);
    /// The visible task tabs, each as whether it is the active one.
    fn tabs(&self) -> Vec<bool>;
    fn click_tab(&self, index: usize);
    /// Write the five hints of the shortcut list.
    fn show_hints(&self, hints: &[ShortcutHint]);
    /// `#feedback-submit-mode-select.value`, read and written.
    fn mode_select_value(&self) -> String;
    fn set_mode_select(&self, value: &str);
}

/// The local storage of the page as the storage that the mode rules read.
struct StoreAdapter(Rc<dyn Store>);

impl Storage for StoreAdapter {
    fn get_item(&self, key: &str) -> Result<Option<String>, StorageError> {
        Ok(self.0.get(key))
    }

    fn set_item(&mut self, key: &str, value: &str) -> Result<(), StorageError> {
        if self.0.set(key, value) {
            Ok(())
        } else {
            Err(StorageError("setItem was refused".to_owned()))
        }
    }

    fn remove_item(&mut self, key: &str) -> Result<(), StorageError> {
        if self.0.remove(key) {
            Ok(())
        } else {
            Err(StorageError("removeItem was refused".to_owned()))
        }
    }
}

/// The keys of the page.
pub struct ShortcutsUi {
    ctx: AppCtx,
    view: Rc<dyn KeysView>,
    submit: Rc<Submit>,
    registry: RefCell<Registry<Action>>,
    mode: RefCell<SubmitModeStore<StoreAdapter>>,
}

impl ShortcutsUi {
    /// The registry holds the default keys of the browser's platform, as `init` leaves it. The
    /// platform is read once, as `registerDefaults` reads it.
    pub fn new(ctx: AppCtx, view: Rc<dyn KeysView>, submit: Rc<Submit>) -> Rc<Self> {
        let is_mac = is_mac_platform(&view.navigator().platform);
        let mut registry = Registry::new();
        for entry in default_shortcuts(is_mac) {
            registry.register(
                &entry.shortcut,
                Action::Default(entry.action),
                entry.options,
            );
        }
        let mode = SubmitModeStore::new(StoreAdapter(ctx.local()));
        Rc::new(Self {
            ctx,
            view,
            submit,
            registry: RefCell::new(registry),
            mode: RefCell::new(mode),
        })
    }

    /// The part of `initializeApp` that sets the hints, and of `setupSelectListener` that shows
    /// the stored mode in the select.
    pub fn show_initial_state(&self) {
        let navigator = self.view.navigator();
        if !is_mobile_device(
            &navigator.user_agent,
            navigator.max_touch_points,
            &navigator.platform,
        ) {
            let is_mac = detect_platform(&navigator.platform, &navigator.user_agent).is_mac();
            self.view.show_hints(&shortcut_hints(is_mac));
        }
        let mode = self.mode.borrow().select_value();
        self.view.set_mode_select(mode);
    }

    /// `getAll`: the ids of the registered keys, in the order that they were first registered.
    pub fn ids(&self) -> Vec<String> {
        self.registry.borrow().ids().map(str::to_owned).collect()
    }

    /// `handleKeydown` of the registry.
    pub fn registry_key(&self, event: &KeyEvent, target: Option<&Target>, handle: &dyn KeyHandle) {
        let (prevent_default, stop_propagation, action) = {
            let registry = self.registry.borrow();
            let dispatch = registry.dispatch(event, target);
            (
                dispatch.prevent_default,
                dispatch.stop_propagation,
                dispatch.action.cloned(),
            )
        };
        if prevent_default {
            handle.prevent_default();
        }
        if stop_propagation {
            handle.stop_propagation();
        }
        // The borrow is over, so an action may register another key.
        match action {
            Some(Action::Custom(handler)) => handler(),
            Some(Action::Default(action)) => self.run_default(action, event, handle),
            None => {}
        }
    }

    fn run_default(&self, action: DefaultAction, event: &KeyEvent, handle: &dyn KeyHandle) {
        let seams = self.ctx.seams();
        match action {
            DefaultAction::CloseImageModal => {
                // The large view listens for Escape itself while it is open
                // (`handleModalKeydown`), so the old shortcut closed a view that was closed
                // already. The seam of the viewer closes a picture of the message, and S6's own
                // listener closes one that the person attached.
                seams.viewer.close_from_prompt();
            }
            DefaultAction::Submit => {
                if submit_may_click(
                    event.repeat,
                    self.view.modal_open(),
                    self.view.submit_button(),
                ) {
                    self.view.click_submit();
                }
            }
            DefaultAction::ShowHelp => seams.help.show(),
            DefaultAction::OpenSettings => self.view.click_settings(),
            DefaultAction::ToggleTheme => seams.theme.toggle(),
            DefaultAction::NextTask | DefaultAction::PrevTask => {
                let Some(step) = action.task_step() else {
                    return;
                };
                if let Some(index) = task_switch(step, self.view.modal_open(), &self.view.tabs()) {
                    handle.prevent_default();
                    self.view.click_tab(index);
                }
            }
        }
    }

    /// `handleGlobalKeydown`.
    pub fn page_key(&self, event: &KeyEvent, target: Option<&Target>, handle: &dyn KeyHandle) {
        let seams = self.ctx.seams();
        let navigator = self.view.navigator();
        let state = PageState {
            is_mac: detect_platform(&navigator.platform, &navigator.user_agent).is_mac(),
            modal_open: self.view.modal_open(),
            has_selected_images: seams.images.count() > 0,
        };
        let key = handle_global_keydown(event, target, &state);
        if key.prevent_default {
            handle.prevent_default();
        }
        match key.action {
            PageAction::None => {}
            PageAction::Submit => self.submit.press(),
            PageAction::InsertCodeFromClipboard => seams.code_insert.insert_from_clipboard(),
            PageAction::UploadImage => self.view.click_upload(),
            PageAction::ClearAllImages => seams.images.clear(),
            PageAction::TestNotification => seams.notifier.run_test(),
        }
    }

    /// `handleTextareaKeydown`. The mode is read from storage at each key, as the old page reads
    /// it, so a change in another tab takes effect at once.
    pub fn answer_key(&self, event: &KeyEvent, handle: &dyn KeyHandle) {
        let mode = self.mode.borrow().get_mode();
        let key = textarea_keydown(mode, event, self.view.submit_button());
        if key.prevent_default {
            handle.prevent_default();
        }
        if key.click_submit {
            self.view.click_submit();
        }
    }

    /// `handleSubmitModeSelectChange`: store the mode that the select shows. A value that is not
    /// a mode changes nothing.
    pub fn mode_changed(&self) -> bool {
        let value = self.view.mode_select_value();
        self.mode
            .borrow_mut()
            .set_mode(&value, self.ctx.clock().now_ms())
    }
}

impl Shortcuts for ShortcutsUi {
    /// `KeyboardShortcuts.register(shortcut, callback)` with the options that it has by default.
    fn register(&self, combo: &str, handler: Box<dyn Fn()>) {
        self.registry.borrow_mut().register(
            combo,
            Action::Custom(Rc::from(handler)),
            Options::default(),
        );
    }
}

/// The page: the buttons, the tabs and the select.
pub struct WebKeysView {
    els: Rc<Els>,
}

impl WebKeysView {
    pub fn new(ctx: &AppCtx) -> Self {
        Self { els: ctx.els() }
    }
}

impl KeysView for WebKeysView {
    fn navigator(&self) -> Navigator {
        let Ok(window) = dom::window() else {
            return Navigator::default();
        };
        let navigator = window.navigator();
        Navigator {
            platform: navigator.platform().unwrap_or_default(),
            user_agent: navigator.user_agent().unwrap_or_default(),
            max_touch_points: u32::try_from(navigator.max_touch_points()).unwrap_or_default(),
        }
    }

    fn modal_open(&self) -> bool {
        dom::query::<Element>(OPEN_MODAL_SELECTOR).is_some()
    }

    fn submit_button(&self) -> ButtonState {
        if self.els.submit_btn.disabled() {
            ButtonState::Disabled
        } else {
            ButtonState::Enabled
        }
    }

    fn click_submit(&self) {
        self.els.submit_btn.click();
    }

    fn click_settings(&self) {
        self.els.settings_btn.click();
    }

    fn click_upload(&self) {
        self.els.upload_image_btn.click();
    }

    fn tabs(&self) -> Vec<bool> {
        dom::query_all(TASK_TAB_SELECTOR)
            .iter()
            .map(|tab| dom::has_class(tab, ACTIVE_TAB_CLASS))
            .collect()
    }

    fn click_tab(&self, index: usize) {
        if let Some(tab) = dom::query_all(TASK_TAB_SELECTOR).get(index)
            && let Some(tab) = tab.dyn_ref::<HtmlElement>()
        {
            tab.click();
        }
    }

    fn show_hints(&self, hints: &[ShortcutHint]) {
        for hint in hints {
            if let Some(element) = dom::by_id::<Element>(hint.element_id) {
                dom::set_text(&element, &hint.text);
            }
        }
    }

    fn mode_select_value(&self) -> String {
        self.els.feedback_submit_mode_select.value()
    }

    fn set_mode_select(&self, value: &str) {
        self.els.feedback_submit_mode_select.set_value(value);
    }
}

/// The rules' view of an event.
fn key_event(event: &KeyboardEvent) -> KeyEvent {
    KeyEvent {
        key: event.key(),
        code: event.code(),
        ctrl: event.ctrl_key(),
        alt: event.alt_key(),
        shift: event.shift_key(),
        meta: event.meta_key(),
        repeat: event.repeat(),
        is_composing: event.is_composing(),
        key_code: event.key_code(),
    }
}

/// The element that the key came from. The document and the window have no tag name.
fn key_target(event: &KeyboardEvent) -> Target {
    let Some(element) = event
        .target()
        .and_then(|target| target.dyn_into::<Element>().ok())
    else {
        return Target::default();
    };
    let is_content_editable = element
        .dyn_ref::<HtmlElement>()
        .is_some_and(HtmlElement::is_content_editable);
    Target {
        tag_name: Some(element.tag_name()),
        is_content_editable,
    }
}

/// Listen to the keys of the page. The listeners go to the context, which drops them when the
/// page goes.
pub(crate) fn bind(ctx: &AppCtx, keys: &Rc<ShortcutsUi>) {
    let els = ctx.els();
    let Ok(document) = dom::document() else {
        return;
    };

    // The order of the three listeners on the document is the order of the old files: the
    // registry first, then the page keys.
    let on_registry = Rc::clone(keys);
    let registry = Listener::add(document.as_ref(), "keydown", move |event: KeyboardEvent| {
        on_registry.registry_key(&key_event(&event), Some(&key_target(&event)), &event);
    });
    let on_page = Rc::clone(keys);
    let page = Listener::add(document.as_ref(), "keydown", move |event: KeyboardEvent| {
        on_page.page_key(&key_event(&event), Some(&key_target(&event)), &event);
    });
    // The answer box takes the key in the capture phase, before any other handler of the box.
    let on_answer = Rc::clone(keys);
    let answer = Listener::add_capture(
        els.feedback_text.as_ref(),
        "keydown",
        move |event: KeyboardEvent| {
            if is_ime_key(&event) {
                return;
            }
            on_answer.answer_key(&key_event(&event), &event);
        },
    );
    let on_mode = Rc::clone(keys);
    let mode = Listener::add(
        els.feedback_submit_mode_select.as_ref(),
        "change",
        move |_: web_sys::Event| {
            on_mode.mode_changed();
        },
    );
    for listener in [registry, page, answer, mode] {
        match listener {
            Ok(listener) => ctx.keep(listener),
            Err(error) => web_sys::console::warn_1(&wasm_bindgen::JsValue::from_str(&format!(
                "Cannot bind a key listener: {error}"
            ))),
        }
    }
}

pub mod doubles {
    //! A page and an event that record what the keys did, for host tests.

    use std::cell::{Cell, RefCell};
    use std::rc::Rc;

    use aiia_ui_core::shortcuts::ButtonState;
    use aiia_ui_core::shortcuts::global::ShortcutHint;

    use super::{KeyHandle, KeysView, Navigator};

    /// An event that records which of its methods were called, in order.
    #[derive(Debug, Default)]
    pub struct FakeKey {
        pub calls: RefCell<Vec<&'static str>>,
    }

    impl FakeKey {
        pub fn prevented(&self) -> bool {
            self.calls.borrow().contains(&"prevent_default")
        }

        pub fn stopped(&self) -> bool {
            self.calls.borrow().contains(&"stop_propagation")
        }
    }

    impl KeyHandle for FakeKey {
        fn prevent_default(&self) {
            self.calls.borrow_mut().push("prevent_default");
        }

        fn stop_propagation(&self) {
            self.calls.borrow_mut().push("stop_propagation");
        }
    }

    /// A page with a send button, a settings button, an upload button and some task tabs.
    pub struct FakeKeysView {
        pub navigator: RefCell<Navigator>,
        pub modal_open: Cell<bool>,
        pub button: Cell<ButtonState>,
        /// For each visible tab: is it the active one.
        pub tabs: RefCell<Vec<bool>>,
        pub hints: RefCell<Vec<ShortcutHint>>,
        pub select: RefCell<String>,
        /// What was clicked, in order: `submit`, `settings`, `upload`, `tab N`.
        pub clicks: RefCell<Vec<String>>,
        /// What the click on the send button sets going, as the listener of the real button does.
        pub on_submit_click: RefCell<Option<Rc<dyn Fn()>>>,
    }

    impl Default for FakeKeysView {
        fn default() -> Self {
            Self {
                navigator: RefCell::new(Navigator {
                    platform: "Linux x86_64".to_owned(),
                    user_agent: "Mozilla/5.0 (X11; Linux x86_64)".to_owned(),
                    max_touch_points: 0,
                }),
                modal_open: Cell::new(false),
                button: Cell::new(ButtonState::Enabled),
                tabs: RefCell::new(Vec::new()),
                hints: RefCell::new(Vec::new()),
                select: RefCell::new(String::new()),
                clicks: RefCell::new(Vec::new()),
                on_submit_click: RefCell::new(None),
            }
        }
    }

    impl FakeKeysView {
        pub fn on_mac() -> Self {
            let view = Self::default();
            *view.navigator.borrow_mut() = Navigator {
                platform: "MacIntel".to_owned(),
                user_agent: "Mozilla/5.0 (Macintosh; Intel Mac OS X 10_15_7)".to_owned(),
                max_touch_points: 0,
            };
            view
        }

        fn click(&self, what: impl Into<String>) {
            self.clicks.borrow_mut().push(what.into());
        }
    }

    impl KeysView for FakeKeysView {
        fn navigator(&self) -> Navigator {
            self.navigator.borrow().clone()
        }

        fn modal_open(&self) -> bool {
            self.modal_open.get()
        }

        fn submit_button(&self) -> ButtonState {
            self.button.get()
        }

        fn click_submit(&self) {
            self.click("submit");
            let hook = self.on_submit_click.borrow().clone();
            if let Some(hook) = hook {
                hook();
            }
        }

        fn click_settings(&self) {
            self.click("settings");
        }

        fn click_upload(&self) {
            self.click("upload");
        }

        fn tabs(&self) -> Vec<bool> {
            self.tabs.borrow().clone()
        }

        fn click_tab(&self, index: usize) {
            self.click(format!("tab {index}"));
        }

        fn show_hints(&self, hints: &[ShortcutHint]) {
            *self.hints.borrow_mut() = hints.to_vec();
        }

        fn mode_select_value(&self) -> String {
            self.select.borrow().clone()
        }

        fn set_mode_select(&self, value: &str) {
            *self.select.borrow_mut() = value.to_owned();
        }
    }
}

#[cfg(test)]
mod tests {
    use std::cell::Cell;

    use super::doubles::{FakeKey, FakeKeysView};
    use super::*;
    use crate::seams::doubles::{
        FakeImageViewer, RecordingCodeInsert, RecordingNotifier, RecordingShortcutHelp,
        RecordingThemeControl,
    };
    use crate::state::{ImageItem, TaskId};
    use crate::submit::doubles::{Page, in_owner};

    struct Keys {
        page: Page,
        view: Rc<FakeKeysView>,
        keys: Rc<ShortcutsUi>,
        theme: Rc<RecordingThemeControl>,
        help: Rc<RecordingShortcutHelp>,
        viewer: Rc<FakeImageViewer>,
        code: Rc<RecordingCodeInsert>,
        notify: Rc<RecordingNotifier>,
    }

    fn keys_on(view: FakeKeysView) -> Keys {
        let page = Page::new();
        let view = Rc::new(view);
        let theme = Rc::new(RecordingThemeControl::default());
        let help = Rc::new(RecordingShortcutHelp::default());
        let viewer = Rc::new(FakeImageViewer::default());
        let code = Rc::new(RecordingCodeInsert::default());
        let notify = Rc::new(RecordingNotifier::default());
        page.ctx.update_seams(|seams| {
            seams.theme = theme.clone();
            seams.help = help.clone();
            seams.viewer = viewer.clone();
            seams.code_insert = code.clone();
            seams.notifier = notify.clone();
        });
        let keys = ShortcutsUi::new(page.ctx, view.clone(), page.submit());
        Keys {
            page,
            view,
            keys,
            theme,
            help,
            viewer,
            code,
            notify,
        }
    }

    fn keys() -> Keys {
        keys_on(FakeKeysView::default())
    }

    fn key(name: &str) -> KeyEvent {
        KeyEvent {
            key: name.to_owned(),
            ..KeyEvent::default()
        }
    }

    fn ctrl(name: &str) -> KeyEvent {
        KeyEvent {
            ctrl: true,
            ..key(name)
        }
    }

    fn meta(name: &str) -> KeyEvent {
        KeyEvent {
            meta: true,
            ..key(name)
        }
    }

    fn field(tag: &str) -> Target {
        Target {
            tag_name: Some(tag.to_owned()),
            is_content_editable: false,
        }
    }

    fn body() -> Target {
        field("BODY")
    }

    /// Both document listeners, in the order of the old files.
    fn press(keys: &Keys, event: &KeyEvent, target: &Target) -> FakeKey {
        let handle = FakeKey::default();
        keys.keys.registry_key(event, Some(target), &handle);
        keys.keys.page_key(event, Some(target), &handle);
        handle
    }

    fn clicks(keys: &Keys) -> Vec<String> {
        keys.view.clicks.borrow().clone()
    }

    #[test]
    fn the_registry_holds_the_default_keys_in_the_order_of_the_old_page() {
        in_owner(|| {
            assert_eq!(
                keys().keys.ids(),
                [
                    "escape",
                    "ctrl+enter",
                    "ctrl+/",
                    "ctrl+,",
                    "t",
                    "]",
                    "[",
                    "alt+]",
                    "alt+[",
                    "ctrl+alt+]",
                    "ctrl+alt+[",
                ]
            );
            let mac = keys_on(FakeKeysView::on_mac());
            assert_eq!(mac.keys.ids()[1..4], ["meta+enter", "meta+/", "meta+,"]);
        });
    }

    #[test]
    fn the_send_key_clicks_the_button_and_the_second_listener_finds_it_busy() {
        in_owner(|| {
            let keys = keys();
            keys.page.answer.text.replace(Some("answer".to_owned()));
            keys.page
                .handles
                .http
                .answer("/api/submit", 200, r#"{"message":"ok"}"#);
            keys.page.handles.http.hold("/api/submit");
            let submit = keys.page.submit();
            let hook = Rc::clone(&submit);
            *keys.view.on_submit_click.borrow_mut() = Some(Rc::new(move || hook.press()));
            let keys_ui = ShortcutsUi::new(keys.page.ctx, keys.view.clone(), Rc::clone(&submit));

            let event = ctrl("Enter");
            let handle = FakeKey::default();
            keys_ui.registry_key(&event, Some(&field("TEXTAREA")), &handle);
            keys_ui.page_key(&event, Some(&field("TEXTAREA")), &handle);
            keys.page.handles.settle();

            assert_eq!(clicks(&keys), ["submit"]);
            assert_eq!(keys.page.handles.http.count("/api/submit"), 1);
            assert_eq!(
                *handle.calls.borrow(),
                ["prevent_default", "prevent_default"],
                "both listeners take the key"
            );
        });
    }

    #[test]
    fn the_other_platform_key_does_not_send() {
        in_owner(|| {
            let linux = keys();
            let handle = press(&linux, &meta("Enter"), &field("TEXTAREA"));
            assert!(clicks(&linux).is_empty());
            assert!(!handle.prevented());

            let mac = keys_on(FakeKeysView::on_mac());
            let handle = press(&mac, &ctrl("Enter"), &field("TEXTAREA"));
            assert!(clicks(&mac).is_empty());
            assert!(!handle.prevented());
            press(&mac, &meta("Enter"), &field("TEXTAREA"));
            assert_eq!(clicks(&mac), ["submit"]);
        });
    }

    #[test]
    fn a_held_send_key_is_taken_but_sends_nothing() {
        in_owner(|| {
            let keys = keys();
            let held = KeyEvent {
                repeat: true,
                ..ctrl("Enter")
            };
            let handle = FakeKey::default();
            keys.keys.registry_key(&held, Some(&body()), &handle);
            keys.keys.page_key(&held, Some(&body()), &handle);
            assert!(handle.prevented());
            assert!(clicks(&keys).is_empty());
            assert!(keys.page.handles.http.requests().is_empty());
        });
    }

    #[test]
    fn the_send_key_does_nothing_behind_a_dialog_or_with_a_disabled_button() {
        in_owner(|| {
            let keys = keys();
            keys.view.modal_open.set(true);
            press(&keys, &ctrl("Enter"), &body());
            assert!(clicks(&keys).is_empty());
            keys.view.modal_open.set(false);
            keys.view.button.set(ButtonState::Disabled);
            keys.keys
                .registry_key(&ctrl("Enter"), Some(&body()), &FakeKey::default());
            assert!(clicks(&keys).is_empty());
            keys.view.button.set(ButtonState::Missing);
            keys.keys
                .registry_key(&ctrl("Enter"), Some(&body()), &FakeKey::default());
            assert!(clicks(&keys).is_empty());
        });
    }

    // `test_the_registered_shortcut_does_not_click_submit_behind_a_dialog` of
    // `test_enter_shortcut_stays_out_of_dialogs_r1033.py` (slice `gap-page-a`). The registered key
    // clicks Submit once with no dialog open. Behind a dialog it clicks nothing, in a field or
    // out of one, and the browser's own action is still kept away. When the dialog is gone it
    // clicks again.
    #[test]
    fn the_registered_send_key_clicks_once_a_dialog_is_gone_and_is_taken_behind_one() {
        in_owner(|| {
            let keys = keys();
            let area = field("TEXTAREA");
            keys.keys
                .registry_key(&ctrl("Enter"), Some(&area), &FakeKey::default());
            let after_closed = clicks(&keys).len();
            keys.view.modal_open.set(true);
            let in_field = FakeKey::default();
            keys.keys
                .registry_key(&ctrl("Enter"), Some(&field("INPUT")), &in_field);
            keys.keys
                .registry_key(&ctrl("Enter"), Some(&area), &FakeKey::default());
            let after_open = clicks(&keys).len();
            keys.view.modal_open.set(false);
            keys.keys
                .registry_key(&ctrl("Enter"), Some(&area), &FakeKey::default());
            assert_eq!((after_closed, after_open, clicks(&keys).len()), (1, 1, 2));
            assert!(in_field.prevented(), "taken in a field behind a dialog");
        });
    }

    #[test]
    fn t_toggles_the_theme_outside_fields_only() {
        in_owner(|| {
            let keys = keys();
            let handle = press(&keys, &key("t"), &body());
            assert_eq!(keys.theme.toggles.get(), 1);
            assert!(handle.prevented());
            for tag in ["INPUT", "TEXTAREA", "SELECT", "input"] {
                let handle = press(&keys, &key("t"), &field(tag));
                assert!(!handle.prevented(), "{tag}");
            }
            let editable = Target {
                tag_name: Some("DIV".to_owned()),
                is_content_editable: true,
            };
            press(&keys, &key("t"), &editable);
            assert_eq!(keys.theme.toggles.get(), 1);
            press(
                &keys,
                &KeyEvent {
                    repeat: true,
                    ..key("t")
                },
                &body(),
            );
            assert_eq!(keys.theme.toggles.get(), 1, "a held key does not repeat");
        });
    }

    #[test]
    fn the_help_key_works_in_fields_and_the_settings_key_does_not() {
        in_owner(|| {
            let keys = keys();
            press(&keys, &ctrl("/"), &field("TEXTAREA"));
            assert_eq!(keys.help.shown.get(), 1);
            press(&keys, &ctrl(","), &field("TEXTAREA"));
            assert!(clicks(&keys).is_empty());
            let handle = press(&keys, &ctrl(","), &body());
            assert_eq!(clicks(&keys), ["settings"]);
            assert!(handle.prevented());
        });
    }

    #[test]
    fn escape_closes_the_picture_of_the_message_when_it_shows() {
        in_owner(|| {
            let keys = keys();
            press(&keys, &key("Escape"), &body());
            assert_eq!(keys.viewer.closed.get(), 0);
            keys.viewer.showing_prompt.set(true);
            press(&keys, &key("Escape"), &field("TEXTAREA"));
            assert_eq!(keys.viewer.closed.get(), 0, "the box keeps Escape");
            let handle = press(&keys, &key("Escape"), &body());
            assert_eq!(keys.viewer.closed.get(), 1);
            assert!(handle.prevented());
        });
    }

    #[test]
    fn the_bracket_keys_walk_the_task_tabs() {
        in_owner(|| {
            let keys = keys();
            *keys.view.tabs.borrow_mut() = vec![false, true, false];
            let handle = press(&keys, &key("]"), &body());
            assert_eq!(clicks(&keys), ["tab 2"]);
            assert_eq!(*handle.calls.borrow(), ["prevent_default"]);
            press(&keys, &key("["), &body());
            assert_eq!(clicks(&keys), ["tab 2", "tab 0"]);
            // The layouts that need Option or AltGr for a bracket.
            press(
                &keys,
                &KeyEvent {
                    alt: true,
                    ..key("]")
                },
                &body(),
            );
            press(
                &keys,
                &KeyEvent {
                    ctrl: true,
                    alt: true,
                    ..key("[")
                },
                &body(),
            );
            assert_eq!(clicks(&keys).len(), 4);
        });
    }

    #[test]
    fn with_no_active_tab_the_next_key_picks_the_first_and_the_previous_the_one_before_the_last() {
        in_owner(|| {
            let keys = keys();
            *keys.view.tabs.borrow_mut() = vec![false, false, false];
            press(&keys, &key("]"), &body());
            press(&keys, &key("["), &body());
            assert_eq!(clicks(&keys), ["tab 0", "tab 1"]);
        });
    }

    #[test]
    fn the_bracket_keys_leave_one_tab_a_dialog_and_fields_alone() {
        in_owner(|| {
            let keys = keys();
            *keys.view.tabs.borrow_mut() = vec![true];
            let handle = press(&keys, &key("]"), &body());
            assert!(clicks(&keys).is_empty());
            assert!(
                !handle.prevented(),
                "a single tab leaves the key to the browser"
            );

            *keys.view.tabs.borrow_mut() = vec![true, false];
            keys.view.modal_open.set(true);
            let handle = press(&keys, &key("]"), &body());
            assert!(clicks(&keys).is_empty());
            assert!(!handle.prevented());

            keys.view.modal_open.set(false);
            press(&keys, &key("]"), &field("TEXTAREA"));
            assert!(clicks(&keys).is_empty());
            press(&keys, &key("]"), &body());
            assert_eq!(clicks(&keys), ["tab 1"]);
        });
    }

    #[test]
    fn a_key_that_another_part_registers_runs_and_is_taken() {
        in_owner(|| {
            let keys = keys();
            let hits = Rc::new(Cell::new(0));
            let mark = Rc::clone(&hits);
            keys.keys
                .register("alt+x", Box::new(move || mark.set(mark.get() + 1)));
            let event = KeyEvent {
                alt: true,
                ..key("x")
            };
            let handle = press(&keys, &event, &body());
            assert_eq!(hits.get(), 1);
            assert!(handle.prevented());
            press(&keys, &event, &field("INPUT"));
            assert_eq!(hits.get(), 1, "not in a field");

            let replaced = Rc::clone(&hits);
            keys.keys.register(
                "Alt + X",
                Box::new(move || replaced.set(replaced.get() + 10)),
            );
            assert_eq!(
                keys.keys.ids().iter().filter(|id| *id == "alt+x").count(),
                1
            );
            press(&keys, &event, &body());
            assert_eq!(hits.get(), 11);
        });
    }

    #[test]
    fn an_action_may_register_another_key_while_it_runs() {
        in_owner(|| {
            let keys = keys();
            let ui = Rc::clone(&keys.keys);
            keys.keys.register(
                "alt+a",
                Box::new(move || ui.register("alt+b", Box::new(|| {}))),
            );
            let event = KeyEvent {
                alt: true,
                ..key("a")
            };
            press(&keys, &event, &body());
            assert!(keys.keys.ids().contains(&"alt+b".to_owned()));
        });
    }

    #[test]
    fn the_page_keys_do_what_app_js_does() {
        in_owner(|| {
            let keys = keys();
            let alt_c = KeyEvent {
                alt: true,
                ..key("c")
            };
            press(&keys, &alt_c, &field("TEXTAREA"));
            assert_eq!(keys.code.asked.get(), 1);

            let handle = press(&keys, &ctrl("u"), &body());
            assert_eq!(clicks(&keys), ["upload"]);
            assert!(handle.prevented());

            let all = KeyEvent {
                ctrl: true,
                shift: true,
                ..key("N")
            };
            press(&keys, &all, &body());
            assert_eq!(keys.notify.calls.all(), ["run_test"]);

            press(&keys, &ctrl("v"), &field("TEXTAREA"));
            assert_eq!(keys.code.asked.get(), 1, "the browser pastes");
        });
    }

    #[test]
    fn delete_clears_the_pictures_outside_fields_only() {
        in_owner(|| {
            let keys = keys();
            press(&keys, &key("Delete"), &body());
            assert_eq!(
                keys.page.images.cleared.get(),
                0,
                "no picture, nothing to clear"
            );
            keys.page
                .images
                .by_task
                .borrow_mut()
                .insert(TaskId::from("t1"), vec![ImageItem::default()]);
            press(&keys, &key("Delete"), &field("TEXTAREA"));
            assert_eq!(keys.page.images.cleared.get(), 0);
            keys.view.modal_open.set(true);
            press(&keys, &key("Delete"), &body());
            assert_eq!(keys.page.images.cleared.get(), 0);
            keys.view.modal_open.set(false);
            let handle = press(&keys, &key("Delete"), &body());
            assert_eq!(keys.page.images.cleared.get(), 1);
            assert!(handle.prevented());
        });
    }

    #[test]
    fn option_c_on_a_mac_is_the_key_c_and_the_page_keys_use_command() {
        in_owner(|| {
            let keys = keys_on(FakeKeysView::on_mac());
            let option_c = KeyEvent {
                alt: true,
                key: "ç".to_owned(),
                code: "KeyC".to_owned(),
                ..KeyEvent::default()
            };
            press(&keys, &option_c, &body());
            assert_eq!(keys.code.asked.get(), 1);
            press(&keys, &meta("u"), &body());
            assert_eq!(clicks(&keys), ["upload"]);
            press(&keys, &ctrl("u"), &body());
            assert_eq!(clicks(&keys), ["upload"], "control is not command");
        });
    }

    fn enter() -> KeyEvent {
        KeyEvent {
            key: "Enter".to_owned(),
            key_code: 13,
            ..KeyEvent::default()
        }
    }

    fn choose_mode(keys: &Keys, mode: &str) -> bool {
        *keys.view.select.borrow_mut() = mode.to_owned();
        keys.keys.mode_changed()
    }

    #[test]
    fn in_the_default_mode_enter_adds_a_line() {
        in_owner(|| {
            let keys = keys();
            let handle = FakeKey::default();
            keys.keys.answer_key(&enter(), &handle);
            assert!(!handle.prevented());
            assert!(clicks(&keys).is_empty());
        });
    }

    #[test]
    fn in_enter_mode_a_plain_enter_sends_once() {
        in_owner(|| {
            let keys = keys();
            assert!(choose_mode(&keys, "enter"));
            let handle = FakeKey::default();
            keys.keys.answer_key(&enter(), &handle);
            assert!(handle.prevented());
            assert_eq!(clicks(&keys), ["submit"]);

            for event in [
                KeyEvent {
                    shift: true,
                    ..enter()
                },
                KeyEvent {
                    alt: true,
                    ..enter()
                },
                KeyEvent {
                    ctrl: true,
                    ..enter()
                },
                KeyEvent {
                    meta: true,
                    ..enter()
                },
            ] {
                let handle = FakeKey::default();
                keys.keys.answer_key(&event, &handle);
                assert!(!handle.prevented(), "{event:?}");
            }
            assert_eq!(clicks(&keys), ["submit"]);
        });
    }

    #[test]
    fn an_enter_that_an_input_method_takes_never_sends() {
        in_owner(|| {
            let keys = keys();
            choose_mode(&keys, "enter");
            for event in [
                KeyEvent {
                    is_composing: true,
                    ..enter()
                },
                KeyEvent {
                    key_code: 229,
                    ..enter()
                },
            ] {
                let handle = FakeKey::default();
                keys.keys.answer_key(&event, &handle);
                assert!(!handle.prevented(), "{event:?}");
            }
            assert!(clicks(&keys).is_empty());
        });
    }

    #[test]
    fn a_held_enter_is_taken_but_sends_nothing_and_a_disabled_button_is_not_clicked() {
        in_owner(|| {
            let keys = keys();
            choose_mode(&keys, "enter");
            let held = KeyEvent {
                repeat: true,
                ..enter()
            };
            let handle = FakeKey::default();
            keys.keys.answer_key(&held, &handle);
            assert!(handle.prevented());
            assert!(clicks(&keys).is_empty());

            keys.view.button.set(ButtonState::Disabled);
            let handle = FakeKey::default();
            keys.keys.answer_key(&enter(), &handle);
            assert!(handle.prevented());
            assert!(clicks(&keys).is_empty());
        });
    }

    #[test]
    fn the_mode_is_read_at_each_key_so_another_tab_can_change_it() {
        in_owner(|| {
            let keys = keys();
            keys.page.handles.local.set(
                "aiia.submitMode.v1",
                r#"{"schema_version":1,"mode":"enter","saved_at":1}"#,
            );
            keys.keys.answer_key(&enter(), &FakeKey::default());
            assert_eq!(clicks(&keys), ["submit"]);
            keys.page.handles.local.set("aiia.submitMode.v1", "garbage");
            keys.keys.answer_key(&enter(), &FakeKey::default());
            assert_eq!(
                clicks(&keys).len(),
                1,
                "a stored text that is no mode is the default"
            );
        });
    }

    #[test]
    fn a_chosen_mode_is_stored_as_the_old_page_stores_it() {
        in_owner(|| {
            let keys = keys();
            keys.page.handles.clock.advance(5.0);
            assert!(choose_mode(&keys, "enter"));
            assert_eq!(
                keys.page.handles.local.get("aiia.submitMode.v1").as_deref(),
                Some(r#"{"schema_version":1,"mode":"enter","saved_at":1700000000005}"#)
            );
            assert!(
                !choose_mode(&keys, "nonsense"),
                "a value that is no mode changes nothing"
            );
            assert!(
                keys.page
                    .handles
                    .local
                    .get("aiia.submitMode.v1")
                    .is_some_and(|text| text.contains("\"enter\""))
            );
        });
    }

    #[test]
    fn the_select_shows_the_stored_mode_and_the_hints_name_the_platform() {
        in_owner(|| {
            let keys = keys();
            keys.page.handles.local.set(
                "aiia.submitMode.v1",
                r#"{"schema_version":1,"mode":"enter","saved_at":1}"#,
            );
            keys.keys.show_initial_state();
            assert_eq!(*keys.view.select.borrow(), "enter");
            let hints: Vec<(&str, String)> = keys
                .view
                .hints
                .borrow()
                .iter()
                .map(|hint| (hint.element_id, hint.text.clone()))
                .collect();
            assert_eq!(
                hints,
                [
                    ("shortcut-submit", "Ctrl+Enter".to_owned()),
                    ("shortcut-code", "Alt+C".to_owned()),
                    ("shortcut-paste", "Ctrl+V".to_owned()),
                    ("shortcut-upload", "Ctrl+U".to_owned()),
                    ("shortcut-delete", "Delete".to_owned()),
                ]
            );

            let mac = keys_on(FakeKeysView::on_mac());
            mac.keys.show_initial_state();
            assert_eq!(mac.view.hints.borrow()[0].text, "Cmd+Enter");
            assert_eq!(mac.view.hints.borrow()[1].text, "Option+C");
            assert_eq!(*mac.view.select.borrow(), "ctrl_enter");
        });
    }

    #[test]
    fn a_phone_keeps_the_hints_of_the_page() {
        in_owner(|| {
            let view = FakeKeysView::default();
            view.navigator.borrow_mut().user_agent =
                "Mozilla/5.0 (iPhone; CPU iPhone OS 17_0 like Mac OS X)".to_owned();
            let keys = keys_on(view);
            keys.keys.show_initial_state();
            assert!(keys.view.hints.borrow().is_empty());
            assert_eq!(*keys.view.select.borrow(), "ctrl_enter");
        });
    }

    #[test]
    fn a_storage_that_refuses_keeps_the_default_mode() {
        in_owner(|| {
            let keys = keys();
            keys.page.handles.local.set_full(true);
            assert!(!choose_mode(&keys, "enter"));
            keys.keys.answer_key(&enter(), &FakeKey::default());
            assert!(clicks(&keys).is_empty());
        });
    }
}

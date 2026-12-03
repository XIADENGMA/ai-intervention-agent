//! A page of the settings dialog that runs on the host, for the tests of the manager.
//!
//! It keeps what the manager writes (values, texts, flags, attributes, the rows of the two lists)
//! and answers what it reads. A test builds the page it wants: [`FakePage::with_dialog`] has every
//! element of the dialog, and [`FakePage::new`] has none, which is the page that the manager must
//! survive without a crash. Events come the way the browser sends them. A test calls
//! [`FakePage::click`] or [`FakePage::edit`], and the fake looks up the listeners in
//! [`BINDINGS`], so a test also proves which element is wired to which handler.

use std::cell::{Cell, RefCell};
use std::collections::{BTreeMap, BTreeSet};
use std::rc::Rc;

use aiia_ui_core::jscompat;
use aiia_ui_core::settings_rules::bark::{ARCHIVE_MODES, LEVELS};
use aiia_ui_core::settings_rules::dialog::Focusable;
use aiia_ui_core::settings_rules::{BARK_OPTIONS, Focus, PromptKind, RowAction};
use aiia_ui_web::dom::TrustedHtml;

use super::page::{
    BINDINGS, BoxField, Event, FieldTexts, Handler, KeyInfo, On, RowSync, RowTarget, RowValue,
    SettingsPage, Target, Where,
};
use crate::seams::{LocalFuture, PickedFile};

/// Every element that the manager reads or writes, by id, except the boxes of the Bark options.
/// Their ids come from `BARK_OPTIONS`, so that this list cannot drift from the rules. The fake
/// page of a test that wants the whole dialog starts from both.
pub const DIALOG_IDS: &[&str] = &[
    "settings-panel",
    "settings-btn",
    "settings-close-btn",
    "notification-enabled",
    "web-notification-enabled",
    "auto-request-permission",
    "sound-notification-enabled",
    "sound-mute",
    "sound-volume",
    "mobile-vibrate",
    "language-select",
    "bark-notification-enabled",
    "bark-settings-fields",
    "bark-url",
    "bark-device-key",
    "bark-device-key-toggle",
    "bark-icon",
    "bark-action",
    "bark-link-fields",
    "bark-url-template",
    "bark-volume-item",
    "bark-base-url-status-item",
    "bark-base-url-status-message",
    "bark-base-url-status-suggestion",
    "bark-base-url-copy-btn",
    "bark-base-url-recheck-btn",
    "test-notification-btn",
    "test-bark-notification-btn",
    "reset-settings-btn",
    "reset-feedback-config-btn",
    "open-config-file-btn",
    "open-config-file-status",
    "config-file-path",
    "custom-sound-input",
    "custom-sound-test",
    "custom-sound-clear",
    "custom-sound-status",
    "browser-support-status",
    "notification-permission-status",
    "audio-status",
    "notification-secure-context-status",
    "feedback-countdown",
    "feedback-resubmit-prompt",
    "feedback-prompt-suffix",
    "feedback-resubmit-mode",
    "resubmit-followups-list",
    "resubmit-followups-empty",
    "resubmit-followups-add",
    "resubmit-followups-count",
    "resubmit-followups-badge",
    "suffix-presets-list",
    "suffix-presets-empty",
    "suffix-presets-add",
    "suffix-presets-count",
    "suffix-presets-badge",
];

/// One element of the fake page.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct Element {
    pub value: String,
    pub checked: bool,
    pub text: String,
    pub html: String,
    pub hidden: bool,
    pub disabled: bool,
    pub attrs: BTreeMap<String, String>,
    pub classes: BTreeSet<String>,
    /// The values of the options, for a select.
    pub options: Vec<String>,
    /// The text of the first `span` inside, for the elements that have one.
    pub span: Option<String>,
}

/// A row of a list: what its boxes hold, and the last texts that were written to it.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct FakeRow {
    pub boxes: Vec<String>,
    pub sync: Option<RowSync>,
}

#[derive(Debug, Default)]
struct List {
    present: bool,
    rows: Vec<FakeRow>,
    fields: Option<FieldTexts>,
    focus: Vec<Focus>,
}

/// The ring of controls that Tab walks, with the id of each.
#[derive(Debug, Default)]
struct Ring {
    controls: Vec<(String, Focusable)>,
}

struct State {
    elements: BTreeMap<String, Element>,
    /// `document.querySelector(selector)` finds an element for these, and this is its text.
    first_matches: BTreeMap<String, String>,
    followups: List,
    presets: List,
    panel_open: bool,
    container_open: bool,
    inert: bool,
    keys_on: bool,
    /// The id of the element that has the focus.
    active: Option<String>,
    previous_focus: Option<String>,
    first_control: Option<String>,
    ring: Ring,
    secure: Option<bool>,
    origin: String,
    confirm_answer: bool,
    config_lang: Option<String>,
    copy_ok: bool,
    log: Vec<String>,
    warnings: Vec<String>,
    errors: Vec<String>,
    confirms: Vec<String>,
    copied: Vec<String>,
}

/// The page of the host tests.
pub struct FakePage {
    state: RefCell<State>,
    handler: RefCell<Option<Handler>>,
    wired: Cell<u32>,
}

impl FakePage {
    /// A page with no element in it.
    pub fn new() -> Rc<Self> {
        Rc::new(Self {
            state: RefCell::new(State {
                elements: BTreeMap::new(),
                first_matches: BTreeMap::new(),
                followups: List::default(),
                presets: List::default(),
                panel_open: false,
                container_open: false,
                inert: false,
                keys_on: false,
                active: None,
                previous_focus: None,
                first_control: Some("settings-close-btn".to_owned()),
                ring: Ring::default(),
                secure: Some(true),
                origin: "https://example.test".to_owned(),
                confirm_answer: true,
                config_lang: None,
                copy_ok: true,
                log: Vec::new(),
                warnings: Vec::new(),
                errors: Vec::new(),
                confirms: Vec::new(),
                copied: Vec::new(),
            }),
            handler: RefCell::new(None),
            wired: Cell::new(0),
        })
    }

    /// A page with every element of the dialog, the two lists and the volume label.
    pub fn with_dialog() -> Rc<Self> {
        let page = Self::new();
        for id in DIALOG_IDS {
            page.add(id);
        }
        for option in &BARK_OPTIONS {
            page.add(option.id);
        }
        page.state.borrow_mut().followups.present = true;
        page.state.borrow_mut().presets.present = true;
        page.add_first_match(".volume-value");
        page.set_options("language-select", &["auto", "en", "zh-CN"]);
        page.set_options("feedback-resubmit-mode", &["escalate", "rotate"]);
        page.set_options("bark-level", &LEVELS);
        page.set_options("bark-is-archive", &ARCHIVE_MODES);
        page.add_span("bark-base-url-copy-btn");
        page.set_attr("bark-device-key", "type", Some("password"));
        page
    }

    // --- building the page

    pub fn add(&self, id: &str) -> &Self {
        self.state
            .borrow_mut()
            .elements
            .entry(id.to_owned())
            .or_default();
        self
    }

    pub fn remove(&self, id: &str) -> &Self {
        self.state.borrow_mut().elements.remove(id);
        self
    }

    /// A selector that `querySelector` finds, with its text.
    pub fn add_first_match(&self, selector: &str) -> &Self {
        self.state
            .borrow_mut()
            .first_matches
            .insert(selector.to_owned(), String::new());
        self
    }

    pub fn add_span(&self, id: &str) -> &Self {
        if let Some(element) = self.state.borrow_mut().elements.get_mut(id) {
            element.span = Some(String::new());
        }
        self
    }

    pub fn set_options(&self, id: &str, options: &[&str]) -> &Self {
        if let Some(element) = self.state.borrow_mut().elements.get_mut(id) {
            element.options = options.iter().map(|option| (*option).to_owned()).collect();
        }
        self
    }

    pub fn set_secure(&self, secure: Option<bool>) -> &Self {
        self.state.borrow_mut().secure = secure;
        self
    }

    pub fn set_origin(&self, origin: &str) -> &Self {
        self.state.borrow_mut().origin = origin.to_owned();
        self
    }

    pub fn set_confirm(&self, answer: bool) -> &Self {
        self.state.borrow_mut().confirm_answer = answer;
        self
    }

    pub fn set_copy_ok(&self, ok: bool) -> &Self {
        self.state.borrow_mut().copy_ok = ok;
        self
    }

    pub fn set_first_control(&self, id: Option<&str>) -> &Self {
        self.state.borrow_mut().first_control = id.map(str::to_owned);
        self
    }

    /// The controls that Tab may stop on, in order.
    pub fn set_ring(&self, controls: &[(&str, Focusable)]) -> &Self {
        self.state.borrow_mut().ring.controls = controls
            .iter()
            .map(|(id, flags)| ((*id).to_owned(), *flags))
            .collect();
        self
    }

    /// The element has the focus now.
    pub fn focus_on(&self, id: Option<&str>) -> &Self {
        self.state.borrow_mut().active = id.map(str::to_owned);
        self
    }

    /// Take a list out of the page, or put it back.
    pub fn set_list_present(&self, kind: PromptKind, present: bool) -> &Self {
        self.list_mut(kind, |list| list.present = present);
        self
    }

    // --- what the manager did

    /// The calls that matter in order: the panel, the keys, the focus, the rows.
    pub fn log(&self) -> Vec<String> {
        self.state.borrow().log.clone()
    }

    pub fn warnings(&self) -> Vec<String> {
        self.state.borrow().warnings.clone()
    }

    /// The lines that went to `console.error`.
    pub fn errors(&self) -> Vec<String> {
        self.state.borrow().errors.clone()
    }

    pub fn confirms(&self) -> Vec<String> {
        self.state.borrow().confirms.clone()
    }

    pub fn copied(&self) -> Vec<String> {
        self.state.borrow().copied.clone()
    }

    pub fn element(&self, id: &str) -> Option<Element> {
        self.state.borrow().elements.get(id).cloned()
    }

    pub fn value_of(&self, id: &str) -> String {
        self.element(id)
            .map(|element| element.value)
            .unwrap_or_default()
    }

    pub fn checked_of(&self, id: &str) -> bool {
        self.element(id).is_some_and(|element| element.checked)
    }

    pub fn text_of(&self, id: &str) -> String {
        self.element(id)
            .map(|element| element.text)
            .unwrap_or_default()
    }

    pub fn html_of(&self, id: &str) -> String {
        self.element(id)
            .map(|element| element.html)
            .unwrap_or_default()
    }

    pub fn hidden_of(&self, id: &str) -> bool {
        self.element(id).is_some_and(|element| element.hidden)
    }

    pub fn disabled_of(&self, id: &str) -> bool {
        self.element(id).is_some_and(|element| element.disabled)
    }

    pub fn attr_of(&self, id: &str, name: &str) -> Option<String> {
        self.element(id)
            .and_then(|element| element.attrs.get(name).cloned())
    }

    pub fn has_class(&self, id: &str, class: &str) -> bool {
        self.element(id)
            .is_some_and(|element| element.classes.contains(class))
    }

    pub fn span_of(&self, id: &str) -> Option<String> {
        self.element(id).and_then(|element| element.span)
    }

    pub fn first_match_text(&self, selector: &str) -> Option<String> {
        self.state.borrow().first_matches.get(selector).cloned()
    }

    pub fn panel_open(&self) -> bool {
        self.state.borrow().panel_open
    }

    pub fn container_open(&self) -> bool {
        self.state.borrow().container_open
    }

    pub fn inert(&self) -> bool {
        self.state.borrow().inert
    }

    pub fn keys_on(&self) -> bool {
        self.state.borrow().keys_on
    }

    pub fn active(&self) -> Option<String> {
        self.state.borrow().active.clone()
    }

    /// How many times `wire` ran.
    pub fn wired(&self) -> u32 {
        self.wired.get()
    }

    pub fn rows_of(&self, kind: PromptKind) -> Vec<Vec<String>> {
        self.list(kind, |list| {
            list.rows.iter().map(|row| row.boxes.clone()).collect()
        })
    }

    pub fn sync_of(&self, kind: PromptKind, index: usize) -> Option<RowSync> {
        self.list(kind, |list| {
            list.rows.get(index).and_then(|row| row.sync.clone())
        })
    }

    pub fn fields_of(&self, kind: PromptKind) -> Option<FieldTexts> {
        self.list(kind, |list| list.fields.clone())
    }

    pub fn focus_log(&self, kind: PromptKind) -> Vec<Focus> {
        self.list(kind, |list| list.focus.clone())
    }

    // --- events, the way the browser sends them

    fn handler(&self) -> Option<Handler> {
        self.handler.borrow().clone()
    }

    /// Deliver an event of `on` that came from `target` to the element `at`, then up to the
    /// listeners of the document, as the browser does for an event that bubbles.
    fn dispatch(&self, at: &str, on: On, target: &Target) {
        let Some(handler) = self.handler() else {
            return;
        };
        let mut stopped = false;
        for binding in BINDINGS {
            if binding.on == on && matches!(binding.at, Where::Element(id) if id == at) {
                if let Some(event) = (binding.build)(target) {
                    handler(event);
                }
                stopped |= binding.stop;
            }
        }
        if stopped {
            return;
        }
        for binding in BINDINGS {
            if binding.on == on
                && binding.at == Where::Document
                && let Some(event) = (binding.build)(target)
            {
                handler(event);
            }
        }
    }

    fn target_of(&self, id: &str) -> Target {
        let element = self.element(id).unwrap_or_default();
        Target {
            id: id.to_owned(),
            checked: element.checked,
            value: element.value,
            file: None,
            row: None,
        }
    }

    /// A click on the element.
    pub fn click(&self, id: &str) {
        self.dispatch(id, On::Click, &self.target_of(id));
    }

    /// A click on something inside the element `at`, which has the id `inner`.
    pub fn click_inside(&self, at: &str, inner: &str) {
        self.dispatch(at, On::Click, &self.target_of(inner));
    }

    /// The person set a value and left the box: `change`.
    pub fn edit(&self, id: &str, value: &str) {
        self.set_value(id, value);
        self.dispatch(id, On::Change, &self.target_of(id));
    }

    /// The person typed: `input`, without a `change`.
    pub fn type_into(&self, id: &str, value: &str) {
        self.set_value(id, value);
        self.dispatch(id, On::Input, &self.target_of(id));
    }

    /// The person ticked or cleared a box.
    pub fn toggle(&self, id: &str, checked: bool) {
        self.set_checked(id, checked);
        self.dispatch(id, On::Change, &self.target_of(id));
    }

    /// The person chose a file, or cleared the file box.
    pub fn pick_file(&self, id: &str, file: Option<PickedFile>) {
        let mut target = self.target_of(id);
        target.file = file;
        self.dispatch(id, On::Change, &target);
    }

    /// `aiia:langchange`, which goes to the window.
    pub fn lang_changed(&self) {
        self.fire_window(On::LangChange);
    }

    /// `notification-permission-changed`.
    pub fn permission_changed(&self) {
        self.fire_window(On::PermissionChanged);
    }

    fn fire_window(&self, on: On) {
        let Some(handler) = self.handler() else {
            return;
        };
        for binding in BINDINGS {
            if binding.on == on
                && binding.at == Where::Window
                && let Some(event) = (binding.build)(&Target::default())
            {
                handler(event);
            }
        }
    }

    /// A key on the document. The answer is whether the page cancelled it.
    pub fn press(&self, key: &KeyInfo) -> bool {
        if !self.state.borrow().keys_on {
            return false;
        }
        match self.handler() {
            Some(handler) => handler(Event::Key(key.clone())),
            None => false,
        }
    }

    pub fn press_key(&self, key: &str) -> bool {
        self.press(&KeyInfo {
            key: key.to_owned(),
            is_composing: false,
            key_code: 0,
            shift: false,
        })
    }

    fn list_id(kind: PromptKind) -> &'static str {
        kind.ids().list
    }

    fn row_target(index: usize, field: Option<BoxField>, action: Option<RowAction>) -> Target {
        Target {
            row: Some(RowTarget {
                index,
                field,
                action,
            }),
            ..Target::default()
        }
    }

    /// A press of a button of a row.
    pub fn press_row(&self, kind: PromptKind, index: usize, action: RowAction) {
        let target = Self::row_target(index, None, Some(action));
        self.dispatch(Self::list_id(kind), On::Click, &target);
    }

    /// The person typed in a box of a row.
    pub fn type_row(&self, kind: PromptKind, index: usize, field: BoxField, text: &str) {
        self.set_row_box(kind, index, field, text);
        let mut target = Self::row_target(index, Some(field), None);
        target.value = text.to_owned();
        self.dispatch(Self::list_id(kind), On::Input, &target);
    }

    /// The person left a box of a row, which now holds `text`.
    pub fn leave_row(&self, kind: PromptKind, index: usize, field: BoxField, text: &str) {
        self.set_row_box(kind, index, field, text);
        let mut target = Self::row_target(index, Some(field), None);
        target.value = text.to_owned();
        self.dispatch(Self::list_id(kind), On::Change, &target);
    }

    // --- internals

    fn list<R>(&self, kind: PromptKind, read: impl FnOnce(&List) -> R) -> R {
        let state = self.state.borrow();
        match kind {
            PromptKind::Followups => read(&state.followups),
            PromptKind::Presets => read(&state.presets),
        }
    }

    fn list_mut<R>(&self, kind: PromptKind, write: impl FnOnce(&mut List) -> R) -> R {
        let mut state = self.state.borrow_mut();
        match kind {
            PromptKind::Followups => write(&mut state.followups),
            PromptKind::Presets => write(&mut state.presets),
        }
    }

    fn change_element(&self, id: &str, change: impl FnOnce(&mut Element)) {
        if let Some(element) = self.state.borrow_mut().elements.get_mut(id) {
            change(element);
        }
    }

    fn note(&self, line: impl Into<String>) {
        self.state.borrow_mut().log.push(line.into());
    }
}

fn box_index(kind: PromptKind, field: BoxField) -> usize {
    match (kind, field) {
        (PromptKind::Followups, _) => 0,
        (PromptKind::Presets, BoxField::Phase) => 0,
        (PromptKind::Presets, BoxField::Label) => 1,
        (PromptKind::Presets, _) => 2,
    }
}

fn row_of(value: &RowValue) -> FakeRow {
    let boxes = match value {
        RowValue::Sentence(text) => vec![text.clone()],
        RowValue::Preset {
            phase,
            label,
            suffix,
        } => vec![phase.clone(), label.clone(), suffix.clone()],
    };
    FakeRow { boxes, sync: None }
}

impl SettingsPage for FakePage {
    fn wire(&self, handler: Handler) {
        self.wired.set(self.wired.get() + 1);
        *self.handler.borrow_mut() = Some(handler);
    }

    fn listen_keys(&self, on: bool) {
        self.state.borrow_mut().keys_on = on;
        self.note(format!("listen_keys({on})"));
    }

    fn has(&self, id: &str) -> bool {
        self.state.borrow().elements.contains_key(id)
    }

    fn set_checked(&self, id: &str, on: bool) {
        self.change_element(id, |element| element.checked = on);
    }

    fn set_value(&self, id: &str, value: &str) {
        self.change_element(id, |element| {
            // A select that has no such option shows nothing, which reads as the empty text.
            element.value =
                if element.options.is_empty() || element.options.iter().any(|o| o == value) {
                    value.to_owned()
                } else {
                    String::new()
                };
        });
    }

    fn value(&self, id: &str) -> Option<String> {
        self.element(id).map(|element| element.value)
    }

    fn set_text(&self, id: &str, text: &str) {
        self.change_element(id, |element| element.text = text.to_owned());
    }

    fn set_text_of_first(&self, selector: &str, text: &str) {
        if let Some(found) = self.state.borrow_mut().first_matches.get_mut(selector) {
            *found = text.to_owned();
        }
    }

    fn set_html(&self, id: &str, html: &TrustedHtml) {
        self.change_element(id, |element| element.html = html.as_str().to_owned());
    }

    fn set_hidden(&self, id: &str, hidden: bool) {
        self.change_element(id, |element| element.hidden = hidden);
    }

    fn set_disabled(&self, id: &str, disabled: bool) {
        self.change_element(id, |element| element.disabled = disabled);
    }

    fn is_disabled(&self, id: &str) -> Option<bool> {
        self.element(id).map(|element| element.disabled)
    }

    fn set_attr(&self, id: &str, name: &str, value: Option<&str>) {
        self.change_element(id, |element| match value {
            Some(value) => {
                element.attrs.insert(name.to_owned(), value.to_owned());
            }
            None => {
                element.attrs.remove(name);
            }
        });
    }

    fn attr(&self, id: &str, name: &str) -> Option<String> {
        self.element(id)
            .and_then(|element| element.attrs.get(name).cloned())
    }

    fn set_class(&self, id: &str, class: &str, on: bool) {
        self.change_element(id, |element| {
            if on {
                element.classes.insert(class.to_owned());
            } else {
                element.classes.remove(class);
            }
        });
    }

    fn set_span_text(&self, id: &str, text: &str) -> bool {
        let mut state = self.state.borrow_mut();
        match state
            .elements
            .get_mut(id)
            .and_then(|element| element.span.as_mut())
        {
            Some(span) => {
                *span = text.to_owned();
                true
            }
            None => false,
        }
    }

    fn options(&self, id: &str) -> Vec<String> {
        self.element(id)
            .map(|element| element.options)
            .unwrap_or_default()
    }

    fn show_panel(&self) -> bool {
        if !self.has("settings-panel") {
            return false;
        }
        let mut state = self.state.borrow_mut();
        state.container_open = true;
        state.inert = true;
        state.panel_open = true;
        state.log.push("show_panel".to_owned());
        true
    }

    fn hide_panel(&self) {
        let mut state = self.state.borrow_mut();
        state.container_open = false;
        state.inert = false;
        state.panel_open = false;
        state.log.push("hide_panel".to_owned());
    }

    fn remember_focus(&self) {
        let mut state = self.state.borrow_mut();
        state.previous_focus = state.active.clone();
        state.log.push("remember_focus".to_owned());
    }

    fn restore_focus(&self) {
        let previous = self.state.borrow_mut().previous_focus.take();
        if let Some(id) = previous
            && self.has(&id)
        {
            let mut state = self.state.borrow_mut();
            state.active = Some(id.clone());
            state.log.push(format!("restore_focus({id})"));
            return;
        }
        if self.has("settings-btn") {
            let mut state = self.state.borrow_mut();
            state.active = Some("settings-btn".to_owned());
            state.log.push("restore_focus(settings-btn)".to_owned());
        } else {
            self.note("restore_focus(none)");
        }
    }

    fn find_first_control(&self) -> bool {
        self.state.borrow().first_control.is_some()
    }

    fn focus_first_control(&self) -> bool {
        let (open, first) = {
            let state = self.state.borrow();
            (state.panel_open, state.first_control.clone())
        };
        match first {
            Some(id) if open && self.has(&id) => {
                let mut state = self.state.borrow_mut();
                state.active = Some(id.clone());
                state.log.push(format!("focus_first({id})"));
                true
            }
            _ => {
                self.note("focus_first(skipped)");
                false
            }
        }
    }

    fn tab_ring(&self) -> (Vec<Focusable>, Option<usize>) {
        let state = self.state.borrow();
        let ring: Vec<Focusable> = state
            .ring
            .controls
            .iter()
            .map(|(_, flags)| *flags)
            .collect();
        let active = state
            .active
            .as_ref()
            .and_then(|active| state.ring.controls.iter().position(|(id, _)| id == active));
        (ring, active)
    }

    fn focus_ring_end(&self, first: bool) {
        let mut state = self.state.borrow_mut();
        let counted: Vec<String> = state
            .ring
            .controls
            .iter()
            .filter(|(_, flags)| flags.rendered && !flags.aria_hidden)
            .map(|(id, _)| id.clone())
            .collect();
        let chosen = if first {
            counted.first()
        } else {
            counted.last()
        }
        .cloned();
        if let Some(id) = chosen {
            state.log.push(format!("focus_ring_end({id})"));
            state.active = Some(id);
        }
    }

    fn secure_context(&self) -> Option<bool> {
        self.state.borrow().secure
    }

    fn origin(&self) -> String {
        self.state.borrow().origin.clone()
    }

    fn confirm(&self, message: &str) -> bool {
        let mut state = self.state.borrow_mut();
        state.confirms.push(message.to_owned());
        state.confirm_answer
    }

    fn config_lang(&self) -> Option<String> {
        self.state.borrow().config_lang.clone()
    }

    fn set_config_lang(&self, lang: &str) {
        self.state.borrow_mut().config_lang = Some(lang.to_owned());
    }

    fn copy_text(&self, text: &str) -> LocalFuture<bool> {
        let ok = {
            let mut state = self.state.borrow_mut();
            state.copied.push(text.to_owned());
            state.copy_ok
        };
        Box::pin(std::future::ready(ok))
    }

    fn json_error(&self, text: &str) -> Option<String> {
        jscompat::parse_json(text)
            .err()
            .map(|_| format!("Unexpected token in JSON: {text}"))
    }

    fn response_json_error(&self, text: &str) -> LocalFuture<Option<String>> {
        let message = self
            .json_error(text)
            .map(|message| format!("Failed to execute 'json' on 'Response': {message}"));
        Box::pin(std::future::ready(message))
    }

    fn warn(&self, message: &str) {
        self.state.borrow_mut().warnings.push(message.to_owned());
    }

    fn error(&self, message: &str) {
        self.state.borrow_mut().errors.push(message.to_owned());
    }

    fn row_count(&self, kind: PromptKind) -> Option<usize> {
        self.list(kind, |list| list.present.then_some(list.rows.len()))
    }

    fn fill_rows(&self, kind: PromptKind, rows: &[RowValue]) {
        self.list_mut(kind, |list| {
            list.rows = rows.iter().map(row_of).collect();
        });
        self.note(format!("fill_rows({}, {})", kind.name(), rows.len()));
    }

    fn append_row(&self, kind: PromptKind, row: &RowValue) {
        self.list_mut(kind, |list| list.rows.push(row_of(row)));
        self.note(format!("append_row({})", kind.name()));
    }

    fn remove_row(&self, kind: PromptKind, index: usize) {
        self.list_mut(kind, |list| {
            if index < list.rows.len() {
                list.rows.remove(index);
            }
        });
        self.note(format!("remove_row({}, {index})", kind.name()));
    }

    fn move_row(&self, kind: PromptKind, from: usize, to: usize) {
        self.list_mut(kind, |list| {
            if from < list.rows.len() && to < list.rows.len() {
                let row = list.rows.remove(from);
                list.rows.insert(to, row);
            }
        });
        self.note(format!("move_row({}, {from}, {to})", kind.name()));
    }

    fn row_boxes(&self, kind: PromptKind) -> Option<Vec<Vec<String>>> {
        self.list(kind, |list| {
            list.present
                .then(|| list.rows.iter().map(|row| row.boxes.clone()).collect())
        })
    }

    fn set_row_box(&self, kind: PromptKind, index: usize, field: BoxField, text: &str) {
        let at = box_index(kind, field);
        self.list_mut(kind, |list| {
            if let Some(slot) = list
                .rows
                .get_mut(index)
                .and_then(|row| row.boxes.get_mut(at))
            {
                *slot = text.to_owned();
            }
        });
    }

    fn sync_rows(&self, kind: PromptKind, rows: &[RowSync], fields: &FieldTexts) {
        self.list_mut(kind, |list| {
            for (row, sync) in list.rows.iter_mut().zip(rows) {
                row.sync = Some(sync.clone());
            }
            list.fields = Some(fields.clone());
        });
    }

    fn focus_prompt(&self, kind: PromptKind, target: Focus) {
        self.list_mut(kind, |list| list.focus.push(target));
        self.note(format!("focus_prompt({}, {target:?})", kind.name()));
    }
}

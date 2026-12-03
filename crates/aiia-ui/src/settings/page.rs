//! What the settings dialog needs from the page, and what the page tells the dialog.
//!
//! The old script reads and writes the elements of the dialog by id, and so does this port: the
//! manager calls [`SettingsPage`] with an id and a value, and the web implementation looks the
//! element up at that moment. A missing element is skipped, as in the old script. The events come
//! the other way, as [`Event`] values that the page builds from DOM events by the table
//! [`BINDINGS`]. Both the browser page and the page of the host tests use that table, so a test
//! covers which element is wired to which handler.

use std::rc::Rc;

use aiia_ui_core::settings_rules::dialog::Focusable;
use aiia_ui_core::settings_rules::{Focus, PromptKind, RowAction};
use aiia_ui_web::dom::TrustedHtml;

use crate::seams::{LocalFuture, PickedFile};

/// A key press, as far as the dialog reads it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct KeyInfo {
    /// `event.key`.
    pub key: String,
    /// `event.isComposing`.
    pub is_composing: bool,
    /// `event.keyCode`.
    pub key_code: u32,
    /// `event.shiftKey`.
    pub shift: bool,
}

/// A box of a row of one of the two lists.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum BoxField {
    /// The one box of a follow-up sentence.
    Text,
    Phase,
    Label,
    Suffix,
}

/// What happened in a row of a list.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum RowEvent {
    /// Somebody typed in a box of the row.
    Input,
    /// The phase box or the tab box was left. `text` is what it holds.
    Leave { field: BoxField, text: String },
    /// A button of the row was pressed.
    Press(RowAction),
}

/// Something that the dialog reacts to.
#[derive(Debug, Clone, PartialEq)]
pub enum Event {
    /// The gear button.
    Open,
    /// The close button.
    Close,
    /// A click on the dark area around the dialog.
    Backdrop,
    TestNotification,
    TestBark,
    ToggleDeviceKey,
    ResetSettings,
    ResetFeedback,
    OpenConfigFile,
    RecheckBaseUrl,
    CopyBaseUrl,
    SoundTest,
    SoundClear,
    /// The file box of the custom sound changed. `None` when it holds no file.
    SoundPicked(Option<PickedFile>),
    /// The countdown box was left, with this text.
    Countdown(String),
    /// Typing in the reply text and in the text added to every reply.
    ReplyPrompt(String),
    ReplySuffix(String),
    /// The mode box changed to this value.
    ReplyMode(String),
    /// The add button of a list.
    AddRow(PromptKind),
    /// Any `input` event of the document. The dialog reads the volume slider.
    Input {
        id: String,
        value: String,
    },
    /// Any `change` event of the document. The dialog reads its own boxes.
    Change {
        id: String,
        checked: bool,
        value: String,
    },
    /// `aiia:langchange`.
    LangChanged,
    /// `notification-permission-changed`.
    PermissionChanged,
    /// A key while the dialog is open.
    Key(KeyInfo),
    /// Something in a row of a list. `index` is the place of the row when it happened.
    Row {
        kind: PromptKind,
        index: usize,
        event: RowEvent,
    },
}

/// The kinds of DOM event that [`BINDINGS`] listens for.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum On {
    Click,
    Change,
    Input,
    LangChange,
    PermissionChanged,
}

impl On {
    /// The name that `addEventListener` takes.
    pub const fn name(self) -> &'static str {
        match self {
            On::Click => "click",
            On::Change => "change",
            On::Input => "input",
            On::LangChange => "aiia:langchange",
            On::PermissionChanged => "notification-permission-changed",
        }
    }
}

/// Where a listener sits.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Where {
    Element(&'static str),
    Document,
    Window,
}

/// Where in a list of rows an event happened. The old page gave each row and box its own listener.
/// This port listens once on the list, because a listener that a row owns would have to be dropped
/// from inside its own callback when the row removes itself.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct RowTarget {
    /// The place of the row in the list, counted when the event came.
    pub index: usize,
    /// The box that the target is, when it is one.
    pub field: Option<BoxField>,
    /// The button that the target is in, when there is one.
    pub action: Option<RowAction>,
}

/// The target of a DOM event, read when the event came. A listener on an element sees the target
/// of the event, which may be a child of that element.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct Target {
    /// `event.target.id`, empty when the target has none.
    pub id: String,
    /// `event.target.checked`.
    pub checked: bool,
    /// `event.target.value`, empty for an element that has none.
    pub value: String,
    /// The first file of a file box.
    pub file: Option<PickedFile>,
    /// The row of a list that the target is in.
    pub row: Option<RowTarget>,
}

/// One listener of the dialog: where it sits, which event it hears, and what it makes of the
/// target. A builder that answers `None` ignores the event.
#[derive(Clone, Copy)]
pub struct Binding {
    pub at: Where,
    pub on: On,
    /// Stop the event from going to the elements around it, as the gear button does.
    pub stop: bool,
    pub build: fn(&Target) -> Option<Event>,
}

const PANEL: &str = "settings-panel";

const fn click(id: &'static str, build: fn(&Target) -> Option<Event>) -> Binding {
    Binding {
        at: Where::Element(id),
        on: On::Click,
        stop: false,
        build,
    }
}

const fn change(id: &'static str, build: fn(&Target) -> Option<Event>) -> Binding {
    Binding {
        at: Where::Element(id),
        on: On::Change,
        stop: false,
        build,
    }
}

const fn input(id: &'static str, build: fn(&Target) -> Option<Event>) -> Binding {
    Binding {
        at: Where::Element(id),
        on: On::Input,
        stop: false,
        build,
    }
}

fn open(_: &Target) -> Option<Event> {
    Some(Event::Open)
}

fn close(_: &Target) -> Option<Event> {
    Some(Event::Close)
}

/// `if (e.target === settingsPanel)` and `if (e.target.id === "settings-panel")`.
fn backdrop(target: &Target) -> Option<Event> {
    (target.id == PANEL).then_some(Event::Backdrop)
}

fn test_notification(_: &Target) -> Option<Event> {
    Some(Event::TestNotification)
}

fn test_bark(_: &Target) -> Option<Event> {
    Some(Event::TestBark)
}

fn toggle_device_key(_: &Target) -> Option<Event> {
    Some(Event::ToggleDeviceKey)
}

fn reset_settings(_: &Target) -> Option<Event> {
    Some(Event::ResetSettings)
}

fn reset_feedback(_: &Target) -> Option<Event> {
    Some(Event::ResetFeedback)
}

fn open_config_file(_: &Target) -> Option<Event> {
    Some(Event::OpenConfigFile)
}

fn recheck_base_url(_: &Target) -> Option<Event> {
    Some(Event::RecheckBaseUrl)
}

fn copy_base_url(_: &Target) -> Option<Event> {
    Some(Event::CopyBaseUrl)
}

fn sound_test(_: &Target) -> Option<Event> {
    Some(Event::SoundTest)
}

fn sound_clear(_: &Target) -> Option<Event> {
    Some(Event::SoundClear)
}

fn sound_picked(target: &Target) -> Option<Event> {
    Some(Event::SoundPicked(target.file.clone()))
}

fn countdown(target: &Target) -> Option<Event> {
    Some(Event::Countdown(target.value.clone()))
}

fn reply_prompt(target: &Target) -> Option<Event> {
    Some(Event::ReplyPrompt(target.value.clone()))
}

fn reply_suffix(target: &Target) -> Option<Event> {
    Some(Event::ReplySuffix(target.value.clone()))
}

fn reply_mode(target: &Target) -> Option<Event> {
    Some(Event::ReplyMode(target.value.clone()))
}

fn add_followup(_: &Target) -> Option<Event> {
    Some(Event::AddRow(PromptKind::Followups))
}

fn add_preset(_: &Target) -> Option<Event> {
    Some(Event::AddRow(PromptKind::Presets))
}

fn document_input(target: &Target) -> Option<Event> {
    Some(Event::Input {
        id: target.id.clone(),
        value: target.value.clone(),
    })
}

fn document_change(target: &Target) -> Option<Event> {
    Some(Event::Change {
        id: target.id.clone(),
        checked: target.checked,
        value: target.value.clone(),
    })
}

/// A button of a row. Only a click on a button counts.
fn row_press(kind: PromptKind, target: &Target) -> Option<Event> {
    let row = target.row?;
    Some(Event::Row {
        kind,
        index: row.index,
        event: RowEvent::Press(row.action?),
    })
}

/// Typing in a box of a row.
fn row_input(kind: PromptKind, target: &Target) -> Option<Event> {
    let row = target.row?;
    row.field?;
    Some(Event::Row {
        kind,
        index: row.index,
        event: RowEvent::Input,
    })
}

/// Leaving a box. Only the phase box and the tab box of a preset do something when they are left.
fn row_leave(kind: PromptKind, target: &Target) -> Option<Event> {
    let row = target.row?;
    let field = row
        .field
        .filter(|field| matches!(field, BoxField::Phase | BoxField::Label))?;
    Some(Event::Row {
        kind,
        index: row.index,
        event: RowEvent::Leave {
            field,
            text: target.value.clone(),
        },
    })
}

fn followups_press(target: &Target) -> Option<Event> {
    row_press(PromptKind::Followups, target)
}

fn followups_input(target: &Target) -> Option<Event> {
    row_input(PromptKind::Followups, target)
}

fn followups_leave(target: &Target) -> Option<Event> {
    row_leave(PromptKind::Followups, target)
}

fn presets_press(target: &Target) -> Option<Event> {
    row_press(PromptKind::Presets, target)
}

fn presets_input(target: &Target) -> Option<Event> {
    row_input(PromptKind::Presets, target)
}

fn presets_leave(target: &Target) -> Option<Event> {
    row_leave(PromptKind::Presets, target)
}

fn lang_changed(_: &Target) -> Option<Event> {
    Some(Event::LangChanged)
}

fn permission_changed(_: &Target) -> Option<Event> {
    Some(Event::PermissionChanged)
}

/// The listeners that `initEventListeners` and `_wireCustomSoundControls` attach
/// (`settings-manager.js:902-1076`, `:1079-1176`, `:1419-1445`), in the order that the old script
/// attaches them. The keys are not here, because their listener comes and goes with the dialog.
pub const BINDINGS: &[Binding] = &[
    Binding {
        at: Where::Element("settings-btn"),
        on: On::Click,
        stop: true,
        build: open,
    },
    click("settings-close-btn", close),
    click(PANEL, backdrop),
    click("test-notification-btn", test_notification),
    click("test-bark-notification-btn", test_bark),
    click("bark-device-key-toggle", toggle_device_key),
    click("reset-settings-btn", reset_settings),
    click("reset-feedback-config-btn", reset_feedback),
    click("open-config-file-btn", open_config_file),
    change("feedback-countdown", countdown),
    input("feedback-resubmit-prompt", reply_prompt),
    input("feedback-prompt-suffix", reply_suffix),
    change("feedback-resubmit-mode", reply_mode),
    click("resubmit-followups-add", add_followup),
    click("suffix-presets-add", add_preset),
    click("resubmit-followups-list", followups_press),
    input("resubmit-followups-list", followups_input),
    change("resubmit-followups-list", followups_leave),
    click("suffix-presets-list", presets_press),
    input("suffix-presets-list", presets_input),
    change("suffix-presets-list", presets_leave),
    Binding {
        at: Where::Window,
        on: On::LangChange,
        stop: false,
        build: lang_changed,
    },
    Binding {
        at: Where::Document,
        on: On::Click,
        stop: false,
        build: backdrop,
    },
    Binding {
        at: Where::Document,
        on: On::Input,
        stop: false,
        build: document_input,
    },
    Binding {
        at: Where::Document,
        on: On::Change,
        stop: false,
        build: document_change,
    },
    Binding {
        at: Where::Window,
        on: On::PermissionChanged,
        stop: false,
        build: permission_changed,
    },
    change("custom-sound-input", sound_picked),
    click("custom-sound-test", sound_test),
    click("custom-sound-clear", sound_clear),
    click("bark-base-url-recheck-btn", recheck_base_url),
    click("bark-base-url-copy-btn", copy_base_url),
];

/// What the page does with an event: `true` asks it to cancel the default action of the browser,
/// as `preventDefault` does. Only a key can ask for it.
pub type Handler = Rc<dyn Fn(Event) -> bool>;

/// One row as the page builds it.
#[derive(Debug, Clone, PartialEq)]
pub enum RowValue {
    /// The sentence of a follow-up row.
    Sentence(String),
    /// The three boxes of a preset row: phase, tab name and suffix.
    Preset {
        phase: String,
        label: String,
        suffix: String,
    },
}

/// The texts of one row that depend on the language and on the place of the row.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RowSync {
    pub title: String,
    pub up: String,
    pub down: String,
    pub remove: String,
    /// The move button is at the end of the list: `aria-disabled`, not `disabled`.
    pub up_at_edge: bool,
    pub down_at_edge: bool,
}

/// The texts that are the same in every row of a list.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum FieldTexts {
    Followups {
        placeholder: String,
    },
    Presets {
        phase: String,
        label: String,
        suffix: String,
        phase_placeholder: String,
        label_placeholder: String,
        suffix_placeholder: String,
    },
}

/// The dialog's view of the browser.
///
/// Every method that names an element by id does nothing, or answers `None`, when the page has no
/// such element.
pub trait SettingsPage {
    // --- listeners

    /// Attach the listeners of [`BINDINGS`]. Each event that a builder accepts goes to `handler`.
    /// Called once. The listeners live as long as the page.
    fn wire(&self, handler: Handler);

    /// Listen for keys on the document, or stop. While it listens, a key goes to the handler of
    /// [`SettingsPage::wire`] as [`Event::Key`]. A browser page adds its listener once, on the
    /// first call with `true`, and gates it with `on`. The old script adds and removes one with
    /// each open and close, and the gate gives the same behavior.
    fn listen_keys(&self, on: bool);

    // --- the controls of the dialog, by id

    /// The page has an element with this id.
    fn has(&self, id: &str) -> bool;
    fn set_checked(&self, id: &str, on: bool);
    fn set_value(&self, id: &str, value: &str);
    fn value(&self, id: &str) -> Option<String>;
    /// `textContent`.
    fn set_text(&self, id: &str, text: &str);
    /// `textContent` of the first element that the selector finds.
    fn set_text_of_first(&self, selector: &str, text: &str);
    /// `innerHTML`.
    fn set_html(&self, id: &str, html: &TrustedHtml);
    fn set_hidden(&self, id: &str, hidden: bool);
    fn set_disabled(&self, id: &str, disabled: bool);
    fn is_disabled(&self, id: &str) -> Option<bool>;
    /// Set an attribute, or remove it when `value` is `None`.
    fn set_attr(&self, id: &str, name: &str, value: Option<&str>);
    fn attr(&self, id: &str, name: &str) -> Option<String>;
    fn set_class(&self, id: &str, class: &str, on: bool);
    /// `textContent` of the first `span` inside the element. `false` when there is none.
    fn set_span_text(&self, id: &str, text: &str) -> bool;
    /// The values of the options of a select.
    fn options(&self, id: &str) -> Vec<String>;

    // --- the dialog itself

    /// Show the dialog: let the container overflow, make everything around the dialog inert,
    /// show the panel. `false` when the page has no panel.
    fn show_panel(&self) -> bool;
    /// Hide the dialog and undo what [`SettingsPage::show_panel`] did.
    fn hide_panel(&self);
    /// Note the element that has the focus, to give it back when the dialog closes.
    fn remember_focus(&self);
    /// Give the focus back to the element that [`SettingsPage::remember_focus`] noted, or to the
    /// gear button when that element is gone or refuses.
    fn restore_focus(&self);
    /// Find the first control of the dialog. `false` when there is none.
    fn find_first_control(&self) -> bool;
    /// Focus the control that [`SettingsPage::find_first_control`] found, if the dialog is still
    /// open and shows it.
    fn focus_first_control(&self) -> bool;
    /// The controls that Tab may stop on, in document order, and the place of the focused one.
    fn tab_ring(&self) -> (Vec<Focusable>, Option<usize>);
    /// Focus the first or the last control of [`SettingsPage::tab_ring`].
    fn focus_ring_end(&self, first: bool);

    // --- the browser

    /// `window.isSecureContext`, or `None` when the browser does not say.
    fn secure_context(&self) -> Option<bool>;
    /// `window.location.origin`, or the empty text.
    fn origin(&self) -> String;
    /// `window.confirm`. `true` when the person agreed, and also when the browser has no such
    /// function, as the old script goes on in that case.
    fn confirm(&self, message: &str) -> bool;
    /// `window.AIIA_CONFIG_LANG`.
    fn config_lang(&self) -> Option<String>;
    fn set_config_lang(&self, lang: &str);
    /// Copy text to the clipboard. The first step runs now, inside the click, because Safari wants
    /// that. The future gives whether any way worked.
    fn copy_text(&self, text: &str) -> LocalFuture<bool>;
    /// The message of the error that `JSON.parse` of the browser throws for this text, or `None`
    /// when it parses.
    fn json_error(&self, text: &str) -> Option<String>;
    /// The message that `response.json()` of the browser rejects with for this text, or `None`
    /// when it parses. Chrome puts `Failed to execute 'json' on 'Response': ` in front of the
    /// message of `JSON.parse`. The old script shows this message in the toast of a Bark test,
    /// where it read the answer with `response.json()`.
    fn response_json_error(&self, text: &str) -> LocalFuture<Option<String>>;
    /// `console.warn`.
    fn warn(&self, message: &str);
    /// `console.error`.
    fn error(&self, message: &str);

    // --- the two lists of rows

    /// How many rows the list has. `None` when the list is not in the page.
    fn row_count(&self, kind: PromptKind) -> Option<usize>;
    /// Empty the list and build one row for each value.
    fn fill_rows(&self, kind: PromptKind, rows: &[RowValue]);
    /// Add a row at the end.
    fn append_row(&self, kind: PromptKind, row: &RowValue);
    fn remove_row(&self, kind: PromptKind, index: usize);
    /// Take the row at `from` and put it at `to`, the way `insertBefore` does.
    fn move_row(&self, kind: PromptKind, from: usize, to: usize);
    /// What each box of each row holds: one text for a follow-up, three for a preset.
    fn row_boxes(&self, kind: PromptKind) -> Option<Vec<Vec<String>>>;
    fn set_row_box(&self, kind: PromptKind, index: usize, field: BoxField, text: &str);
    /// Write the texts of the rows.
    fn sync_rows(&self, kind: PromptKind, rows: &[RowSync], fields: &FieldTexts);
    fn focus_prompt(&self, kind: PromptKind, target: Focus);
}

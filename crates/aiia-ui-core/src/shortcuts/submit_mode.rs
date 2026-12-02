//! The submit mode of the answer box. Port of the rules in `feedback_submit_mode.js`.
//!
//! The user picks one of two modes in the settings. In `ctrl_enter` mode, Enter in the answer box
//! adds a line and Ctrl or Cmd with Enter sends the answer. In `enter` mode, a plain Enter sends
//! it, and the other combinations keep their old meaning. The choice is kept in local storage under
//! `aiia.submitMode.v1`.
//!
//! `should_submit_on_enter` holds the guards for the input method. A key that an input method
//! handles, a plain Enter that picks a candidate, must never send the answer.

use serde_json::Value;

use super::{ButtonState, KeyEvent};
use crate::jscompat;
use crate::storage::{self, Storage};

pub const STORAGE_KEY: &str = "aiia.submitMode.v1";
pub const SCHEMA_VERSION: u32 = 1;
pub const TARGET_ID: &str = "feedback-text";
pub const SUBMIT_BTN_ID: &str = "submit-btn";
/// The id of the select in the settings panel.
pub const SELECT_ID: &str = "feedback-submit-mode-select";
/// The modes by the names that the page stores and the select uses.
pub const VALID_MODES: [&str; 2] = ["ctrl_enter", "enter"];

const PROBE_KEY: &str = "__aiia_submit_mode_probe__";
/// The `keyCode` that a browser gives for a key that an input method handles.
const IME_KEY_CODE: u32 = 229;

/// How the answer box takes the Enter key.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Mode {
    /// Ctrl or Cmd with Enter sends the answer. This is the default.
    CtrlEnter,
    /// A plain Enter sends the answer.
    Enter,
}

impl Mode {
    pub const DEFAULT: Mode = Mode::CtrlEnter;

    /// The name that the page stores.
    pub fn as_str(self) -> &'static str {
        match self {
            Self::CtrlEnter => "ctrl_enter",
            Self::Enter => "enter",
        }
    }

    /// The mode of a stored name. The match is exact, so `Enter` and ` enter` are not modes.
    pub fn parse(name: &str) -> Option<Mode> {
        match name {
            "ctrl_enter" => Some(Self::CtrlEnter),
            "enter" => Some(Self::Enter),
            _ => None,
        }
    }
}

/// `getMode` over the stored text. Anything that is not a document of this version with a valid
/// mode gives the default: no text, an empty text, text that is not JSON, a value that is not an
/// object, another `schema_version` and an unknown mode. An array is an object that has neither
/// key, so it gives the default as well.
pub fn read_mode(raw: Option<&str>) -> Mode {
    let Some(raw) = raw.filter(|text| !text.is_empty()) else {
        return Mode::DEFAULT;
    };
    let Ok(parsed) = jscompat::parse_json(raw) else {
        return Mode::DEFAULT;
    };
    let Some(document) = parsed.as_object() else {
        return Mode::DEFAULT;
    };
    if document.get("schema_version").and_then(Value::as_f64) != Some(f64::from(SCHEMA_VERSION)) {
        return Mode::DEFAULT;
    }
    document
        .get("mode")
        .and_then(Value::as_str)
        .and_then(Mode::parse)
        .unwrap_or(Mode::DEFAULT)
}

/// The text that `setMode` stores, as `JSON.stringify` writes it. The time is written with the
/// number rules of JavaScript, so `5e-7` stays `5e-7` and `1e21` becomes `1e+21`.
pub fn mode_document(mode: Mode, now: f64) -> String {
    format!(
        "{{\"schema_version\":{SCHEMA_VERSION},\"mode\":\"{}\",\"saved_at\":{}}}",
        mode.as_str(),
        jscompat::json_number_text(now),
    )
}

/// The submit mode in a storage.
#[derive(Debug)]
pub struct SubmitModeStore<S> {
    storage: S,
}

impl<S: Storage> SubmitModeStore<S> {
    pub fn new(storage: S) -> Self {
        Self { storage }
    }

    pub fn storage(&self) -> &S {
        &self.storage
    }

    pub fn storage_mut(&mut self) -> &mut S {
        &mut self.storage
    }

    pub fn into_storage(self) -> S {
        self.storage
    }

    /// `_isStorageAvailable`: set a probe key and remove it.
    pub fn is_storage_available(&mut self) -> bool {
        storage::is_available(&mut self.storage, PROBE_KEY)
    }

    /// `getMode`. A storage that fails to read gives the default.
    pub fn get_mode(&self) -> Mode {
        match self.storage.get_item(STORAGE_KEY) {
            Ok(raw) => read_mode(raw.as_deref()),
            Err(_) => Mode::DEFAULT,
        }
    }

    /// `setMode`. The name must be a valid mode, the storage must pass the probe, and the write
    /// must succeed. Returns whether the mode was stored. The change of the settings select calls
    /// this with the value of the select, and a value that is not a mode changes nothing.
    pub fn set_mode(&mut self, mode: &str, now: f64) -> bool {
        let Some(mode) = Mode::parse(mode) else {
            return false;
        };
        if !self.is_storage_available() {
            return false;
        }
        self.storage
            .set_item(STORAGE_KEY, &mode_document(mode, now))
            .is_ok()
    }

    /// `select.value = getMode()` when the page wires the select.
    pub fn select_value(&self) -> &'static str {
        self.get_mode().as_str()
    }
}

/// `_shouldSubmitOnEnter`: a plain Enter. Shift, Alt, Ctrl and Cmd keep the old meaning of the
/// key. A key that an input method handles never counts, whether the event says it is composing
/// or has the key code 229.
pub fn should_submit_on_enter(event: &KeyEvent) -> bool {
    event.key == "Enter"
        && !event.shift
        && !event.alt
        && !event.ctrl
        && !event.meta
        && !event.is_composing
        && event.key_code != IME_KEY_CODE
}

/// What the answer box does with a key down in `enter` mode.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct EnterKey {
    /// Stop the browser from adding a line.
    pub prevent_default: bool,
    /// Click the submit button.
    pub click_submit: bool,
}

/// `handleTextareaKeydown`. Only the `enter` mode takes the key. The default is prevented for
/// every plain Enter, also for a repeat of a held key. A repeat does not send, because the answer
/// that has just gone out would be followed by the draft of the next task. The button must exist
/// and be enabled.
pub fn textarea_keydown(mode: Mode, event: &KeyEvent, button: ButtonState) -> EnterKey {
    let nothing = EnterKey {
        prevent_default: false,
        click_submit: false,
    };
    if mode != Mode::Enter || !should_submit_on_enter(event) {
        return nothing;
    }
    EnterKey {
        prevent_default: true,
        click_submit: !event.repeat && button.can_click(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn enter() -> KeyEvent {
        KeyEvent {
            key: "Enter".to_owned(),
            key_code: 13,
            ..KeyEvent::default()
        }
    }

    #[test]
    fn the_stored_document_gives_its_mode() {
        let stored = r#"{"schema_version":1,"mode":"enter","saved_at":1}"#;
        assert_eq!(read_mode(Some(stored)), Mode::Enter);
        for bad in [
            None,
            Some(""),
            Some("not json"),
            Some("[]"),
            Some("5"),
            Some(r#"{"schema_version":2,"mode":"enter"}"#),
            Some(r#"{"schema_version":1,"mode":"Enter"}"#),
        ] {
            assert_eq!(read_mode(bad), Mode::CtrlEnter, "{bad:?}");
        }
    }

    #[test]
    fn the_document_is_written_as_json_stringify_writes_it() {
        assert_eq!(
            mode_document(Mode::Enter, 1_700_000_000_000.0),
            r#"{"schema_version":1,"mode":"enter","saved_at":1700000000000}"#
        );
    }

    #[test]
    fn a_held_enter_is_prevented_but_does_not_send() {
        let mut event = enter();
        let got = textarea_keydown(Mode::Enter, &event, ButtonState::Enabled);
        assert!(got.prevent_default && got.click_submit);
        event.repeat = true;
        let held = textarea_keydown(Mode::Enter, &event, ButtonState::Enabled);
        assert!(held.prevent_default && !held.click_submit);
    }

    #[test]
    fn an_input_method_never_sends() {
        let mut composing = enter();
        composing.is_composing = true;
        assert!(!should_submit_on_enter(&composing));
        let mut candidate = enter();
        candidate.key_code = 229;
        assert!(!should_submit_on_enter(&candidate));
        assert!(should_submit_on_enter(&enter()));
    }

    #[test]
    fn the_ctrl_enter_mode_leaves_enter_alone() {
        let got = textarea_keydown(Mode::CtrlEnter, &enter(), ButtonState::Enabled);
        assert!(!got.prevent_default && !got.click_submit);
    }
}

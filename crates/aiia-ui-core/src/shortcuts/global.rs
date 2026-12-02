//! The page keys and the platform rules of `app.js`.
//!
//! The brief gives `keyboard-shortcuts.js` and `feedback_submit_mode.js` for the shortcuts. The
//! page keys (Ctrl or Cmd with Enter, Option or Alt with C, and the rest) live in `app.js`, next
//! to the platform tests that they need, so they are ported here as well.
//!
//! Every function takes plain values. The web layer reads the browser (`navigator`, the focused
//! element, whether a dialog is open) and does what the result says.

use super::{KeyEvent, Target};

/// The platform that the page tells apart.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Platform {
    Mac,
    Windows,
    Linux,
}

impl Platform {
    /// The name that `detectPlatform` returns.
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Mac => "mac",
            Self::Windows => "windows",
            Self::Linux => "linux",
        }
    }

    pub fn is_mac(self) -> bool {
        self == Self::Mac
    }
}

/// `detectPlatform`: look for `mac`, then `win`, then `linux`, in the lower-cased platform and
/// then in the lower-cased user agent. Anything else is Windows.
///
/// The test is a substring test, so `darwin` counts as Windows, because it contains `win`. The
/// old code does the same.
pub fn detect_platform(platform: &str, user_agent: &str) -> Platform {
    let platform = crate::jscompat::to_lower_case(platform);
    let agent = crate::jscompat::to_lower_case(user_agent);
    if platform.contains("mac") || agent.contains("mac") {
        Platform::Mac
    } else if platform.contains("win") || agent.contains("win") {
        Platform::Windows
    } else if platform.contains("linux") || agent.contains("linux") {
        Platform::Linux
    } else {
        Platform::Windows
    }
}

/// The names that mark a mobile user agent. The old code matches them without regard to case.
const MOBILE_AGENTS: [&str; 8] = [
    "android",
    "webos",
    "iphone",
    "ipad",
    "ipod",
    "blackberry",
    "iemobile",
    "opera mini",
];

/// `isMobileDevice`: a user agent that names a phone or a tablet, or an iPad that says it is a
/// Mac (`MacIntel` with more than two touch points).
///
/// The regular expression of the old code has the flag `i` and no flag `u`. Only ASCII letters
/// match without regard to case there, so `to_ascii_lowercase` is the right fold.
pub fn is_mobile_device(user_agent: &str, max_touch_points: u32, platform: &str) -> bool {
    let agent = user_agent.to_ascii_lowercase();
    MOBILE_AGENTS.iter().any(|name| agent.contains(name))
        || (max_touch_points > 2 && platform.contains("MacIntel"))
}

/// One shortcut hint of the page: the id of the element and the text for it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ShortcutHint {
    pub element_id: &'static str,
    pub text: String,
}

/// `updateShortcutDisplay`: the five hints of the shortcut list. Only the name of the modifier
/// changes with the platform.
pub fn shortcut_hints(is_mac: bool) -> Vec<ShortcutHint> {
    let ctrl_or_cmd = if is_mac { "Cmd" } else { "Ctrl" };
    let alt_or_option = if is_mac { "Option" } else { "Alt" };
    let hint = |element_id, text: String| ShortcutHint { element_id, text };
    vec![
        hint("shortcut-submit", format!("{ctrl_or_cmd}+Enter")),
        hint("shortcut-code", format!("{alt_or_option}+C")),
        hint("shortcut-paste", format!("{ctrl_or_cmd}+V")),
        hint("shortcut-upload", format!("{ctrl_or_cmd}+U")),
        hint("shortcut-delete", "Delete".to_owned()),
    ]
}

/// `isEditableTarget`: a key that edits text belongs to the field that has the focus.
pub fn is_editable_target(target: Option<&Target>) -> bool {
    target.is_some_and(Target::is_typing_field)
}

/// What the page knows when a key comes.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct PageState {
    pub is_mac: bool,
    /// A modal dialog is open (`OPEN_MODAL_SELECTOR` finds one).
    pub modal_open: bool,
    /// The answer holds at least one picture.
    pub has_selected_images: bool,
}

/// What the web layer does after a page key.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PageAction {
    None,
    /// Send the answer.
    Submit,
    /// Insert the clipboard as a code block.
    InsertCodeFromClipboard,
    /// Click the upload button, when the page has one.
    UploadImage,
    /// Remove every picture of the answer.
    ClearAllImages,
    /// Send a test notification.
    TestNotification,
}

/// The result of `handleGlobalKeydown`.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct PageKey {
    pub prevent_default: bool,
    pub action: PageAction,
}

/// `handleGlobalKeydown`.
///
/// The old code is a chain of `else if`, so the first rule whose key matches ends the chain, even
/// when it then does nothing. These are the rules, in order:
///
/// 1. Ctrl, or Cmd on a Mac, with Enter sends the answer. The shift and alt keys do not matter.
/// 2. Alt, or Option on a Mac, with `c` inserts the clipboard as code. On a Mac the physical key
///    `KeyC` counts too, because Option+C types `ç`.
/// 3. Ctrl or Cmd with `v` is only logged. The browser pastes.
/// 4. Ctrl or Cmd with `u` opens the file picker.
/// 5. `Delete` clears the pictures, unless the focus is in a text field.
/// 6. Ctrl or Cmd with Shift and `N` sends a test notification.
///
/// Rules 1, 2 and 4 prevent the default, then do nothing for a repeat of a held key, and do
/// nothing while a modal dialog is open. Rule 6 does nothing for a repeat. Rule 5 does nothing
/// while a dialog is open, and it does not prevent the default then.
pub fn handle_global_keydown(
    event: &KeyEvent,
    target: Option<&Target>,
    state: &PageState,
) -> PageKey {
    let ctrl_or_cmd = if state.is_mac { event.meta } else { event.ctrl };
    let alt_or_option = event.alt;
    let prevented = |action: PageAction| PageKey {
        prevent_default: true,
        action: if event.repeat || state.modal_open {
            PageAction::None
        } else {
            action
        },
    };
    if ctrl_or_cmd && event.key == "Enter" {
        prevented(PageAction::Submit)
    } else if alt_or_option && (event.key == "c" || (state.is_mac && event.code == "KeyC")) {
        prevented(PageAction::InsertCodeFromClipboard)
    } else if ctrl_or_cmd && event.key == "v" {
        PageKey {
            prevent_default: false,
            action: PageAction::None,
        }
    } else if ctrl_or_cmd && event.key == "u" {
        prevented(PageAction::UploadImage)
    } else if event.key == "Delete"
        && state.has_selected_images
        && !is_editable_target(target)
        && !state.modal_open
    {
        PageKey {
            prevent_default: true,
            action: PageAction::ClearAllImages,
        }
    } else if ctrl_or_cmd && event.shift && event.key == "N" {
        PageKey {
            prevent_default: true,
            action: if event.repeat {
                PageAction::None
            } else {
                PageAction::TestNotification
            },
        }
    } else {
        PageKey {
            prevent_default: false,
            action: PageAction::None,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn state(is_mac: bool) -> PageState {
        PageState {
            is_mac,
            modal_open: false,
            has_selected_images: true,
        }
    }

    fn press(key: &str) -> KeyEvent {
        KeyEvent {
            key: key.to_owned(),
            ..KeyEvent::default()
        }
    }

    #[test]
    fn darwin_counts_as_windows() {
        assert_eq!(detect_platform("Darwin", ""), Platform::Windows);
        assert_eq!(detect_platform("MacIntel", ""), Platform::Mac);
        assert_eq!(detect_platform("", "X11; Linux x86_64"), Platform::Linux);
        assert_eq!(detect_platform("", ""), Platform::Windows);
    }

    #[test]
    fn an_ipad_that_says_it_is_a_mac_is_mobile() {
        assert!(is_mobile_device("Mozilla/5.0 (Macintosh)", 5, "MacIntel"));
        assert!(!is_mobile_device("Mozilla/5.0 (Macintosh)", 0, "MacIntel"));
        assert!(!is_mobile_device("Mozilla/5.0 (Macintosh)", 5, "Win32"));
        assert!(is_mobile_device("OPERA MINI", 0, ""));
    }

    #[test]
    fn option_c_works_on_a_mac_by_its_physical_key() {
        let event = KeyEvent {
            alt: true,
            code: "KeyC".to_owned(),
            ..press("ç")
        };
        assert_eq!(
            handle_global_keydown(&event, None, &state(true)).action,
            PageAction::InsertCodeFromClipboard
        );
        assert_eq!(
            handle_global_keydown(&event, None, &state(false)).action,
            PageAction::None
        );
    }

    #[test]
    fn a_dialog_keeps_the_keys_away_from_the_answer() {
        let mut open = state(false);
        open.modal_open = true;
        let upload = KeyEvent {
            ctrl: true,
            ..press("u")
        };
        let got = handle_global_keydown(&upload, None, &open);
        assert!(got.prevent_default);
        assert_eq!(got.action, PageAction::None);
        let delete = handle_global_keydown(&press("Delete"), None, &open);
        assert!(!delete.prevent_default);
    }

    #[test]
    fn delete_leaves_a_text_field_alone() {
        let field = Target {
            tag_name: Some("INPUT".to_owned()),
            is_content_editable: false,
        };
        let got = handle_global_keydown(&press("Delete"), Some(&field), &state(false));
        assert_eq!(got.action, PageAction::None);
        assert!(!got.prevent_default);
    }
}

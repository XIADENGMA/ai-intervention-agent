//! What the status line does with a message: a toast, text in the page, or nothing.
//!
//! Replaces the decision in `showStatus` (`app.js:1188`). The page has two inline message
//! boxes, one on the task page and one on the waiting page. A dialog on top of either hides
//! them, so a message then goes to a toast. This module only decides. The timers and the DOM
//! writes belong to `aiia-ui`.

/// How long a toast stays when the caller gives no time, in milliseconds.
pub const TOAST_MS: u32 = 1800;

/// How long an error toast stays, in milliseconds. A dialog is open then, and an error is worth
/// more time than a success.
pub const ERROR_TOAST_MS: u32 = 6000;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum StatusKind {
    Success,
    Warning,
    Error,
    Info,
}

impl StatusKind {
    /// The word that callers pass and that the CSS class `status-<word>` carries.
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::Success => "success",
            Self::Warning => "warning",
            Self::Error => "error",
            Self::Info => "info",
        }
    }

    pub fn parse(word: &str) -> Option<Self> {
        [Self::Success, Self::Warning, Self::Error, Self::Info]
            .into_iter()
            .find(|kind| kind.as_str() == word)
    }

    /// How long an inline message of this kind stays, in milliseconds. `None` means it stays
    /// until the next message or an explicit hide.
    pub const fn dismiss_after_ms(self) -> Option<u32> {
        match self {
            Self::Success => Some(3000),
            Self::Warning => Some(5000),
            Self::Error => Some(10_000),
            Self::Info => None,
        }
    }
}

/// What `showStatus` reads off the page before it decides.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct PageState {
    /// The waiting card is on screen: `#no-content-container` has `display: flex`.
    pub no_content_page: bool,
    /// The settings dialog or the code paste dialog is open.
    pub dialog_open: bool,
}

impl PageState {
    /// Read the state from what the page shows. `no_content_display` is the inline `display` of
    /// `#no-content-container`: the script compares it with `flex` and with nothing else, so a
    /// container with `block`, `none` or no inline value is not the waiting page.
    /// `panels_hidden` has one entry for each dialog panel (`#settings-panel` and
    /// `#code-paste-panel`): whether the panel carries the class `hidden`.
    pub fn read(no_content_display: &str, panels_hidden: &[bool]) -> Self {
        Self {
            no_content_page: no_content_display == "flex",
            dialog_open: panels_hidden.iter().any(|hidden| !hidden),
        }
    }
}

/// The two inline message boxes.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Slot {
    /// `#status-message`, on the task page.
    Task,
    /// `#no-content-status-message`, on the waiting page.
    NoContent,
}

impl Slot {
    pub const fn element_id(self) -> &'static str {
        match self {
            Self::Task => "status-message",
            Self::NoContent => "no-content-status-message",
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Plan {
    /// The message is dropped. An `info` message has nowhere to go on the task page.
    Nothing,
    Toast {
        duration_ms: u32,
    },
    Inline {
        slot: Slot,
        dismiss_after_ms: Option<u32>,
    },
}

/// The rule of `showStatus`.
///
/// Over a dialog, success and warning become toasts, an error becomes a longer toast, and the
/// rest goes nowhere. With no dialog, the task page shows only errors inline and turns success
/// and warning into toasts. The waiting page shows every kind inline.
pub fn plan(kind: StatusKind, page: PageState) -> Plan {
    if page.dialog_open || (!page.no_content_page && kind != StatusKind::Error) {
        return match kind {
            StatusKind::Success | StatusKind::Warning => Plan::Toast {
                duration_ms: TOAST_MS,
            },
            StatusKind::Error if page.dialog_open => Plan::Toast {
                duration_ms: ERROR_TOAST_MS,
            },
            _ => Plan::Nothing,
        };
    }
    Plan::Inline {
        slot: if page.no_content_page {
            Slot::NoContent
        } else {
            Slot::Task
        },
        dismiss_after_ms: kind.dismiss_after_ms(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn page(no_content_page: bool, dialog_open: bool) -> PageState {
        PageState {
            no_content_page,
            dialog_open,
        }
    }

    #[test]
    fn the_four_words_round_trip_and_nothing_else_parses() {
        for kind in [
            StatusKind::Success,
            StatusKind::Warning,
            StatusKind::Error,
            StatusKind::Info,
        ] {
            assert_eq!(StatusKind::parse(kind.as_str()), Some(kind));
        }
        assert_eq!(StatusKind::parse("Success"), None);
        assert_eq!(StatusKind::parse(""), None);
    }

    #[test]
    fn the_waiting_page_shows_every_kind_inline_and_dismisses_by_kind() {
        let waiting = page(true, false);
        assert_eq!(
            plan(StatusKind::Success, waiting),
            Plan::Inline {
                slot: Slot::NoContent,
                dismiss_after_ms: Some(3000)
            }
        );
        assert_eq!(
            plan(StatusKind::Warning, waiting),
            Plan::Inline {
                slot: Slot::NoContent,
                dismiss_after_ms: Some(5000)
            }
        );
        assert_eq!(
            plan(StatusKind::Error, waiting),
            Plan::Inline {
                slot: Slot::NoContent,
                dismiss_after_ms: Some(10_000)
            }
        );
        assert_eq!(
            plan(StatusKind::Info, waiting),
            Plan::Inline {
                slot: Slot::NoContent,
                dismiss_after_ms: None
            }
        );
    }

    #[test]
    fn the_task_page_shows_only_errors_inline() {
        let task = page(false, false);
        assert_eq!(
            plan(StatusKind::Error, task),
            Plan::Inline {
                slot: Slot::Task,
                dismiss_after_ms: Some(10_000)
            }
        );
        assert_eq!(
            plan(StatusKind::Success, task),
            Plan::Toast { duration_ms: 1800 }
        );
        assert_eq!(
            plan(StatusKind::Warning, task),
            Plan::Toast { duration_ms: 1800 }
        );
        assert_eq!(plan(StatusKind::Info, task), Plan::Nothing);
    }

    #[test]
    fn an_open_dialog_turns_messages_into_toasts_and_gives_errors_more_time() {
        for no_content in [false, true] {
            let dialog = page(no_content, true);
            assert_eq!(
                plan(StatusKind::Success, dialog),
                Plan::Toast { duration_ms: 1800 }
            );
            assert_eq!(
                plan(StatusKind::Warning, dialog),
                Plan::Toast { duration_ms: 1800 }
            );
            assert_eq!(
                plan(StatusKind::Error, dialog),
                Plan::Toast { duration_ms: 6000 }
            );
            assert_eq!(plan(StatusKind::Info, dialog), Plan::Nothing);
        }
    }

    #[test]
    fn the_page_state_reads_flex_and_the_hidden_class_of_the_panels() {
        for (display, expected) in [
            ("flex", true),
            ("block", false),
            ("none", false),
            ("", false),
        ] {
            assert_eq!(
                PageState::read(display, &[true, true]).no_content_page,
                expected
            );
        }
        assert!(!PageState::read("", &[true, true]).dialog_open);
        assert!(PageState::read("", &[false, true]).dialog_open);
        assert!(PageState::read("", &[true, false]).dialog_open);
        assert!(PageState::read("", &[false, false]).dialog_open);
        assert!(!PageState::read("", &[]).dialog_open);
    }

    #[test]
    fn the_slot_names_are_the_element_ids_of_the_shell() {
        assert_eq!(Slot::Task.element_id(), "status-message");
        assert_eq!(Slot::NoContent.element_id(), "no-content-status-message");
    }
}

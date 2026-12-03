//! The cheat sheet of the keyboard shortcuts (`static/js/keyboard_shortcut_help.js`): the list of
//! shortcuts, the tree of the overlay, and the rules for which key opens or closes it.
//!
//! The page builds the overlay from the tree that [`overlay`] describes. A key on a Mac says Cmd
//! where the list says Ctrl.

/// The id of the overlay element.
pub const OVERLAY_ID: &str = "aiia-keyboard-shortcut-help-overlay";

/// The key that opens the sheet when no text box has the focus.
pub const TRIGGER_KEY: &str = "?";

/// One line of the sheet.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Shortcut {
    pub keys: &'static [&'static str],
    /// The key of the translation of the description.
    pub i18n_key: &'static str,
    /// The description when the language has none.
    pub fallback: &'static str,
}

/// `SHORTCUTS`, in the order of the sheet.
pub const SHORTCUTS: [Shortcut; 10] = [
    Shortcut {
        keys: &["?"],
        i18n_key: "shortcuts.showHelp",
        fallback: "Show this help",
    },
    Shortcut {
        keys: &["Ctrl", "/"],
        i18n_key: "shortcuts.showHelp",
        fallback: "Show this help",
    },
    Shortcut {
        keys: &["Esc"],
        i18n_key: "shortcuts.closeModal",
        fallback: "Close a dialog or panel",
    },
    Shortcut {
        keys: &["Ctrl", "Enter"],
        i18n_key: "shortcuts.submitCtrlEnter",
        fallback: "Send reply (default)",
    },
    Shortcut {
        keys: &["Enter"],
        i18n_key: "shortcuts.submitEnter",
        fallback: "Send reply (when Enter sends)",
    },
    Shortcut {
        keys: &["Shift", "Enter"],
        i18n_key: "shortcuts.newline",
        fallback: "New line (when Enter sends)",
    },
    Shortcut {
        keys: &["Ctrl", ","],
        i18n_key: "shortcuts.openSettings",
        fallback: "Open settings",
    },
    Shortcut {
        keys: &["]"],
        i18n_key: "shortcuts.nextTask",
        fallback: "Next question",
    },
    Shortcut {
        keys: &["["],
        i18n_key: "shortcuts.prevTask",
        fallback: "Previous question",
    },
    Shortcut {
        keys: &["T"],
        i18n_key: "shortcuts.toggleTheme",
        fallback: "Toggle theme",
    },
];

const TITLE_KEY: &str = "shortcuts.helpTitle";
const TITLE: &str = "Keyboard shortcuts";
const SUBTITLE_KEY: &str = "shortcuts.helpSubtitle";
const SUBTITLE: &str = "Press Ctrl+/ (Cmd+/ on macOS), or ? outside a text box, to open this panel";
const HINT_KEY: &str = "shortcuts.helpEscHint";
const HINT: &str = "Press Esc or click outside to close";

/// One element of the overlay, as the old script made it with `createElement`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Element {
    pub tag: &'static str,
    pub id: Option<&'static str>,
    pub class: &'static str,
    /// Attributes set with `setAttribute`, in order.
    pub attrs: Vec<(&'static str, String)>,
    /// `tabIndex`, when the script sets it.
    pub tab_index: Option<i32>,
    /// `textContent`, when the script sets it.
    pub text: Option<String>,
    pub children: Vec<Element>,
}

impl Element {
    fn new(tag: &'static str, class: &'static str) -> Self {
        Self {
            tag,
            id: None,
            class,
            attrs: Vec::new(),
            tab_index: None,
            text: None,
            children: Vec::new(),
        }
    }

    fn with_text(tag: &'static str, class: &'static str, text: impl Into<String>) -> Self {
        let mut element = Self::new(tag, class);
        element.text = Some(text.into());
        element
    }
}

/// `navigator.platform` names a Mac when it contains `Mac`.
pub fn is_mac(platform: &str) -> bool {
    platform.contains("Mac")
}

/// `_keyLabel`: the label of a key on this platform.
pub fn key_label(key: &str, mac: bool) -> &str {
    if key == "Ctrl" && mac { "Cmd" } else { key }
}

/// `_t`: the translation when there is one that is not empty and not the key itself, which is
/// what `t` gives for a key that no table has. Otherwise the fallback.
pub fn translated(key: &str, fallback: &str, translate: &dyn Fn(&str) -> String) -> String {
    let value = translate(key);
    if value.is_empty() || value == key {
        fallback.to_owned()
    } else {
        value
    }
}

/// `_renderShortcutRow`.
fn row(shortcut: &Shortcut, mac: bool, translate: &dyn Fn(&str) -> String) -> Element {
    let mut keys = Element::new("div", "aiia-kshelp-keys");
    for (index, key) in shortcut.keys.iter().enumerate() {
        if index > 0 {
            keys.children
                .push(Element::with_text("span", "aiia-kshelp-plus", "+"));
        }
        keys.children.push(Element::with_text(
            "kbd",
            "aiia-kshelp-key",
            key_label(key, mac),
        ));
    }
    let label = Element::with_text(
        "div",
        "aiia-kshelp-label",
        translated(shortcut.i18n_key, shortcut.fallback, translate),
    );
    let mut row = Element::new("div", "aiia-kshelp-row");
    row.children.push(keys);
    row.children.push(label);
    row
}

/// `_buildOverlayDom`: the overlay with its card, title, subtitle, one row for each shortcut and
/// the hint. The card takes the focus when the overlay opens, so it has `tabIndex = -1`.
pub fn overlay(mac: bool, translate: &dyn Fn(&str) -> String) -> Element {
    let title = translated(TITLE_KEY, TITLE, translate);
    let mut overlay = Element::new("div", "aiia-kshelp-overlay");
    overlay.id = Some(OVERLAY_ID);
    overlay.attrs = vec![
        ("role", "dialog".to_owned()),
        ("aria-modal", "true".to_owned()),
        ("aria-label", title.clone()),
    ];

    let mut card = Element::new("div", "aiia-kshelp-card");
    card.tab_index = Some(-1);
    card.children
        .push(Element::with_text("h2", "aiia-kshelp-title", title));
    card.children.push(Element::with_text(
        "p",
        "aiia-kshelp-subtitle",
        translated(SUBTITLE_KEY, SUBTITLE, translate),
    ));
    let mut rows = Element::new("div", "aiia-kshelp-rows");
    rows.children = SHORTCUTS
        .iter()
        .map(|shortcut| row(shortcut, mac, translate))
        .collect();
    card.children.push(rows);
    card.children.push(Element::with_text(
        "p",
        "aiia-kshelp-hint",
        translated(HINT_KEY, HINT, translate),
    ));
    overlay.children.push(card);
    overlay
}

/// `_isTypingTarget`: whether a key typed on this element goes into text. The attribute counts
/// when it is `true` or empty, in lower case only.
pub fn is_typing_target(
    tag_name: &str,
    is_content_editable: bool,
    contenteditable: Option<&str>,
) -> bool {
    let tag = tag_name.to_lowercase();
    if matches!(tag.as_str(), "input" | "textarea" | "select") {
        return true;
    }
    is_content_editable || matches!(contenteditable, Some("true" | ""))
}

/// The parts of a `keydown` event that the rules read.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Key<'a> {
    pub key: &'a str,
    pub ctrl: bool,
    pub meta: bool,
    pub alt: bool,
}

/// `_shouldTriggerHelp`: the trigger key, alone, with no text box focused. Shift is not looked
/// at, because `?` needs it on most keyboards. The focus is asked last and only for that key, so
/// a key press that cannot open the sheet does not touch the document.
pub fn should_trigger(key: &Key<'_>, typing_focus: impl FnOnce() -> bool) -> bool {
    key.key == TRIGGER_KEY && !(key.ctrl || key.meta || key.alt) && !typing_focus()
}

/// What the listener of the page does with a key.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Action {
    /// Leave the key alone.
    Nothing,
    /// Prevent the default and open the overlay.
    Show,
    /// Prevent the default and close the overlay.
    Hide,
}

/// `_onKeydown`. While the overlay is open it reacts to `Escape` only, with any modifier, and to
/// no other key, including the trigger key.
pub fn keydown_action(open: bool, key: &Key<'_>, typing_focus: impl FnOnce() -> bool) -> Action {
    if open {
        return if matches!(key.key, "Escape" | "Esc") {
            Action::Hide
        } else {
            Action::Nothing
        };
    }
    if should_trigger(key, typing_focus) {
        Action::Show
    } else {
        Action::Nothing
    }
}

/// `_onTabInOverlay`: Tab never leaves the card while the overlay is open, whatever the modifiers.
pub fn traps_tab(key: &str) -> bool {
    key == "Tab"
}

#[cfg(test)]
mod tests {
    use super::*;

    fn echo(key: &str) -> String {
        key.to_owned()
    }

    fn texts(element: &Element, out: &mut Vec<String>) {
        if let Some(text) = &element.text {
            out.push(text.clone());
        }
        for child in &element.children {
            texts(child, out);
        }
    }

    #[test]
    fn a_page_without_translations_shows_the_fallbacks() {
        let tree = overlay(false, &echo);
        let mut all = Vec::new();
        texts(&tree, &mut all);
        assert_eq!(all[0], "Keyboard shortcuts");
        assert_eq!(all[1], SUBTITLE);
        assert_eq!(all.last().map(String::as_str), Some(HINT));
        assert!(all.contains(&"Ctrl".to_owned()));
        assert!(all.contains(&"Toggle theme".to_owned()));
    }

    #[test]
    fn a_mac_shows_cmd_for_ctrl_and_nothing_else_changes() {
        let mut windows = Vec::new();
        let mut mac = Vec::new();
        texts(&overlay(false, &echo), &mut windows);
        texts(&overlay(true, &echo), &mut mac);
        assert_eq!(windows.len(), mac.len());
        for (win, mac) in windows.iter().zip(&mac) {
            assert_eq!(key_label(win, true), mac.as_str());
        }
        assert!(is_mac("MacIntel"));
        assert!(!is_mac("Win32"));
        assert!(!is_mac("mac"));
    }

    #[test]
    fn a_translation_counts_when_it_is_text_that_differs_from_the_key() {
        let cases = [
            ("Hilfe", "Hilfe"),
            ("", "fallback"),
            ("shortcuts.x", "fallback"),
        ];
        for (answer, want) in cases {
            let got = translated("shortcuts.x", "fallback", &|_| answer.to_owned());
            assert_eq!(got, want, "{answer:?}");
        }
    }

    #[test]
    fn every_row_has_a_description_and_one_key_for_each_part_of_the_combination() {
        let tree = overlay(false, &echo);
        let card = &tree.children[0];
        let rows = &card.children[2];
        assert_eq!(rows.children.len(), SHORTCUTS.len());
        for (row, shortcut) in rows.children.iter().zip(&SHORTCUTS) {
            let keys = &row.children[0];
            let kbds = keys.children.iter().filter(|el| el.tag == "kbd").count();
            let plus = keys.children.iter().filter(|el| el.tag == "span").count();
            assert_eq!(kbds, shortcut.keys.len());
            assert_eq!(plus, shortcut.keys.len() - 1);
        }
        assert_eq!(tree.id, Some(OVERLAY_ID));
        assert_eq!(card.tab_index, Some(-1));
    }

    #[test]
    fn a_text_box_is_a_tag_or_an_editable_element() {
        let cases = [
            ("input", false, None, true),
            ("TEXTAREA", false, None, true),
            ("Select", false, None, true),
            ("div", true, None, true),
            ("div", false, Some("true"), true),
            ("div", false, Some(""), true),
            ("div", false, Some("TRUE"), false),
            ("div", false, Some("false"), false),
            ("button", false, None, false),
            ("inputx", false, None, false),
        ];
        for (tag, editable, attribute, want) in cases {
            assert_eq!(
                is_typing_target(tag, editable, attribute),
                want,
                "{tag} {attribute:?}"
            );
        }
    }

    #[test]
    fn the_question_mark_opens_the_sheet_alone_and_escape_closes_it_with_any_modifier() {
        // open, key, ctrl, meta, alt, focus in a text box, want
        let cases = [
            (false, "?", false, false, false, false, Action::Show),
            (false, "?", true, false, false, false, Action::Nothing),
            (false, "?", false, true, false, false, Action::Nothing),
            (false, "?", false, false, true, false, Action::Nothing),
            (false, "?", false, false, false, true, Action::Nothing),
            (false, "Escape", false, false, false, false, Action::Nothing),
            (true, "Escape", true, true, true, true, Action::Hide),
            (true, "Esc", false, false, false, false, Action::Hide),
            (true, "?", false, false, false, false, Action::Nothing),
            (true, "a", false, false, false, false, Action::Nothing),
        ];
        for (open, text, ctrl, meta, alt, focus, want) in cases {
            let key = Key {
                key: text,
                ctrl,
                meta,
                alt,
            };
            let got = keydown_action(open, &key, || focus);
            assert_eq!(got, want, "open={open} key={text} focus={focus}");
        }
        assert!(traps_tab("Tab"));
        assert!(!traps_tab("tab"));
    }

    #[test]
    fn the_focus_is_asked_only_for_a_key_that_could_open_the_sheet() {
        let asked = std::cell::Cell::new(0);
        let ask = || {
            asked.set(asked.get() + 1);
            false
        };
        let key = |text| Key {
            key: text,
            ctrl: false,
            meta: false,
            alt: false,
        };
        keydown_action(false, &key("a"), ask);
        keydown_action(true, &key("?"), ask);
        keydown_action(
            false,
            &Key {
                ctrl: true,
                ..key("?")
            },
            ask,
        );
        assert_eq!(asked.get(), 0);
        keydown_action(false, &key("?"), ask);
        assert_eq!(asked.get(), 1);
    }
}

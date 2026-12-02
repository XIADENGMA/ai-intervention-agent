//! The shortcut registry of the page. Port of the rules in `keyboard-shortcuts.js`.
//!
//! The page keeps one registry that maps an id such as `ctrl+enter` to a callback. A shortcut
//! text is parsed into modifiers and a key, the key goes through a table of aliases, and the
//! modifiers and the key are joined in a fixed order. A key event gets the same id the same way,
//! so `Ctrl + Space` and the event of the space bar meet at `ctrl+space`.
//!
//! The registry here is generic over the action that an entry stands for, because the callbacks
//! belong to the web layer. `Registry::dispatch` says what the page does for one key event:
//! whether to prevent the default, whether to stop the propagation and which action to run. The
//! default shortcuts of the page are a table, `default_shortcuts`, and the decisions that their
//! callbacks make are small functions on plain values: `submit_may_click` and `task_switch`.
//!
//! Two sibling modules hold the other keyboard rules. `submit_mode` is the choice between
//! Ctrl+Enter and Enter for the answer box. `global` holds the page keys and the platform rules
//! that live in `app.js`.

use crate::jscompat;

pub mod global;
pub mod submit_mode;

/// The selector with which the page asks whether a modal dialog is open. A dialog counts when it
/// says `aria-modal="true"` and is neither hidden by the `hidden` attribute nor by the class
/// `hidden`. Both `keyboard-shortcuts.js` and `app.js` use this text.
pub const OPEN_MODAL_SELECTOR: &str = "[aria-modal=\"true\"]:not([hidden]):not(.hidden)";

/// The selector of the task tabs that the bracket keys walk.
pub const TASK_TAB_SELECTOR: &str = ".task-tab:not(.hidden)";

/// The class of the tab that is selected.
pub const ACTIVE_TAB_CLASS: &str = "active";

/// A key event with the fields that the rules read.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct KeyEvent {
    /// `event.key`. The empty string stands for a missing key.
    pub key: String,
    /// `event.code`.
    pub code: String,
    pub ctrl: bool,
    pub alt: bool,
    pub shift: bool,
    pub meta: bool,
    /// `event.repeat`: the key is held down.
    pub repeat: bool,
    /// `event.isComposing`: an input method is composing text.
    pub is_composing: bool,
    /// The old `event.keyCode`. It is 229 while an input method handles the key.
    pub key_code: u32,
}

/// The element that a key event came from, as far as the rules look at it.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Target {
    /// `target.tagName`. `None` when the target has no tag name, as the document has not.
    pub tag_name: Option<String>,
    /// `target.isContentEditable`.
    pub is_content_editable: bool,
}

impl Target {
    /// A field in which the user types: an input, a text area, a select or any editable element.
    ///
    /// The page upper-cases the tag name before it compares, so `input` counts too.
    pub fn is_typing_field(&self) -> bool {
        let tag = self.tag_name.as_deref().map(jscompat::to_upper_case);
        matches!(tag.as_deref(), Some("INPUT" | "TEXTAREA" | "SELECT")) || self.is_content_editable
    }
}

/// The state of a button that a shortcut may click.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ButtonState {
    /// The page has no such button.
    Missing,
    Disabled,
    Enabled,
}

impl ButtonState {
    pub fn can_click(self) -> bool {
        self == Self::Enabled
    }
}

/// The four modifier keys.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct Modifiers {
    pub ctrl: bool,
    pub alt: bool,
    pub shift: bool,
    pub meta: bool,
}

/// A shortcut text after `parseShortcut`.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct ParsedShortcut {
    pub modifiers: Modifiers,
    /// The key after the alias table, or the empty string when the text has none.
    pub key: String,
}

/// The alias table of the page. A key name in a shortcut text, in lower case, stands for the name
/// that `event.key` has.
fn key_alias(name: &str) -> Option<&'static str> {
    Some(match name {
        "esc" | "escape" => "Escape",
        "enter" | "return" => "Enter",
        "space" | "spacebar" => " ",
        "up" => "ArrowUp",
        "down" => "ArrowDown",
        "left" => "ArrowLeft",
        "right" => "ArrowRight",
        "delete" | "del" => "Delete",
        "backspace" => "Backspace",
        "tab" => "Tab",
        "home" => "Home",
        "end" => "End",
        "pageup" => "PageUp",
        "pagedown" => "PageDown",
        _ => return None,
    })
}

/// `parseShortcut`: split at `+`, trim each part and lower-case it. A part that names a modifier
/// sets it. Any other part becomes the key, and the last one wins. An empty part is a key too,
/// so `ctrl+` has the key `""`.
///
/// The old code looks the names up in plain objects. Every object inherits `constructor` and
/// `__proto__`, so those two names are truthy in the modifier table. They count as modifiers that
/// change nothing, and they never become the key.
pub fn parse_shortcut(shortcut: &str) -> ParsedShortcut {
    let lower = jscompat::to_lower_case(shortcut);
    let mut modifiers = Modifiers::default();
    let mut key = String::new();
    for raw in lower.split('+') {
        let part = jscompat::trim(raw);
        match part {
            "ctrl" => modifiers.ctrl = true,
            "alt" | "option" => modifiers.alt = true,
            "shift" => modifiers.shift = true,
            "meta" | "cmd" | "command" => modifiers.meta = true,
            "constructor" | "__proto__" => {}
            _ => key = key_alias(part).unwrap_or(part).to_owned(),
        }
    }
    ParsedShortcut { modifiers, key }
}

/// `normalizeKeyForId`: the key part of an id. Lower case, through the alias table, and the space
/// is written `space`.
///
/// A key that the page cannot receive from a keyboard, `constructor` or `__proto__`, finds an
/// inherited object in the alias table, and the id is the text of that object. The text here is
/// the one that V8 gives. No registered shortcut has such an id.
pub fn normalize_key_for_id(key: &str) -> String {
    let lower = jscompat::to_lower_case(key);
    let aliased = match lower.as_str() {
        "constructor" => "function object() { [native code] }",
        "__proto__" => "[object object]",
        other => key_alias(other).unwrap_or(other),
    };
    if aliased == " " {
        return "space".to_owned();
    }
    jscompat::to_lower_case(aliased)
}

/// `buildShortcutId`: the modifiers in the order ctrl, alt, shift, meta, then the key.
pub fn build_shortcut_id(modifiers: Modifiers, key: &str) -> String {
    let mut parts: Vec<String> = Vec::with_capacity(5);
    if modifiers.ctrl {
        parts.push("ctrl".to_owned());
    }
    if modifiers.alt {
        parts.push("alt".to_owned());
    }
    if modifiers.shift {
        parts.push("shift".to_owned());
    }
    if modifiers.meta {
        parts.push("meta".to_owned());
    }
    parts.push(normalize_key_for_id(key));
    parts.join("+")
}

/// The id that `register` and `unregister` give a shortcut text.
pub fn shortcut_text_id(shortcut: &str) -> String {
    let parsed = parse_shortcut(shortcut);
    build_shortcut_id(parsed.modifiers, &parsed.key)
}

/// `getShortcutId`: the id of a key event.
pub fn shortcut_id(event: &KeyEvent) -> String {
    let modifiers = Modifiers {
        ctrl: event.ctrl,
        alt: event.alt,
        shift: event.shift,
        meta: event.meta,
    };
    build_shortcut_id(modifiers, &event.key)
}

/// The options of a registration, after the defaults have been merged in.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Options {
    /// Call `preventDefault` when the shortcut matches. On by default.
    pub prevent_default: bool,
    /// Call `stopPropagation` when the shortcut matches.
    pub stop_propagation: bool,
    /// Work while the focus is in a text field. Off by default.
    pub allow_in_inputs: bool,
    /// Run the callback again for the repeats of a held key. Off by default.
    pub allow_repeat: bool,
}

impl Default for Options {
    fn default() -> Self {
        Self {
            prevent_default: true,
            stop_propagation: false,
            allow_in_inputs: false,
            allow_repeat: false,
        }
    }
}

/// `shouldIgnore`: a shortcut that does not work in text fields stays out of a typing target. A
/// missing target is never ignored.
pub fn should_ignore(target: Option<&Target>, options: &Options) -> bool {
    if options.allow_in_inputs {
        return false;
    }
    target.is_some_and(Target::is_typing_field)
}

/// What the page does for one key event.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Dispatch<'a, A> {
    /// The id of the event.
    pub id: String,
    pub prevent_default: bool,
    pub stop_propagation: bool,
    /// The action to run. `None` when no shortcut matched, when the target ignores it, or when it
    /// is a repeat of a held key and the entry does not take repeats. The default is still
    /// prevented in the last case.
    pub action: Option<&'a A>,
}

#[derive(Debug, Clone)]
struct Entry<A> {
    id: String,
    action: A,
    options: Options,
}

/// The registry. It keeps the entries in the order of their first registration, as a `Map` does.
#[derive(Debug, Clone)]
pub struct Registry<A> {
    entries: Vec<Entry<A>>,
}

impl<A> Default for Registry<A> {
    fn default() -> Self {
        Self {
            entries: Vec::new(),
        }
    }
}

impl<A> Registry<A> {
    pub fn new() -> Self {
        Self::default()
    }

    pub fn len(&self) -> usize {
        self.entries.len()
    }

    pub fn is_empty(&self) -> bool {
        self.entries.is_empty()
    }

    /// `register`: add the shortcut, or replace the entry with the same id and keep its place.
    /// Returns whether it replaced one, which the old code logs as a warning.
    pub fn register(&mut self, shortcut: &str, action: A, options: Options) -> bool {
        let id = shortcut_text_id(shortcut);
        match self.entries.iter_mut().find(|entry| entry.id == id) {
            Some(entry) => {
                entry.action = action;
                entry.options = options;
                true
            }
            None => {
                self.entries.push(Entry {
                    id,
                    action,
                    options,
                });
                false
            }
        }
    }

    /// `unregister`: remove the entry of the shortcut. Returns whether there was one.
    pub fn unregister(&mut self, shortcut: &str) -> bool {
        let id = shortcut_text_id(shortcut);
        match self.entries.iter().position(|entry| entry.id == id) {
            Some(index) => {
                self.entries.remove(index);
                true
            }
            None => false,
        }
    }

    /// `destroy` without the listener: remove every entry.
    pub fn clear(&mut self) {
        self.entries.clear();
    }

    /// The ids in registration order, as `getAll` lists them.
    pub fn ids(&self) -> impl Iterator<Item = &str> {
        self.entries.iter().map(|entry| entry.id.as_str())
    }

    /// The entries in registration order.
    pub fn iter(&self) -> impl Iterator<Item = (&str, &A, &Options)> {
        self.entries
            .iter()
            .map(|entry| (entry.id.as_str(), &entry.action, &entry.options))
    }

    pub fn get(&self, id: &str) -> Option<(&A, &Options)> {
        self.entries
            .iter()
            .find(|entry| entry.id == id)
            .map(|entry| (&entry.action, &entry.options))
    }

    /// `handleKeydown`.
    ///
    /// Nothing happens when no entry has the id of the event, or when the target is a typing
    /// field and the entry does not work there. Otherwise the default is prevented and the
    /// propagation stopped as the entry says. A held key does not run the action again unless the
    /// entry takes repeats, but the default is prevented for each repeat, so that a held key does
    /// not type or trigger the browser's own shortcut.
    pub fn dispatch<'a>(&'a self, event: &KeyEvent, target: Option<&Target>) -> Dispatch<'a, A> {
        let id = shortcut_id(event);
        let nothing = |id: String| Dispatch {
            id,
            prevent_default: false,
            stop_propagation: false,
            action: None,
        };
        let Some(entry) = self.entries.iter().find(|entry| entry.id == id) else {
            return nothing(id);
        };
        if should_ignore(target, &entry.options) {
            return nothing(id);
        }
        let run = !event.repeat || entry.options.allow_repeat;
        Dispatch {
            id,
            prevent_default: entry.options.prevent_default,
            stop_propagation: entry.options.stop_propagation,
            action: run.then_some(&entry.action),
        }
    }
}

/// What a default shortcut of the page does.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum DefaultAction {
    /// Escape: close the image preview when it shows.
    CloseImageModal,
    /// Ctrl or Cmd with Enter: click the submit button.
    Submit,
    /// Ctrl or Cmd with `/`: show the help.
    ShowHelp,
    /// Ctrl or Cmd with `,`: click the settings button.
    OpenSettings,
    /// `t`: toggle the theme.
    ToggleTheme,
    /// `]`: the next task tab.
    NextTask,
    /// `[`: the previous task tab.
    PrevTask,
}

impl DefaultAction {
    /// The step of a task shortcut: 1 for the next tab, -1 for the previous one.
    pub fn task_step(self) -> Option<i32> {
        match self {
            Self::NextTask => Some(1),
            Self::PrevTask => Some(-1),
            _ => None,
        }
    }
}

/// One entry of the table that `registerDefaults` writes.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct DefaultShortcut {
    pub shortcut: String,
    pub action: DefaultAction,
    pub options: Options,
}

/// `navigator.platform.includes('Mac')`. The test is case sensitive, as in the old code.
pub fn is_mac_platform(platform: &str) -> bool {
    platform.contains("Mac")
}

/// The name of the modifier that the help shows: `⌘` on a Mac and `Ctrl` elsewhere.
pub fn help_modifier(is_mac: bool) -> &'static str {
    if is_mac { "⌘" } else { "Ctrl" }
}

/// `registerDefaults`: the shortcuts that the page registers, in the order that it registers
/// them. Submit, help and settings use `meta` on a Mac and `ctrl` elsewhere. The bracket keys are
/// also registered with `alt+` and `ctrl+alt+` for the layouts that need Option or AltGr to type
/// a bracket, and they do not prevent the default.
pub fn default_shortcuts(is_mac: bool) -> Vec<DefaultShortcut> {
    let modifier = if is_mac { "meta" } else { "ctrl" };
    let plain = Options::default();
    let in_inputs = Options {
        allow_in_inputs: true,
        ..plain
    };
    let brackets = Options {
        prevent_default: false,
        ..plain
    };
    let mut table = vec![
        DefaultShortcut {
            shortcut: "escape".to_owned(),
            action: DefaultAction::CloseImageModal,
            options: plain,
        },
        DefaultShortcut {
            shortcut: format!("{modifier}+enter"),
            action: DefaultAction::Submit,
            options: in_inputs,
        },
        DefaultShortcut {
            shortcut: format!("{modifier}+/"),
            action: DefaultAction::ShowHelp,
            options: in_inputs,
        },
        DefaultShortcut {
            shortcut: format!("{modifier}+,"),
            action: DefaultAction::OpenSettings,
            options: plain,
        },
        DefaultShortcut {
            shortcut: "t".to_owned(),
            action: DefaultAction::ToggleTheme,
            options: plain,
        },
    ];
    for prefix in ["", "alt+", "ctrl+alt+"] {
        table.push(DefaultShortcut {
            shortcut: format!("{prefix}]"),
            action: DefaultAction::NextTask,
            options: brackets,
        });
        table.push(DefaultShortcut {
            shortcut: format!("{prefix}["),
            action: DefaultAction::PrevTask,
            options: brackets,
        });
    }
    table
}

impl Registry<DefaultAction> {
    /// A registry that holds the default shortcuts, as `init` leaves it.
    pub fn with_defaults(is_mac: bool) -> Self {
        let mut registry = Self::new();
        registry.register_defaults(is_mac);
        registry
    }

    /// `registerDefaults`.
    pub fn register_defaults(&mut self, is_mac: bool) {
        for entry in default_shortcuts(is_mac) {
            self.register(&entry.shortcut, entry.action, entry.options);
        }
    }
}

/// The callback of the submit shortcut: click the submit button when the key is not a repeat, no
/// modal dialog is open and the button exists and is enabled.
pub fn submit_may_click(repeat: bool, modal_open: bool, button: ButtonState) -> bool {
    !repeat && !modal_open && button.can_click()
}

/// `getActiveTaskTabIndex`: the index of the first tab that has the class `active`.
pub fn active_tab_index(tabs: &[bool]) -> Option<usize> {
    tabs.iter().position(|active| *active)
}

/// The callback of a bracket key. `tabs` says for each visible task tab whether it is the
/// active one, and `step` is 1 or -1. The result is the index of the tab to click, and the page
/// prevents the default before it clicks. A single tab, or an open modal dialog, leaves the key
/// alone. With no active tab, the next key picks the first tab and the previous key the one
/// before the last.
pub fn task_switch(step: i32, modal_open: bool, tabs: &[bool]) -> Option<usize> {
    if modal_open || tabs.len() <= 1 {
        return None;
    }
    let len = i64::try_from(tabs.len()).ok()?;
    let current = active_tab_index(tabs).map_or(Ok(-1), i64::try_from).ok()?;
    let next = (current + i64::from(step) + len) % len;
    usize::try_from(next).ok()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn press(key: &str) -> KeyEvent {
        KeyEvent {
            key: key.to_owned(),
            ..KeyEvent::default()
        }
    }

    #[test]
    fn a_shortcut_text_and_its_event_meet_at_one_id() {
        assert_eq!(
            shortcut_text_id(" CTRL + Shift + SPACE "),
            "ctrl+shift+space"
        );
        let event = KeyEvent {
            ctrl: true,
            shift: true,
            ..press(" ")
        };
        assert_eq!(shortcut_id(&event), "ctrl+shift+space");
    }

    #[test]
    fn the_last_key_of_a_text_wins_and_a_trailing_plus_leaves_an_empty_key() {
        assert_eq!(shortcut_text_id("ctrl + x + enter"), "ctrl+enter");
        assert_eq!(shortcut_text_id("ctrl+"), "ctrl+");
    }

    #[test]
    fn inherited_names_are_modifiers_that_mean_nothing() {
        assert_eq!(shortcut_text_id("constructor+a"), "a");
        assert_eq!(shortcut_text_id("ctrl+__proto__"), "ctrl+");
    }

    #[test]
    fn the_registry_keeps_the_first_place_when_an_entry_is_replaced() {
        let mut registry = Registry::new();
        assert!(!registry.register("a", 1, Options::default()));
        assert!(!registry.register("b", 2, Options::default()));
        assert!(registry.register("A", 3, Options::default()));
        assert_eq!(registry.ids().collect::<Vec<_>>(), ["a", "b"]);
        assert_eq!(registry.get("a").map(|(action, _)| *action), Some(3));
    }

    #[test]
    fn a_held_key_is_prevented_but_does_not_run_the_action() {
        let mut registry = Registry::new();
        registry.register("x", (), Options::default());
        let mut event = press("x");
        assert!(registry.dispatch(&event, None).action.is_some());
        event.repeat = true;
        let held = registry.dispatch(&event, None);
        assert!(held.prevent_default);
        assert!(held.action.is_none());
    }

    #[test]
    fn a_text_field_keeps_a_plain_shortcut_to_itself() {
        let mut registry = Registry::new();
        registry.register("x", (), Options::default());
        registry.register(
            "y",
            (),
            Options {
                allow_in_inputs: true,
                ..Options::default()
            },
        );
        let field = Target {
            tag_name: Some("textarea".to_owned()),
            is_content_editable: false,
        };
        let blocked = registry.dispatch(&press("x"), Some(&field));
        assert!(blocked.action.is_none() && !blocked.prevent_default);
        assert!(
            registry
                .dispatch(&press("y"), Some(&field))
                .action
                .is_some()
        );
    }

    #[test]
    fn the_default_table_lists_eleven_shortcuts() {
        let ids: Vec<String> = default_shortcuts(true)
            .iter()
            .map(|entry| shortcut_text_id(&entry.shortcut))
            .collect();
        assert_eq!(
            ids,
            [
                "escape",
                "meta+enter",
                "meta+/",
                "meta+,",
                "t",
                "]",
                "[",
                "alt+]",
                "alt+[",
                "ctrl+alt+]",
                "ctrl+alt+["
            ]
        );
    }

    #[test]
    fn the_bracket_keys_wrap_around() {
        let tabs = [false, true, false];
        assert_eq!(task_switch(1, false, &tabs), Some(2));
        assert_eq!(task_switch(-1, false, &tabs), Some(0));
        assert_eq!(task_switch(-1, false, &[true, false, false]), Some(2));
        assert_eq!(task_switch(1, false, &[false, false, false]), Some(0));
        assert_eq!(task_switch(-1, false, &[false, false, false]), Some(1));
        assert_eq!(task_switch(1, false, &[true]), None);
        assert_eq!(task_switch(1, true, &tabs), None);
    }
}

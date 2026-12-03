//! "Insert code": the code fence, the insertion into the answer box, the clipboard read with its
//! fallback, and the paste dialog. Port of `insertCodeFromClipboard` and the functions around it
//! in `app.js`.
//!
//! The reader asks for a code block (a button, or Alt+C). The page reads the clipboard and puts
//! the text into the answer box as a fenced block. The browser may take its time (Chrome asks for
//! leave, Safari shows a Paste button) or refuse. After 1.5 s, or on a refusal, a dialog opens in
//! which the reader pastes the code by hand. A read that finishes after the dialog opened fills
//! the dialog if the reader has not typed in it.
//!
//! The rules are pure functions ([`build_markdown_code_fence`], [`plan_insert`],
//! [`failure_hint_key`], [`inert_targets`]). The order of events is [`CodePaste`], which runs on
//! the page through [`PastePage`]. The page layer owns the timers, the listener and the clipboard
//! call. It starts the clipboard read in the click handler, before the first `await`, because
//! Safari wants the call to come from the gesture.

use std::cell::{Cell, RefCell};
use std::rc::Rc;

use crate::jscompat;

/// How long the page waits for the clipboard before it opens the dialog.
pub const READ_TIMEOUT_MS: u32 = 1500;

pub const HINT_HTTP: &str = "status.clipboardHttp";
pub const HINT_DENIED: &str = "status.clipboardDenied";
pub const HINT_EMPTY: &str = "status.clipboardEmpty";
pub const HINT_TIMEOUT: &str = "status.clipboardTimeout";
pub const HINT_NO_TEXT: &str = "status.clipboardNoText";
pub const HINT_DEFAULT: &str = "status.clipboardDefault";

/// `String(text).replace(/\r\n?/g, "\n")`: a line break of any kind becomes `\n`.
fn normalize_newlines(text: &str) -> String {
    let mut out = String::with_capacity(text.len());
    let mut chars = text.chars().peekable();
    while let Some(c) = chars.next() {
        if c == '\r' {
            if chars.peek() == Some(&'\n') {
                chars.next();
            }
            out.push('\n');
        } else {
            out.push(c);
        }
    }
    out
}

/// The longest run of backticks in the text.
fn longest_backtick_run(text: &str) -> usize {
    let mut longest = 0;
    let mut run = 0;
    for c in text.chars() {
        if c == '`' {
            run += 1;
            longest = longest.max(run);
        } else {
            run = 0;
        }
    }
    longest
}

/// `buildMarkdownCodeFence(text, lang)`: the text as a fenced code block, or `None` when the text
/// is blank. The fence is three backticks, or one more than the longest run in the code, so that
/// the code cannot close it. Line breaks become `\n`, and the block ends with one. An empty `lang`
/// leaves the info string out.
pub fn build_markdown_code_fence(text: &str, lang: &str) -> Option<String> {
    let normalized = normalize_newlines(text);
    if jscompat::trim(&normalized).is_empty() {
        return None;
    }
    let fence = "`".repeat(std::cmp::max(3, longest_backtick_run(&normalized) + 1));
    let head = if lang.is_empty() {
        fence.clone()
    } else {
        format!("{fence}{lang}")
    };
    let body = if normalized.ends_with('\n') {
        normalized
    } else {
        format!("{normalized}\n")
    };
    Some(format!("{head}\n{body}{fence}\n"))
}

/// What the answer box says about the place of the caret. The page reads it from the box: the
/// caret in UTF-16 units (`selectionStart || 0`), and three facts about the text around it.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct AnswerCursor {
    pub cursor: usize,
    /// `textBefore.endsWith("\n")`.
    pub before_ends_with_newline: bool,
    /// `textAfter.length`, in UTF-16 units.
    pub after_len: usize,
    /// `textAfter.startsWith("\n")`.
    pub after_starts_with_newline: bool,
}

/// What goes into the answer box: the fenced block, with a line break before it when the text
/// before the caret does not end with one, and one after it when text follows that does not begin
/// with one.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct InsertPlan {
    pub leading_newline: bool,
    pub trailing_newline: bool,
    pub fence: String,
    /// The caret that the box had.
    pub cursor: usize,
}

impl InsertPlan {
    /// The text to put in at the caret.
    pub fn block(&self) -> String {
        format!(
            "{}{}{}",
            if self.leading_newline { "\n" } else { "" },
            self.fence,
            if self.trailing_newline { "\n" } else { "" }
        )
    }

    /// Where the caret goes: after the block, in UTF-16 units.
    pub fn new_cursor(&self) -> usize {
        self.cursor + jscompat::utf16_len(&self.block())
    }
}

/// The plan of `insertCodeBlockIntoFeedbackTextarea(text)`, or `None` when there is nothing to
/// insert (the text is blank).
pub fn plan_insert(text: &str, at: &AnswerCursor) -> Option<InsertPlan> {
    let fence = build_markdown_code_fence(text, "")?;
    Some(InsertPlan {
        leading_newline: at.cursor > 0 && !at.before_ends_with_newline,
        trailing_newline: at.after_len > 0 && !at.after_starts_with_newline,
        fence,
        cursor: at.cursor,
    })
}

/// A failed clipboard read, as the page knows it: the `name` and the `message` of the error.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ReadFailure {
    pub name: String,
    pub message: String,
}

impl ReadFailure {
    pub fn new(name: impl Into<String>, message: impl Into<String>) -> Self {
        Self {
            name: name.into(),
            message: message.into(),
        }
    }

    /// `new Error("ClipboardReadTimeout")`: the read took longer than 1.5 s.
    pub fn timeout() -> Self {
        Self::new("Error", "ClipboardReadTimeout")
    }

    /// `new Error("ClipboardEmpty")`: the read gave no text.
    pub fn empty() -> Self {
        Self::new("Error", "ClipboardEmpty")
    }
}

/// The key of the sentence that tells the reader why the dialog opened: `getClipboardFailureHint`.
pub fn failure_hint_key(secure_context: bool, error: Option<&ReadFailure>) -> &'static str {
    if !secure_context {
        return HINT_HTTP;
    }
    let Some(error) = error else {
        return HINT_DEFAULT;
    };
    match (error.name.as_str(), error.message.as_str()) {
        ("NotAllowedError", _) => HINT_DENIED,
        ("NotFoundError", _) => HINT_EMPTY,
        ("Error", "ClipboardReadTimeout") => HINT_TIMEOUT,
        ("Error", "ClipboardEmpty") => HINT_NO_TEXT,
        _ => HINT_DEFAULT,
    }
}

/// The tree of the page, as the walk that makes the rest of the page inert needs it.
pub trait Tree {
    type Node: Clone + PartialEq;
    /// `document.querySelector(".container")`.
    fn container(&self) -> Option<Self::Node>;
    /// `ancestor.contains(node)`. A node contains itself.
    fn contains(&self, ancestor: &Self::Node, node: &Self::Node) -> bool;
    /// `node.parentElement`.
    fn parent(&self, node: &Self::Node) -> Option<Self::Node>;
    /// `node.children`.
    fn children(&self, node: &Self::Node) -> Vec<Self::Node>;
}

/// `_setContainerSiblingsInert`: the elements that become inert while a dialog is open, in the
/// order that the old code set them. These are the siblings of the dialog and of each of its
/// ancestors, up to the container. A dialog outside the container makes every child of the
/// container inert.
pub fn inert_targets<T: Tree>(tree: &T, modal: Option<&T::Node>) -> Vec<T::Node> {
    let Some(container) = tree.container() else {
        return Vec::new();
    };
    let mut out = Vec::new();
    let inside = modal.filter(|modal| tree.contains(&container, modal));
    let Some(modal) = inside else {
        for child in tree.children(&container) {
            if Some(&child) == modal {
                continue;
            }
            out.push(child);
        }
        return out;
    };
    let mut node = modal.clone();
    while node != container {
        let Some(parent) = tree.parent(&node) else {
            break;
        };
        for sibling in tree.children(&parent) {
            if sibling != node {
                out.push(sibling);
            }
        }
        node = parent;
    }
    out
}

/// The state of a key press that the dialog looks at.
#[derive(Debug, Clone, Copy)]
pub struct KeyFacts<'a> {
    pub key: &'a str,
    /// `event.keyCode`. Safari gives 229 right after a composition ends.
    pub key_code: u32,
    pub is_composing: bool,
    pub meta: bool,
    pub ctrl: bool,
    pub repeat: bool,
}

/// What the page layer does after the dialog has looked at a key.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct KeyOutcome {
    /// Stop the default action of the key.
    pub prevent_default: bool,
    /// Hand the key to the focus trap of the dialog, which keeps Tab inside it.
    pub trap_tab: bool,
}

/// What the dialog needs from the page.
pub trait PastePage {
    /// An element that can hold the focus, as the page layer names it.
    type El: Clone;

    /// `t(key)`.
    fn translate(&self, key: &str) -> String;
    /// `showStatus(text, "error")`.
    fn show_error(&self, text: &str);
    /// `showStatus(text, "success")`.
    fn show_success(&self, text: &str);
    /// `console.error("Clipboard read failed:", error)`.
    fn log_read_failure(&self, failure: &ReadFailure);

    /// `window.isSecureContext`.
    fn is_secure_context(&self) -> bool;
    /// `navigator.clipboard && typeof navigator.clipboard.readText === "function"`.
    fn clipboard_can_read(&self) -> bool;
    /// `detectPlatform() === "mac"`: the platform key is Cmd and not Ctrl.
    fn platform_key_is_meta(&self) -> bool;

    /// The panel exists.
    fn has_panel(&self) -> bool;
    /// The panel and its text area both exist.
    fn has_dialog(&self) -> bool;
    /// The panel has the class `show`.
    fn dialog_is_open(&self) -> bool;
    /// Take `hidden` off the panel and put `show` on it.
    fn show_dialog(&self);
    /// Take `show` off the panel and put `hidden` on it.
    fn hide_dialog(&self);
    /// The text of the dialog's text area. Empty when there is none.
    fn dialog_text(&self) -> String;
    /// Set the text of the dialog's text area. Nothing when there is none.
    fn set_dialog_text(&self, text: &str);
    /// Write the sentence of the hint: the key in `data-i18n` and the text. Nothing when the page
    /// has no hint element.
    fn set_hint(&self, key: &str, text: &str);
    /// Make what is behind the dialog inert, or let it be used again.
    fn set_background_inert(&self, on: bool);
    /// Focus the text area of the dialog without scrolling. False when the focus did not move.
    fn focus_dialog_textarea(&self) -> bool;

    /// `document.activeElement`.
    fn active_element(&self) -> Option<Self::El>;
    /// `document.contains(element)`.
    fn is_in_document(&self, element: &Self::El) -> bool;
    /// Focus the element without scrolling. False when the focus did not move.
    fn focus_element(&self, element: &Self::El) -> bool;
    /// Focus the answer box without scrolling. False when there is none.
    fn focus_answer(&self) -> bool;

    /// The answer box with its caret, or `None` when there is no box.
    fn answer_cursor(&self) -> Option<AnswerCursor>;
    /// Put the block in the answer box, in this order: set the text, set the caret after the
    /// block, focus the box, and dispatch a bubbling `input` event.
    fn insert_into_answer(&self, plan: &InsertPlan);

    /// Start the timer of the clipboard read. When it runs out, the page layer calls
    /// [`CodePaste::on_read_timeout`] with the same read.
    fn start_read_timer(&self, read: &Read, ms: u32);
    /// Stop that timer, if it runs.
    fn cancel_read_timer(&self, read: &Read);
    /// Start the zero timer that moves the focus into the dialog after it is shown.
    fn start_focus_timer(&self);
    /// Stop that timer, if it runs.
    fn cancel_focus_timer(&self);
    /// Listen on the document for `keydown`, or stop.
    fn set_keydown_listener(&self, on: bool);
}

/// One clipboard read that is under way.
#[derive(Debug, Clone)]
pub struct Read {
    id: u64,
    finished: Rc<Cell<bool>>,
}

impl Read {
    pub fn id(&self) -> u64 {
        self.id
    }

    pub fn is_finished(&self) -> bool {
        self.finished.get()
    }
}

/// The insert-code flow on a page.
pub struct CodePaste<P: PastePage> {
    page: P,
    /// The element that had the focus when the dialog opened, which gets it back on close.
    previous: RefCell<Option<P::El>>,
    keydown_wired: Cell<bool>,
    next_read: Cell<u64>,
}

impl<P: PastePage> CodePaste<P> {
    pub fn new(page: P) -> Self {
        Self {
            page,
            previous: RefCell::new(None),
            keydown_wired: Cell::new(false),
            next_read: Cell::new(1),
        }
    }

    pub fn page(&self) -> &P {
        &self.page
    }

    /// `insertCodeFromClipboard()`, up to the call of the clipboard. Starts the timer. When the
    /// page cannot read the clipboard, the dialog opens at once and the answer is `None`.
    /// Otherwise the page layer makes the call, in the same turn, and reports the outcome with
    /// [`CodePaste::on_read_result`]. The timer reports with [`CodePaste::on_read_timeout`].
    pub fn begin_read(&self) -> Option<Read> {
        let id = self.next_read.get();
        self.next_read.set(id + 1);
        let read = Read {
            id,
            finished: Rc::new(Cell::new(false)),
        };
        self.page.start_read_timer(&read, READ_TIMEOUT_MS);
        if !self.page.clipboard_can_read() {
            self.finish(&read);
            self.open_dialog(None);
            return None;
        }
        Some(read)
    }

    fn finish(&self, read: &Read) {
        read.finished.set(true);
        self.page.cancel_read_timer(read);
    }

    /// The timer of the read ran out.
    pub fn on_read_timeout(&self, read: &Read) {
        if read.finished.get() {
            return;
        }
        self.finish(read);
        self.open_dialog(Some(&ReadFailure::timeout()));
    }

    /// The read ended: with the text, or with the failure.
    pub fn on_read_result(&self, read: &Read, result: Result<String, ReadFailure>) {
        match result {
            Ok(text) => {
                if read.finished.get() {
                    // The dialog opened while the browser still waited for the reader (the
                    // permission prompt of Chrome, the Paste button of Safari). What was read
                    // once they agreed goes into the dialog instead of being dropped.
                    self.fill_dialog_if_empty(&text);
                    return;
                }
                self.finish(read);
                if jscompat::trim(&text).is_empty() {
                    self.open_dialog(Some(&ReadFailure::empty()));
                    return;
                }
                self.insert_code_block(&text);
                let message = self.page.translate("status.codeInserted");
                self.page.show_success(&message);
            }
            Err(failure) => {
                if read.finished.get() {
                    return;
                }
                self.finish(read);
                self.page.log_read_failure(&failure);
                self.open_dialog(Some(&failure));
            }
        }
    }

    /// Only an open dialog that the reader has not written in is filled.
    fn fill_dialog_if_empty(&self, text: &str) {
        if jscompat::trim(text).is_empty() {
            return;
        }
        if !self.page.has_dialog() || !self.page.dialog_is_open() {
            return;
        }
        if !self.page.dialog_text().is_empty() {
            return;
        }
        self.page.set_dialog_text(text);
    }

    /// `insertCodeBlockIntoFeedbackTextarea(text)`.
    pub fn insert_code_block(&self, text: &str) {
        let Some(at) = self.page.answer_cursor() else {
            return;
        };
        let Some(plan) = plan_insert(text, &at) else {
            return;
        };
        self.page.insert_into_answer(&plan);
    }

    /// `openCodePasteModal(error)`.
    pub fn open_dialog(&self, error: Option<&ReadFailure>) {
        if !self.page.has_dialog() {
            let message = self.page.translate("status.clipboardFailed");
            self.page.show_error(&message);
            return;
        }
        if !self.page.dialog_is_open() {
            *self.previous.borrow_mut() = self.page.active_element();
        }
        let key = failure_hint_key(self.page.is_secure_context(), error);
        let text = self.page.translate(key);
        self.page.set_hint(key, &text);
        self.page.set_dialog_text("");
        self.page.show_dialog();
        self.page.set_background_inert(true);
        self.page.cancel_focus_timer();
        self.page.start_focus_timer();
        self.install_keydown();
    }

    /// The zero timer ran: put the focus in the text area, if the dialog is still open.
    pub fn on_focus_timer(&self) {
        if !self.page.dialog_is_open() {
            return;
        }
        self.page.focus_dialog_textarea();
    }

    /// `closeCodePasteModal()`.
    pub fn close_dialog(&self) {
        self.page.cancel_focus_timer();
        if !self.page.has_panel() {
            self.remove_keydown();
            *self.previous.borrow_mut() = None;
            return;
        }
        self.page.hide_dialog();
        self.page.set_background_inert(false);
        self.page.set_dialog_text("");
        self.remove_keydown();
        let previous = self.previous.borrow_mut().take();
        if let Some(previous) = previous
            && self.page.is_in_document(&previous)
            && self.page.focus_element(&previous)
        {
            return;
        }
        self.page.focus_answer();
    }

    fn install_keydown(&self) {
        if self.keydown_wired.get() {
            return;
        }
        self.page.set_keydown_listener(true);
        self.keydown_wired.set(true);
    }

    fn remove_keydown(&self) {
        if !self.keydown_wired.get() {
            return;
        }
        self.page.set_keydown_listener(false);
        self.keydown_wired.set(false);
    }

    /// `handleCodePasteModalKeydown(event)`. A key that an input method is using (Escape cancels
    /// its composition, Tab moves among its candidates) is not for the dialog. The code may carry
    /// comments in Chinese. Cmd or Ctrl and Enter say "done", as the Insert button does, and a
    /// held key inserts once.
    pub fn on_keydown(&self, event: &KeyFacts<'_>) -> KeyOutcome {
        let ignored = KeyOutcome {
            prevent_default: false,
            trap_tab: false,
        };
        if event.is_composing || event.key_code == 229 {
            return ignored;
        }
        if event.key == "Escape" {
            self.close_dialog();
            return ignored;
        }
        if event.key == "Enter" {
            let platform_key = if self.page.platform_key_is_meta() {
                event.meta
            } else {
                event.ctrl
            };
            if platform_key {
                if !event.repeat {
                    self.on_insert_click();
                }
                return KeyOutcome {
                    prevent_default: true,
                    trap_tab: false,
                };
            }
        }
        KeyOutcome {
            prevent_default: false,
            trap_tab: true,
        }
    }

    /// `handleCodePasteInsertClick()`: true when the code went into the answer box.
    pub fn on_insert_click(&self) -> bool {
        let text = self.page.dialog_text();
        if jscompat::trim(&text).is_empty() {
            let message = self.page.translate("status.enterCode");
            self.page.show_error(&message);
            return false;
        }
        self.insert_code_block(&text);
        self.close_dialog();
        true
    }

    /// `handleCodePasteBackdropClick(event)`: a click on the panel itself, and not on what is in
    /// it, closes the dialog.
    pub fn on_backdrop_click(&self, target_is_panel: bool) {
        if target_is_panel {
            self.close_dialog();
        }
    }
}

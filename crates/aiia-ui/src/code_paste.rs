//! The insert-code dialog on the page (F-025).
//!
//! The flow is in [`aiia_ui_core::code_paste`], which replays a recording of `app.js`: read the
//! clipboard, wrap the text in a fenced block that is longer than any run of backticks in it, and
//! put the block in the answer box at the caret. When the browser refuses the read, a dialog with
//! a text area opens and the reviewer pastes by hand. This file is the page under that flow: the
//! panel, its text area and hint, the answer box, the timers, the key listener, and the walk that
//! makes the rest of the page inert while the dialog is open.
//!
//! The button of the answer box and the four controls of the dialog are bound here. The key Alt+C
//! belongs to S4, which starts the same flow through the [`CodeInsert`] seam.
//!
//! The call of the clipboard starts inside the click handler, before the first `await`, because
//! Safari lets a read through only then. The listener on `document` for `keydown` is installed
//! once and does nothing while the dialog is closed. The old page adds it when the dialog opens and
//! removes it when it closes. The effect is the same, and the guard is never dropped from inside
//! its own callback, which the Escape key would otherwise do.

use std::cell::{Cell, RefCell};
use std::rc::{Rc, Weak};

use aiia_ui_core::code_paste::{
    AnswerCursor, CodePaste, InsertPlan, KeyFacts, PastePage, Read, ReadFailure, Tree,
    inert_targets,
};
use aiia_ui_core::shortcuts::global::detect_platform;
use aiia_ui_core::status::StatusKind;
use aiia_ui_web::clipboard_read;
use aiia_ui_web::dom;
use aiia_ui_web::els::Els;
use aiia_ui_web::events;
use aiia_ui_web::focus;
use aiia_ui_web::timers::TimerToken;
use js_sys::{JsString, Reflect};
use wasm_bindgen::prelude::*;
use web_sys::{Element, EventTarget, HtmlElement, KeyboardEvent, MouseEvent, Node, console};

use crate::app_ctx::AppCtx;
use crate::boot;
use crate::listen;
use crate::seams::CodeInsert;

/// The tree of the page, for the walk that sets `inert`.
struct WebTree;

impl Tree for WebTree {
    type Node = Element;

    fn container(&self) -> Option<Element> {
        dom::query::<Element>(".container")
    }

    fn contains(&self, ancestor: &Element, node: &Element) -> bool {
        ancestor.contains(Some(as_node(node)))
    }

    fn parent(&self, node: &Element) -> Option<Element> {
        node.parent_element()
    }

    fn children(&self, node: &Element) -> Vec<Element> {
        let list = node.children();
        (0..list.length())
            .filter_map(|index| list.item(index))
            .collect()
    }
}

fn as_node(element: &Element) -> &Node {
    element.as_ref()
}

/// `textarea.value` as the string that the browser holds. A string of the browser can carry a
/// lone surrogate, which a Rust `String` cannot, so the splice below works on this value.
fn value_of(textarea: &web_sys::HtmlTextAreaElement) -> JsString {
    Reflect::get(textarea, &JsValue::from_str("value"))
        .ok()
        .and_then(|value| value.dyn_into::<JsString>().ok())
        .unwrap_or_else(|| JsString::from(""))
}

/// The page under the flow.
pub struct WebPastePage {
    ctx: AppCtx,
    els: Rc<Els>,
    /// The flow that owns this page. The timers call it back through this link.
    me: RefCell<Weak<CodePaste<WebPastePage>>>,
    /// The timer of each read that is under way, by the id of the read.
    read_timers: RefCell<Vec<(u64, TimerToken)>>,
    /// Timers that have run out and whose read ended in their own callback. They are dropped at
    /// the start of the next read, when no timer callback is running.
    spent: RefCell<Vec<TimerToken>>,
    /// The read whose timer callback is running.
    firing: Cell<Option<u64>>,
    focus_timer: RefCell<Option<TimerToken>>,
    /// The dialog is open, so the key listener has work to do.
    armed: Cell<bool>,
}

impl WebPastePage {
    fn new(ctx: AppCtx) -> Self {
        Self {
            els: ctx.els(),
            ctx,
            me: RefCell::new(Weak::new()),
            read_timers: RefCell::new(Vec::new()),
            spent: RefCell::new(Vec::new()),
            firing: Cell::new(None),
            focus_timer: RefCell::new(None),
            armed: Cell::new(false),
        }
    }

    fn panel(&self) -> &HtmlElement {
        &self.els.code_paste_panel
    }

    fn flow(&self) -> Weak<CodePaste<WebPastePage>> {
        self.me.borrow().clone()
    }

    fn status(&self, text: &str, kind: StatusKind) {
        self.ctx.seams().status.status(text, kind);
    }
}

impl PastePage for WebPastePage {
    type El = Element;

    fn translate(&self, key: &str) -> String {
        self.ctx.seams().translate.t(key, None)
    }

    fn show_error(&self, text: &str) {
        self.status(text, StatusKind::Error);
    }

    fn show_success(&self, text: &str) {
        self.status(text, StatusKind::Success);
    }

    fn log_read_failure(&self, failure: &ReadFailure) {
        // The old line logs the error object. The page has only its name and message here.
        console::error_2(
            &JsValue::from_str("Clipboard read failed:"),
            &JsValue::from_str(&format!("{}: {}", failure.name, failure.message)),
        );
    }

    fn is_secure_context(&self) -> bool {
        clipboard_read::is_secure_context()
    }

    fn clipboard_can_read(&self) -> bool {
        clipboard_read::can_read()
    }

    fn platform_key_is_meta(&self) -> bool {
        let Ok(window) = dom::window() else {
            return false;
        };
        let navigator = window.navigator();
        let platform = navigator.platform().unwrap_or_default();
        let agent = navigator.user_agent().unwrap_or_default();
        detect_platform(&platform, &agent).is_mac()
    }

    fn has_panel(&self) -> bool {
        true
    }

    fn has_dialog(&self) -> bool {
        true
    }

    fn dialog_is_open(&self) -> bool {
        dom::has_class(self.panel(), "show")
    }

    fn show_dialog(&self) {
        dom::remove_class(self.panel(), "hidden");
        dom::add_class(self.panel(), "show");
    }

    fn hide_dialog(&self) {
        dom::remove_class(self.panel(), "show");
        dom::add_class(self.panel(), "hidden");
    }

    fn dialog_text(&self) -> String {
        self.els.code_paste_textarea.value()
    }

    fn set_dialog_text(&self, text: &str) {
        self.els.code_paste_textarea.set_value(text);
    }

    fn set_hint(&self, key: &str, text: &str) {
        let hint = &self.els.code_paste_hint;
        dom::set_attr(hint, "data-i18n", key);
        dom::set_text(hint, text);
    }

    fn set_background_inert(&self, on: bool) {
        let panel: Element = self.panel().clone().into();
        for target in inert_targets(&WebTree, Some(&panel)) {
            if on {
                dom::set_attr(&target, "inert", "");
            } else {
                dom::remove_attr(&target, "inert");
            }
        }
    }

    fn focus_dialog_textarea(&self) -> bool {
        let panel: &Element = self.panel();
        let textarea: &Element = &self.els.code_paste_textarea;
        let Ok(document) = dom::document() else {
            return false;
        };
        if !document.contains(Some(as_node(panel))) || !document.contains(Some(as_node(textarea))) {
            return false;
        }
        if !panel.contains(Some(as_node(textarea))) {
            return false;
        }
        focus::focus_without_scroll(textarea)
    }

    fn active_element(&self) -> Option<Element> {
        dom::document().ok()?.active_element()
    }

    fn is_in_document(&self, element: &Element) -> bool {
        dom::document().is_ok_and(|document| document.contains(Some(as_node(element))))
    }

    fn focus_element(&self, element: &Element) -> bool {
        focus::focus_without_scroll(element)
    }

    fn focus_answer(&self) -> bool {
        focus::focus_without_scroll(&self.els.feedback_text)
    }

    fn answer_cursor(&self) -> Option<AnswerCursor> {
        let textarea = &self.els.feedback_text;
        let value = value_of(textarea);
        let length = value.length();
        let cursor = textarea
            .selection_start()
            .ok()
            .flatten()
            .unwrap_or(0)
            .min(length);
        let newline = |index: u32| value.char_code_at(index) == 10.0;
        Some(AnswerCursor {
            cursor: cursor as usize,
            before_ends_with_newline: cursor > 0 && newline(cursor - 1),
            after_len: (length - cursor) as usize,
            after_starts_with_newline: length > cursor && newline(cursor),
        })
    }

    fn insert_into_answer(&self, plan: &InsertPlan) {
        let textarea = &self.els.feedback_text;
        let value = value_of(textarea);
        let cursor = plan.cursor as u32;
        let before = value.substring(0, cursor);
        let after = value.substring(cursor, value.length());
        let joined = before
            .concat(&JsValue::from_str(&plan.block()))
            .concat(&after);
        let _ = Reflect::set(textarea, &JsValue::from_str("value"), &joined);
        let caret = plan.new_cursor() as u32;
        let _ = textarea.set_selection_range(caret, caret);
        let _ = textarea.focus();
        events::dispatch_bubbling(textarea, "input");
    }

    fn start_read_timer(&self, read: &Read, ms: u32) {
        // A timer that ran out in an earlier read is dropped here, outside any timer callback.
        self.spent.borrow_mut().clear();
        let flow = self.flow();
        let id = read.id();
        let read = read.clone();
        let token = self.ctx.scheduler().after(
            ms,
            Box::new(move || {
                let Some(paste) = flow.upgrade() else {
                    return;
                };
                paste.page().firing.set(Some(id));
                paste.on_read_timeout(&read);
                paste.page().firing.set(None);
            }),
        );
        self.read_timers.borrow_mut().push((id, token));
    }

    fn cancel_read_timer(&self, read: &Read) {
        let id = read.id();
        let mut timers = self.read_timers.borrow_mut();
        let mut index = 0;
        while index < timers.len() {
            if timers[index].0 != id {
                index += 1;
                continue;
            }
            let (_, token) = timers.remove(index);
            if self.firing.get() == Some(id) {
                // The read ended inside the callback of this very timer. The guard waits.
                self.spent.borrow_mut().push(token);
            }
        }
    }

    fn start_focus_timer(&self) {
        let flow = self.flow();
        let token = self.ctx.scheduler().after(
            0,
            Box::new(move || {
                if let Some(paste) = flow.upgrade() {
                    paste.on_focus_timer();
                }
            }),
        );
        *self.focus_timer.borrow_mut() = Some(token);
    }

    fn cancel_focus_timer(&self) {
        let token = self.focus_timer.borrow_mut().take();
        drop(token);
    }

    fn set_keydown_listener(&self, on: bool) {
        self.armed.set(on);
    }
}

/// Flips to false when the page is torn down, so that a clipboard read that ends later does
/// nothing.
struct Alive(Rc<Cell<bool>>);

impl Drop for Alive {
    fn drop(&mut self) {
        self.0.set(false);
    }
}

/// `insertCodeFromClipboard()`: start the read inside the click, then wait for it.
fn start_read(paste: &Rc<CodePaste<WebPastePage>>, ctx: &AppCtx, alive: &Rc<Cell<bool>>) {
    let Some(read) = paste.begin_read() else {
        return;
    };
    let pending = clipboard_read::begin_read();
    // The wait holds the flow weakly. A strong link would keep the flow, and with it the timer of
    // the read, alive past the teardown when the browser never answers.
    let paste = Rc::downgrade(paste);
    let alive = alive.clone();
    ctx.spawner().spawn(Box::pin(async move {
        let result = pending
            .finish()
            .await
            .map_err(|error| ReadFailure::new(error.name, error.message));
        if !alive.get() {
            return;
        }
        if let Some(paste) = paste.upgrade() {
            paste.on_read_result(&read, result);
        }
    }));
}

/// What the key Alt+C of S4 calls.
struct PasteSeam {
    paste: Rc<CodePaste<WebPastePage>>,
    ctx: AppCtx,
    alive: Rc<Cell<bool>>,
}

impl CodeInsert for PasteSeam {
    fn insert_from_clipboard(&self) {
        start_read(&self.paste, &self.ctx, &self.alive);
    }
}

/// Bind the button of the answer box, the controls of the dialog and the keys of the dialog, and
/// register the seam.
pub fn init(ctx: &AppCtx) {
    let paste = Rc::new(CodePaste::new(WebPastePage::new(*ctx)));
    *paste.page().me.borrow_mut() = Rc::downgrade(&paste);
    let alive = Rc::new(Cell::new(true));
    ctx.keep(Alive(alive.clone()));
    ctx.keep(paste.clone());
    let els = ctx.els();

    let flow = paste.clone();
    let reading = *ctx;
    let seen = alive.clone();
    listen::keep(
        ctx,
        "the insert code button",
        els.insert_code_btn.as_ref(),
        "click",
        move |_: MouseEvent| start_read(&flow, &reading, &seen),
    );

    let flow = paste.clone();
    listen::keep(
        ctx,
        "the close button of the code dialog",
        els.code_paste_close_btn.as_ref(),
        "click",
        move |_: MouseEvent| flow.close_dialog(),
    );
    let flow = paste.clone();
    listen::keep(
        ctx,
        "the cancel button of the code dialog",
        els.code_paste_cancel_btn.as_ref(),
        "click",
        move |_: MouseEvent| flow.close_dialog(),
    );
    let flow = paste.clone();
    listen::keep(
        ctx,
        "the insert button of the code dialog",
        els.code_paste_insert_btn.as_ref(),
        "click",
        move |_: MouseEvent| {
            flow.on_insert_click();
        },
    );
    let flow = paste.clone();
    let panel_target: EventTarget = els.code_paste_panel.clone().into();
    let backdrop = panel_target.clone();
    listen::keep(
        ctx,
        "the backdrop of the code dialog",
        &panel_target,
        "click",
        move |event: MouseEvent| {
            let on_panel = event.target().as_ref() == Some(&backdrop);
            flow.on_backdrop_click(on_panel);
        },
    );

    if let Ok(document) = dom::document() {
        let flow = paste.clone();
        let panel: Element = els.code_paste_panel.clone().into();
        let target: EventTarget = document.into();
        listen::keep(
            ctx,
            "the keys of the code dialog",
            &target,
            "keydown",
            move |event: KeyboardEvent| {
                if !flow.page().armed.get() {
                    return;
                }
                let key = event.key();
                let facts = KeyFacts {
                    key: &key,
                    key_code: event.key_code(),
                    is_composing: event.is_composing(),
                    meta: event.meta_key(),
                    ctrl: event.ctrl_key(),
                    repeat: event.repeat(),
                };
                let outcome = flow.on_keydown(&facts);
                if outcome.prevent_default {
                    event.prevent_default();
                }
                if outcome.trap_tab {
                    focus::trap_tab_focus(&panel, &event);
                }
            },
        );
    }

    let seam = PasteSeam {
        paste,
        ctx: *ctx,
        alive,
    };
    ctx.update_seams(|seams| seams.code_insert = Rc::new(seam));
}

/// `insertCodeFromClipboard()`, the way the key Alt+C of S4 starts it. The browser test calls it
/// while S4 has not landed. Gives false when the page is not running.
#[wasm_bindgen]
pub fn insert_code_from_clipboard() -> bool {
    let Some(ctx) = boot::running_ctx() else {
        return false;
    };
    ctx.seams().code_insert.insert_from_clipboard();
    true
}

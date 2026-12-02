//! The cheat sheet of the keyboard shortcuts (F-023, `keyboard_shortcut_help.js`).
//!
//! The rules and the tree of the overlay are in [`aiia_ui_core::shortcut_help`], which replays a
//! recording of the old script. This file is the browser side: the listeners, the `inert` mark on
//! the page behind the sheet, and the focus that goes into the sheet and comes back.
//!
//! The `?` key is bound here, by a capture listener on the document. `Ctrl+/` is bound by the
//! slice that owns the keyboard, which calls [`ShortcutHelp::show`] through the seam.

use std::cell::RefCell;
use std::rc::{Rc, Weak};

use aiia_ui_core::shortcut_help::{self as rules, Action, Element as Spec, Key, OVERLAY_ID};
use aiia_ui_web::WebError;
use aiia_ui_web::dom;
use aiia_ui_web::events::Listener;
use wasm_bindgen::prelude::*;
use web_sys::{Element, Event, EventTarget, HtmlElement, KeyboardEvent, Node, console};

use crate::app_ctx::AppCtx;
use crate::boot;
use crate::seams::ShortcutHelp;

/// The card takes the focus when the overlay opens, and Tab keeps it there.
const CARD: &str = ".aiia-kshelp-card";

/// Every child of this element is inert while the overlay is open.
const CONTAINER: &str = ".container";

/// What an open overlay has to give back when it closes.
struct Open {
    /// `_previouslyFocusedElement`.
    previous: Option<Element>,
    /// The listeners that live as long as the overlay: the Tab trap and the two clicks.
    _guards: Vec<Listener>,
}

/// The overlay and the listener that opens it.
pub struct Help {
    ctx: AppCtx,
    me: Weak<Help>,
    open: RefCell<Option<Open>>,
    keydown: RefCell<Option<Listener>>,
}

impl Help {
    pub fn new(ctx: AppCtx) -> Rc<Self> {
        Rc::new_cyclic(|me| Self {
            ctx,
            me: me.clone(),
            open: RefCell::new(None),
            keydown: RefCell::new(None),
        })
    }

    /// `init`: listen on the document in the capture phase, so that the sheet sees a key before
    /// any handler of the page does.
    pub fn listen(&self) {
        let Ok(document) = dom::document() else {
            return;
        };
        let target: &EventTarget = document.as_ref();
        let me = self.me.clone();
        let listener = Listener::add_capture(target, "keydown", move |event: KeyboardEvent| {
            if let Some(help) = me.upgrade() {
                help.on_keydown(&event);
            }
        });
        match listener {
            Ok(listener) => *self.keydown.borrow_mut() = Some(listener),
            Err(error) => console::warn_1(&JsValue::from_str(&format!(
                "Cannot listen for the shortcut help key: {error}"
            ))),
        }
    }

    /// `_onKeydown`. Escape does not stop the event, so the handlers of the page still see it.
    fn on_keydown(&self, event: &KeyboardEvent) {
        let text = event.key();
        let key = Key {
            key: &text,
            ctrl: event.ctrl_key(),
            meta: event.meta_key(),
            alt: event.alt_key(),
        };
        match rules::keydown_action(is_open(), &key, typing_focus) {
            Action::Nothing => {}
            Action::Show => {
                event.prevent_default();
                self.show();
            }
            Action::Hide => {
                event.prevent_default();
                self.hide();
            }
        }
    }

    /// `showOverlay`: nothing when the sheet is open. Otherwise note the focus, put the overlay in
    /// the body, make the page behind it inert, move the focus to the card and trap Tab.
    pub fn show(&self) {
        if is_open() {
            return;
        }
        let previous = dom::document()
            .ok()
            .and_then(|document| document.active_element());
        let (overlay, mut guards) = match self.build() {
            Ok(built) => built,
            Err(error) => {
                console::warn_1(&JsValue::from_str(&format!(
                    "Cannot build the shortcut help: {error}"
                )));
                return;
            }
        };
        let Some(body) = dom::body() else {
            return;
        };
        if let Err(error) = body.append_child(&overlay) {
            console::warn_2(&JsValue::from_str("appendChild"), &error);
            return;
        }
        set_inert(true);
        if let Some(card) = dom::query_in::<Element>(&overlay, CARD) {
            focus(&card);
        }
        if let Ok(document) = dom::document() {
            let target: &EventTarget = document.as_ref();
            match Listener::add_capture(target, "keydown", trap_tab) {
                Ok(listener) => guards.push(listener),
                Err(error) => console::warn_1(&JsValue::from_str(&format!(
                    "Cannot trap Tab in the shortcut help: {error}"
                ))),
            }
        }
        *self.open.borrow_mut() = Some(Open {
            previous,
            _guards: guards,
        });
    }

    /// `hideOverlay`: take the overlay out, free the Tab trap, lift the `inert` marks and give the
    /// focus back when the element is still in the document. The marks are lifted even when the
    /// sheet was not open, as the old script does.
    pub fn hide(&self) {
        if let Some(overlay) = dom::by_id::<Element>(OVERLAY_ID) {
            overlay.remove();
        }
        let previous = self.open.borrow_mut().take().and_then(|open| open.previous);
        set_inert(false);
        let Some(previous) = previous else {
            return;
        };
        let node: &Node = previous.as_ref();
        let attached = dom::document()
            .map(|document| document.contains(Some(node)))
            .unwrap_or(false);
        if attached {
            focus(&previous);
        }
    }

    /// `_buildOverlayDom`: the elements of the spec, and the two click listeners. A click on the
    /// card stops there, and a click anywhere else on the overlay closes it.
    fn build(&self) -> Result<(Element, Vec<Listener>), WebError> {
        let seams = self.ctx.seams();
        let translate = move |key: &str| seams.translate.t(key, None);
        let mac = dom::window()
            .ok()
            .and_then(|window| window.navigator().platform().ok())
            .is_some_and(|platform| rules::is_mac(&platform));
        let overlay = make(&rules::overlay(mac, &translate))?;
        let mut guards = Vec::new();
        if let Some(card) = dom::query_in::<Element>(&overlay, CARD) {
            guards.push(Listener::add(card.as_ref(), "click", |event: Event| {
                event.stop_propagation()
            })?);
        }
        let me = self.me.clone();
        guards.push(Listener::add(
            overlay.as_ref(),
            "click",
            move |_: Event| {
                if let Some(help) = me.upgrade() {
                    help.hide();
                }
            },
        )?);
        Ok((overlay, guards))
    }
}

impl ShortcutHelp for Help {
    fn show(&self) {
        Help::show(self);
    }
}

impl Drop for Help {
    /// A torn-down page leaves no overlay and no `inert` mark behind.
    fn drop(&mut self) {
        if self.open.borrow().is_some() {
            self.hide();
        }
    }
}

/// The `init` of slice S10 for the sheet. The old script bound its key at `DOMContentLoaded`.
pub fn init(ctx: &AppCtx) {
    let help = Help::new(*ctx);
    help.listen();
    ctx.update_seams(|seams| seams.help = help.clone());
    ctx.keep(help);
}

/// Open the sheet of the page that is running, as `Ctrl+/` does. The browser test calls it,
/// because the slice that binds the key comes later. Gives `false` when no page is running.
#[wasm_bindgen]
pub fn show_shortcut_help() -> bool {
    match boot::running_ctx() {
        Some(ctx) => {
            ctx.seams().help.show();
            true
        }
        None => false,
    }
}

fn is_open() -> bool {
    dom::by_id::<Element>(OVERLAY_ID).is_some()
}

/// `_isTypingTarget(document.activeElement)`.
fn typing_focus() -> bool {
    let Some(active) = dom::document()
        .ok()
        .and_then(|document| document.active_element())
    else {
        return false;
    };
    let editable = active
        .dyn_ref::<HtmlElement>()
        .is_some_and(HtmlElement::is_content_editable);
    rules::is_typing_target(
        &active.tag_name(),
        editable,
        active.get_attribute("contenteditable").as_deref(),
    )
}

/// `_onTabInOverlay`: Tab goes back to the card whatever has the focus.
fn trap_tab(event: KeyboardEvent) {
    if !rules::traps_tab(&event.key()) {
        return;
    }
    let Some(card) =
        dom::by_id::<Element>(OVERLAY_ID).and_then(|overlay| dom::query_in(&overlay, CARD))
    else {
        return;
    };
    event.prevent_default();
    focus(&card);
}

/// Set or lift `inert` on each child of the page container. The attribute is what the `inert`
/// property reflects, and it also works where the property is missing.
fn set_inert(on: bool) {
    let Some(container) = dom::query::<Element>(CONTAINER) else {
        return;
    };
    for child in dom::query_all_in(&container, ":scope > *") {
        if on {
            dom::set_attr(&child, "inert", "");
        } else {
            dom::remove_attr(&child, "inert");
        }
    }
}

/// `el.focus({ preventScroll: true })`, and plain `el.focus()` when that throws. An element
/// without a `focus` function is skipped, as the old script does.
fn focus(element: &Element) {
    let Ok(function) = js_sys::Reflect::get(element, &JsValue::from_str("focus")) else {
        return;
    };
    let Some(function) = function.dyn_ref::<js_sys::Function>() else {
        return;
    };
    let options = js_sys::Object::new();
    let marked = js_sys::Reflect::set(
        &options,
        &JsValue::from_str("preventScroll"),
        &JsValue::TRUE,
    );
    if marked.is_err() || function.call1(element, &options).is_err() {
        // A second failure is dropped on purpose: the old script has an empty catch there.
        let _ = function.call0(element);
    }
}

/// Make the elements of a spec, in the order that the old script set their properties: id, class,
/// attributes, tab index, text, children.
fn make(spec: &Spec) -> Result<Element, WebError> {
    let element = dom::create(spec.tag)?;
    if let Some(id) = spec.id {
        element.set_id(id);
    }
    element.set_class_name(spec.class);
    for (name, value) in &spec.attrs {
        dom::set_attr(&element, name, value);
    }
    if let Some(index) = spec.tab_index {
        dom::set_attr(&element, "tabindex", &index.to_string());
    }
    if let Some(text) = &spec.text {
        dom::set_text(element.as_ref(), text);
    }
    for child in &spec.children {
        let child = make(child)?;
        element
            .append_child(&child)
            .map_err(|error| WebError::from_js(&error))?;
    }
    Ok(element)
}

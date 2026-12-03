//! The slash list on the page (F-024).
//!
//! Typing `/` in the answer box opens a list of skills and commands. The choices are in
//! [`aiia_ui_core::slash`], which replays a recording of `slash-commands.js`: the slash word under
//! the caret, the catalogue, the order of the rows, the highlight, what each key does, when the
//! list closes, and what an accepted row writes. The place of the list and the scrolling of a row
//! are in [`aiia_ui_core::slash_geometry`]. This file is the page under them: the list element and
//! its rows, the `aria` attributes, the listeners on the document, the request for the
//! catalogue, the tracking of the window and of the visual viewport, and the edit of the box.
//!
//! The old file listens on `document` from the moment it loads. So does this one, in the same
//! phases and with the same checks, and the input handler does not ask whether an input method
//! is composing: the list opens and filters while a composition is under way, and only the keys
//! that an input method uses are left alone.
//!
//! The old file adds the listeners of the window and of the visual viewport when the list opens
//! and removes them when it closes. The handler that places the list can close it, which would
//! drop the guard from inside its own callback, so these listeners stay for the life of the page
//! and do nothing while the list is closed. The old handler does nothing then too.
//!
//! The state is a [`Picker`] in a `RefCell`. Every borrow is short and none is held across a call
//! that can make the browser send an event at once, such as `focus`, `setSelectionRange` or the
//! edit of the text, because the `input` event that the edit sends comes back into this file.

use std::cell::{Cell, RefCell};
use std::rc::{Rc, Weak};

use aiia_ui_core::slash::picker::{Fetch, Field, Key, LoadResult, Picker, PointerTarget};
use aiia_ui_core::slash::{
    ATTRIBUTE, FETCH_TIMEOUT_MS, KIND_COMMAND_KEY, LIST_LABEL_KEY, LISTBOX_ID, Replacement,
    RowView, endpoint, items_from_payload, label_text, row_view,
};
use aiia_ui_core::slash_geometry::{Anchor, Place, Rect, Viewport, place, reveal};
use aiia_ui_web::dom;
use aiia_ui_web::events::{self, Listener, client_point};
use aiia_ui_web::focus;
use aiia_ui_web::http::HttpRequest;
use aiia_ui_web::visibility;
use js_sys::Reflect;
use serde_json::Value;
use wasm_bindgen::prelude::*;
use web_sys::{
    Element, Event, EventTarget, HtmlDocument, HtmlElement, HtmlTextAreaElement, KeyboardEvent,
    MouseEvent, Node,
};

use crate::app_ctx::AppCtx;
use crate::listen;

/// The class of one row of the list.
const ROW_CLASS: &str = "aiia-slash-item";

/// The list element and the guards of its four listeners.
struct Popup {
    el: HtmlElement,
    _listeners: Vec<Listener>,
}

/// A caller that waits for the catalogue, and what it does when the catalogue is in.
struct Waiter {
    field: HtmlTextAreaElement,
    kind: Fetch,
}

/// The slash list of the page.
pub struct SlashMenu {
    ctx: AppCtx,
    picker: RefCell<Picker>,
    /// The answer boxes that the list has seen, so that a box has the same id every time.
    fields: RefCell<Vec<HtmlTextAreaElement>>,
    popup: RefCell<Option<Popup>>,
    /// The box that the open list belongs to, which holds the three `aria` attributes.
    attached: RefCell<Option<HtmlTextAreaElement>>,
    /// The row that carries `aria-selected="true"` in the list element.
    dom_active: Cell<usize>,
    /// The callers that wait for the load that is under way.
    waiters: RefCell<Vec<Waiter>>,
}

/// `isSlashTextarea(event.target)`: a textarea that carries the attribute of the list.
fn slash_textarea(target: Option<EventTarget>) -> Option<HtmlTextAreaElement> {
    target?
        .dyn_into::<HtmlTextAreaElement>()
        .ok()
        .filter(|textarea| textarea.has_attribute(ATTRIBUTE))
}

fn number(object: &JsValue, name: &str) -> f64 {
    Reflect::get(object, &JsValue::from_str(name))
        .ok()
        .and_then(|value| value.as_f64())
        .unwrap_or(0.0)
}

/// `window.visualViewport`, when the browser has one.
fn visual_viewport() -> Option<JsValue> {
    let window = dom::window().ok()?;
    let viewport = Reflect::get(&window, &JsValue::from_str("visualViewport")).ok()?;
    (!viewport.is_undefined() && !viewport.is_null()).then_some(viewport)
}

/// The row that an event hit: the `data-index` of the nearest row, if it is a whole number.
fn row_index(target: Option<EventTarget>) -> Option<usize> {
    let element = target?.dyn_into::<Element>().ok()?;
    let row = element.closest(&format!(".{ROW_CLASS}")).ok()??;
    row.get_attribute("data-index")?.parse().ok()
}

fn consume(event: &Event) {
    event.prevent_default();
    event.stop_immediate_propagation();
}

impl SlashMenu {
    fn new(ctx: AppCtx) -> Rc<Self> {
        Rc::new(Self {
            ctx,
            picker: RefCell::new(Picker::new()),
            fields: RefCell::new(Vec::new()),
            popup: RefCell::new(None),
            attached: RefCell::new(None),
            dom_active: Cell::new(0),
            waiters: RefCell::new(Vec::new()),
        })
    }

    fn id_of(&self, field: &HtmlTextAreaElement) -> u32 {
        let mut fields = self.fields.borrow_mut();
        let at = fields
            .iter()
            .position(|seen| seen == field)
            .unwrap_or_else(|| {
                fields.push(field.clone());
                fields.len() - 1
            });
        u32::try_from(at + 1).unwrap_or(u32::MAX)
    }

    /// The answer box as the picker reads it, for a text that the caller has read from the box.
    fn field<'a>(&self, el: &HtmlTextAreaElement, value: &'a str) -> Field<'a> {
        let position = |read: Result<Option<u32>, JsValue>| {
            read.ok()
                .flatten()
                .map_or(0, |at| usize::try_from(at).unwrap_or(0))
        };
        Field {
            id: self.id_of(el),
            is_slash_textarea: el.has_attribute(ATTRIBUTE),
            disabled: el.disabled(),
            read_only: el.read_only(),
            value,
            selection_start: position(el.selection_start()),
            selection_end: position(el.selection_end()),
        }
    }

    fn popup_el(&self) -> Option<HtmlElement> {
        self.popup.borrow().as_ref().map(|popup| popup.el.clone())
    }

    fn attached_el(&self) -> Option<HtmlTextAreaElement> {
        self.attached.borrow().clone()
    }

    /// The list element: made once, and again if something took it out of the page.
    fn ensure_popup(self: &Rc<Self>) -> Option<HtmlElement> {
        if let Some(popup) = self.popup.borrow().as_ref()
            && popup.el.is_connected()
        {
            return Some(popup.el.clone());
        }
        let el = dom::create_html("div").ok()?;
        el.set_class_name("aiia-slash-popup");
        el.set_id(LISTBOX_ID);
        dom::set_attr(&el, "role", "listbox");
        el.set_hidden(true);
        let target: EventTarget = el.clone().into();
        let mut listeners = Vec::new();
        let weak: Weak<Self> = Rc::downgrade(self);
        // A press on the list must not take the focus from the answer box.
        if let Ok(listener) = Listener::add(&target, "mousedown", |event: Event| {
            event.prevent_default();
        }) {
            listeners.push(listener);
        }
        let menu = weak.clone();
        if let Ok(listener) = Listener::add(&target, "pointerdown", move |event: Event| {
            if let Some(menu) = menu.upgrade() {
                menu.picker.borrow_mut().popup_pointer_down();
            }
            event.prevent_default();
        }) {
            listeners.push(listener);
        }
        let menu = weak.clone();
        if let Ok(listener) = Listener::add(&target, "mousemove", move |event: MouseEvent| {
            if let Some(menu) = menu.upgrade() {
                menu.on_popup_move(&event);
            }
        }) {
            listeners.push(listener);
        }
        let menu = weak;
        if let Ok(listener) = Listener::add(&target, "click", move |event: MouseEvent| {
            if let Some(menu) = menu.upgrade() {
                menu.on_popup_click(&event);
            }
        }) {
            listeners.push(listener);
        }
        dom::body()?.append_child(&el).ok()?;
        *self.popup.borrow_mut() = Some(Popup {
            el: el.clone(),
            _listeners: listeners,
        });
        Some(el)
    }

    /// `_t(key)`: the translation that the page has, or the English fallback of the file.
    fn label(&self, key: &str) -> String {
        let translated = self.ctx.seams().translate.t(key, None);
        label_text(key, Some(&translated))
    }

    fn build_row(&self, view: &RowView, index: usize) -> Option<HtmlElement> {
        let row = dom::create_html("div").ok()?;
        row.set_class_name(ROW_CLASS);
        row.set_id(&view.id);
        dom::set_attr(&row, "role", "option");
        dom::set_attr(&row, "aria-selected", "false");
        dom::set_attr(&row, "data-index", &index.to_string());
        if let Some(title) = &view.title {
            dom::set_attr(&row, "title", title);
        }
        let part = |class: &str, text: &str| -> Option<HtmlElement> {
            let span = dom::create_html("span").ok()?;
            span.set_class_name(class);
            dom::set_text(&span, text);
            Some(span)
        };
        let head = dom::create_html("span").ok()?;
        head.set_class_name("aiia-slash-head");
        let token = part("aiia-slash-token", &view.token)?;
        head.append_child(&token).ok()?;
        if let Some(label) = &view.label {
            let label = part("aiia-slash-label", label)?;
            head.append_child(&label).ok()?;
        }
        if view.badge {
            let badge = part("aiia-slash-kind", &self.label(KIND_COMMAND_KEY))?;
            head.append_child(&badge).ok()?;
        }
        row.append_child(&head).ok()?;
        if let Some(description) = &view.description {
            let description = part("aiia-slash-desc", description)?;
            row.append_child(&description).ok()?;
        }
        Some(row)
    }

    /// Build the rows of the picker again, the way `render` does when the word or the catalogue
    /// changed.
    fn rebuild(&self, popup: &HtmlElement) {
        dom::clear(popup);
        dom::set_attr(popup, "aria-label", &self.label(LIST_LABEL_KEY));
        let rows: Vec<RowView> = self
            .picker
            .borrow()
            .rows()
            .iter()
            .enumerate()
            .map(|(index, item)| row_view(item, index))
            .collect();
        for (index, view) in rows.iter().enumerate() {
            if let Some(row) = self.build_row(view, index) {
                let _ = popup.append_child(&row);
            }
        }
        popup.set_scroll_top(0);
        self.dom_active.set(0);
    }

    /// The end of `render`: show the rows that the picker holds, for the box `el`.
    fn show(self: &Rc<Self>, el: &HtmlTextAreaElement, rebuilt: bool) {
        let Some(popup) = self.ensure_popup() else {
            return;
        };
        let switched = self.attached_el().is_some_and(|old| &old != el);
        if switched {
            self.dom_close();
        }
        *self.attached.borrow_mut() = Some(el.clone());
        if rebuilt || popup.hidden() {
            self.rebuild(&popup);
        }
        dom::set_attr(el, "aria-autocomplete", "list");
        dom::set_attr(el, "aria-controls", &popup.id());
        popup.set_hidden(false);
        self.position();
        self.dom_set_active(false);
    }

    /// `position()`: put the list next to the box, or close it when the box has no size or lies
    /// outside the view. The view is the visual viewport when the browser has one.
    fn position(&self) {
        let (Some(popup), Some(el)) = (self.popup_el(), self.attached_el()) else {
            return;
        };
        let rect = el.get_bounding_client_rect();
        let rect = Rect {
            left: rect.left(),
            top: rect.top(),
            right: rect.right(),
            bottom: rect.bottom(),
            width: rect.width(),
            height: rect.height(),
        };
        let viewport = match visual_viewport() {
            Some(visual) => Viewport {
                left: number(&visual, "offsetLeft"),
                top: number(&visual, "offsetTop"),
                width: number(&visual, "width"),
                height: number(&visual, "height"),
            },
            None => {
                let window = dom::window().ok();
                let read = |value: Option<Result<JsValue, JsValue>>| {
                    value
                        .and_then(Result::ok)
                        .and_then(|value| value.as_f64())
                        .unwrap_or(0.0)
                };
                Viewport::window(
                    read(window.as_ref().map(|window| window.inner_width())),
                    read(window.as_ref().map(|window| window.inner_height())),
                )
            }
        };
        let document_height =
            dom::document_element().map_or(0.0, |root| f64::from(root.client_height()));
        match place(&rect, &viewport, document_height) {
            Place::Close => self.close(),
            Place::Open(placement) => {
                dom::set_style(&popup, "left", &format!("{}px", placement.left));
                dom::set_style(&popup, "width", &format!("{}px", placement.width));
                dom::set_style(&popup, "max-height", &format!("{}px", placement.max_height));
                match placement.anchor {
                    Anchor::Below { top } => {
                        dom::set_style(&popup, "top", &format!("{top}px"));
                        dom::set_style(&popup, "bottom", "auto");
                    }
                    Anchor::Above { bottom } => {
                        dom::set_style(&popup, "top", "auto");
                        dom::set_style(&popup, "bottom", &format!("{bottom}px"));
                    }
                }
            }
        }
    }

    /// `setActive(index, reveal)` after the picker has moved its highlight: mark the row, tell the
    /// answer box which row it is, and bring the row into view when asked.
    fn dom_set_active(&self, bring_into_view: bool) {
        let Some(popup) = self.popup_el() else {
            return;
        };
        let (active, count) = {
            let picker = self.picker.borrow();
            (picker.active_index(), picker.rows().len())
        };
        if count == 0 {
            return;
        }
        let rows = popup.children();
        let previous = u32::try_from(self.dom_active.get())
            .ok()
            .and_then(|at| rows.item(at));
        if let Some(previous) = previous {
            dom::set_attr(&previous, "aria-selected", "false");
        }
        self.dom_active.set(active);
        let Some(current) = u32::try_from(active).ok().and_then(|at| rows.item(at)) else {
            return;
        };
        dom::set_attr(&current, "aria-selected", "true");
        if let Some(el) = self.attached_el() {
            dom::set_attr(&el, "aria-activedescendant", &current.id());
        }
        if bring_into_view && let Some(row) = current.dyn_ref::<HtmlElement>() {
            Self::reveal_row(&popup, row);
        }
    }

    /// `revealRow(popup, row)`.
    fn reveal_row(popup: &HtmlElement, row: &HtmlElement) {
        let scroll_top = number(popup, "scrollTop");
        let target = reveal(
            f64::from(row.offset_top()),
            f64::from(row.offset_height()),
            scroll_top,
            f64::from(popup.client_height()),
        );
        if let Some(top) = target.filter(|_| false) {
            let _ = Reflect::set(
                popup,
                &JsValue::from_str("scrollTop"),
                &JsValue::from_f64(top),
            );
        }
    }

    /// The document half of `close()`: take the `aria` attributes off the box, hide the list and
    /// empty it. The picker has its own `close`.
    fn dom_close(&self) {
        if let Some(el) = self.attached.borrow_mut().take() {
            for name in [
                "aria-controls",
                "aria-activedescendant",
                "aria-autocomplete",
            ] {
                let _ = el.remove_attribute(name);
            }
        }
        if let Some(popup) = self.popup_el() {
            popup.set_hidden(true);
            dom::clear(&popup);
        }
        self.dom_active.set(0);
    }

    /// `close()`.
    fn close(&self) {
        self.picker.borrow_mut().close();
        self.dom_close();
    }

    /// After a call into the picker: when it closed the list, the document follows.
    fn follow_picker(&self) {
        if !self.picker.borrow().is_open() && (self.attached_el().is_some() || self.is_popup_open())
        {
            self.dom_close();
        }
    }

    fn is_popup_open(&self) -> bool {
        self.popup_el().is_some_and(|el| !el.hidden())
    }

    /// `update(textarea)`.
    fn update(self: &Rc<Self>, el: &HtmlTextAreaElement) {
        let value = el.value();
        let now = self.ctx.clock().now_ms();
        let outcome = {
            let field = self.field(el, &value);
            self.picker.borrow_mut().update(&field, now)
        };
        if self.picker.borrow().is_open() {
            self.show(el, outcome.rebuilt);
        } else {
            self.dom_close();
        }
        if let Some(kind) = outcome.fetch {
            self.load(el, kind);
        }
    }

    /// `loadItems()` and what the callers do after it. One request serves every caller that
    /// arrives while it is on its way.
    fn load(self: &Rc<Self>, el: &HtmlTextAreaElement, kind: Fetch) {
        self.waiters.borrow_mut().push(Waiter {
            field: el.clone(),
            kind,
        });
        if !self.picker.borrow_mut().start_load() {
            return;
        }
        let server = dom::by_id::<Element>("aiia-config")
            .and_then(|config| dom::attr(&config, "data-server-url"));
        let request = HttpRequest::get(endpoint(server.as_deref()))
            .with_no_store()
            .with_timeout(FETCH_TIMEOUT_MS);
        let http = self.ctx.http();
        let clock = self.ctx.clock();
        let menu = Rc::downgrade(self);
        self.ctx.spawner().spawn(Box::pin(async move {
            let result = match http.send(request).await {
                Ok(answer) if answer.ok() => match serde_json::from_str::<Value>(&answer.body) {
                    Ok(payload) => LoadResult::Items(items_from_payload(&payload)),
                    Err(_) => LoadResult::Failed,
                },
                _ => LoadResult::Failed,
            };
            if let Some(menu) = menu.upgrade() {
                menu.finish(result, clock.now_ms());
            }
        }));
    }

    fn finish(self: &Rc<Self>, result: LoadResult, now: f64) {
        self.picker.borrow_mut().finish_load(result, now);
        let waiters = std::mem::take(&mut *self.waiters.borrow_mut());
        for waiter in waiters {
            let field: &Element = &waiter.field;
            let focused = dom::document()
                .ok()
                .and_then(|document| document.active_element())
                .is_some_and(|active| active == *field);
            let wanted = match waiter.kind {
                Fetch::Load => focused,
                Fetch::Refresh => {
                    focused && self.attached_el().is_some_and(|el| el == waiter.field)
                }
            };
            if wanted {
                self.update(&waiter.field);
            }
        }
    }

    /// `replaceRange(textarea, start, end, text)`: select the word, type the text over it so that
    /// the undo stack keeps it, and fall back to a plain edit and an `input` event.
    fn replace_range(&self, el: &HtmlTextAreaElement, edit: &Replacement) {
        focus::focus_without_scroll(el);
        let start = u32::try_from(edit.start).unwrap_or(u32::MAX);
        let end = u32::try_from(edit.end).unwrap_or(u32::MAX);
        let _ = el.set_selection_range(start, end);
        let before = el.value();
        let applied = dom::document()
            .ok()
            .and_then(|document| document.dyn_into::<HtmlDocument>().ok())
            .and_then(|document| {
                document
                    .exec_command_with_show_ui_and_value("insertText", false, &edit.text)
                    .ok()
            })
            .unwrap_or(false);
        if applied && el.value() != before {
            return;
        }
        let _ = el.set_range_text_with_start_and_end_and_mode(&edit.text, start, end, "end");
        events::dispatch_bubbling(el, "input");
    }

    fn on_keydown(&self, event: &KeyboardEvent) {
        if !self.picker.borrow().is_open() {
            return;
        }
        let target = event
            .target()
            .and_then(|target| target.dyn_into::<HtmlTextAreaElement>().ok());
        let value = target.as_ref().map(HtmlTextAreaElement::value);
        let field = target
            .as_ref()
            .zip(value.as_deref())
            .map(|(el, text)| self.field(el, text));
        let name = event.key();
        let key = Key {
            key: &name,
            shift: event.shift_key(),
            alt: event.alt_key(),
            ctrl: event.ctrl_key(),
            meta: event.meta_key(),
            is_composing: event.is_composing(),
            key_code: event.key_code(),
        };
        let outcome = self.picker.borrow_mut().key(&key, field.as_ref());
        if outcome.reveal {
            self.dom_set_active(true);
        }
        if outcome.consume {
            consume(event);
        }
        if outcome.reveal {
            return;
        }
        self.follow_picker();
        if let (Some(edit), Some(el)) = (outcome.replacement.as_ref(), target.as_ref()) {
            self.replace_range(el, edit);
        }
    }

    fn on_input(self: &Rc<Self>, event: &Event) {
        if let Some(el) = slash_textarea(event.target()) {
            self.update(&el);
        }
    }

    /// `keyup` and `click` look at the box that the list belongs to.
    fn on_attached_event(self: &Rc<Self>, event: &Event) {
        let Some(attached) = self.attached_el() else {
            return;
        };
        let hit = event
            .target()
            .and_then(|target| target.dyn_into::<HtmlTextAreaElement>().ok())
            .is_some_and(|target| target == attached);
        if hit {
            self.update(&attached);
        }
    }

    fn on_focus_out(&self, event: &Event) {
        let Some(el) = event
            .target()
            .and_then(|target| target.dyn_into::<HtmlTextAreaElement>().ok())
        else {
            return;
        };
        let id = self.id_of(&el);
        self.picker.borrow_mut().focus_out(id);
        self.follow_picker();
    }

    fn on_pointer_down(&self, event: &Event) {
        if self.picker.borrow().attached().is_none() {
            return;
        }
        let target = event.target();
        let kind = match target
            .as_ref()
            .and_then(|t| t.dyn_ref::<HtmlTextAreaElement>())
        {
            Some(textarea) => PointerTarget::Field(self.id_of(textarea)),
            None => {
                let inside = self.popup_el().is_some_and(|popup| {
                    target
                        .as_ref()
                        .and_then(|t| t.dyn_ref::<Node>())
                        .is_some_and(|node| popup.contains(Some(node)))
                });
                if inside {
                    PointerTarget::Popup
                } else {
                    PointerTarget::Other
                }
            }
        };
        self.picker.borrow_mut().document_pointer_down(kind);
        self.follow_picker();
    }

    fn on_visibility(&self) {
        if visibility::is_hidden() {
            self.picker.borrow_mut().page_hidden();
            self.follow_picker();
        }
    }

    fn on_popup_move(&self, event: &MouseEvent) {
        let (x, y) = client_point(event);
        let row = row_index(event.target());
        self.picker.borrow_mut().hover(x, y, row);
        self.dom_set_active(false);
    }

    fn on_popup_click(&self, event: &MouseEvent) {
        let row = row_index(event.target());
        let Some(el) = self.attached_el() else {
            self.picker.borrow_mut().pointer_end();
            return;
        };
        let value = el.value();
        let edit = {
            let field = self.field(&el, &value);
            self.picker.borrow_mut().popup_click(row, &field)
        };
        self.follow_picker();
        if let Some(edit) = edit {
            self.replace_range(&el, &edit);
        }
    }

    /// The window moved or changed size, or the page or one of its scrollers scrolled.
    fn on_viewport_change(&self, event: Option<&Event>) {
        if let (Some(event), Some(popup)) = (event, self.popup_el()) {
            let list: &EventTarget = &popup;
            let own = event.target().is_some_and(|target| target == *list);
            if own {
                return;
            }
        }
        self.position();
    }
}

impl Drop for SlashMenu {
    fn drop(&mut self) {
        // `destroy()`: take the attributes off the box, remove the list from the page.
        if let Some(el) = self.attached.borrow_mut().take() {
            for name in [
                "aria-controls",
                "aria-activedescendant",
                "aria-autocomplete",
            ] {
                let _ = el.remove_attribute(name);
            }
        }
        if let Some(popup) = self.popup.borrow_mut().take() {
            popup.el.remove();
        }
    }
}

/// Listen on the document like the old file does, and for the window and the visual viewport
/// for the place of the list.
pub fn init(ctx: &AppCtx) {
    let menu = SlashMenu::new(*ctx);
    ctx.keep(menu.clone());
    let Ok(document) = dom::document() else {
        return;
    };
    let doc: EventTarget = document.into();

    let m = menu.clone();
    listen::keep_capture(
        ctx,
        "the slash list",
        &doc,
        "keydown",
        move |event: KeyboardEvent| m.on_keydown(&event),
    );
    let m = menu.clone();
    listen::keep(ctx, "the slash list", &doc, "input", move |event: Event| {
        m.on_input(&event);
    });
    for kind in ["keyup", "click"] {
        let m = menu.clone();
        listen::keep(ctx, "the slash list", &doc, kind, move |event: Event| {
            m.on_attached_event(&event);
        });
    }
    let m = menu.clone();
    listen::keep(
        ctx,
        "the slash list",
        &doc,
        "compositionend",
        move |event: Event| m.on_input(&event),
    );
    let m = menu.clone();
    listen::keep(
        ctx,
        "the slash list",
        &doc,
        "focusout",
        move |event: Event| m.on_focus_out(&event),
    );
    let m = menu.clone();
    listen::keep_capture(
        ctx,
        "the slash list",
        &doc,
        "pointerdown",
        move |event: Event| m.on_pointer_down(&event),
    );
    for kind in ["pointerup", "pointercancel"] {
        let m = menu.clone();
        listen::keep_capture(ctx, "the slash list", &doc, kind, move |_: Event| {
            m.picker.borrow_mut().pointer_end();
        });
    }
    let m = menu.clone();
    listen::keep(
        ctx,
        "the slash list",
        &doc,
        "visibilitychange",
        move |_: Event| m.on_visibility(),
    );

    if let Ok(window) = dom::window() {
        let target: EventTarget = window.into();
        let m = menu.clone();
        listen::keep(
            ctx,
            "the slash list",
            &target,
            "resize",
            move |event: Event| {
                m.on_viewport_change(Some(&event));
            },
        );
        let m = menu.clone();
        listen::keep_capture(
            ctx,
            "the slash list",
            &target,
            "scroll",
            move |event: Event| {
                m.on_viewport_change(Some(&event));
            },
        );
    }
    if let Some(visual) = visual_viewport().and_then(|value| value.dyn_into::<EventTarget>().ok()) {
        for kind in ["resize", "scroll"] {
            let m = menu.clone();
            listen::keep(ctx, "the slash list", &visual, kind, move |event: Event| {
                m.on_viewport_change(Some(&event));
            });
        }
    }
}

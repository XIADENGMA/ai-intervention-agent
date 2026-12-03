//! The options dock on the page: the tray under the message with its grip and its pin button
//! (F-015).
//!
//! The rules and the whole behavior of the grip are in [`aiia_ui_core::options_dock`], which
//! replays a recording of `feedback_options_dock.js`. This file is the browser side. [`WebDockPage`]
//! reads the layout of the tray and writes the CSS variables, the attributes, the pointer capture,
//! the scroll of the window and the storage. [`init`] binds the listeners, in the order of the old
//! file, and keeps them until the page is torn down.
//!
//! The old file leaves the tray and its button alone when one of them is missing. The shell
//! always has both, and `Els::bind` refuses a page that lacks one, so the dock is always
//! pinnable here.

use std::rc::Rc;

use aiia_ui_core::options_dock::{DRAGGING_CLASS, Dock, DockPage, Rect};
use aiia_ui_web::clock::Clock;
use aiia_ui_web::dom;
use aiia_ui_web::events::client_point;
use aiia_ui_web::resize_watch::ResizeWatch;
use aiia_ui_web::storage::Store;
use wasm_bindgen::{JsCast, JsValue};
use web_sys::{Event, EventTarget, HtmlElement, KeyboardEvent, PointerEvent, Window, console};

use crate::app_ctx::AppCtx;
use crate::listen;

/// The tray, its grip, its pin button and the root of the document.
pub struct WebDockPage {
    list: HtmlElement,
    handle: HtmlElement,
    dock: HtmlElement,
    pin: HtmlElement,
    root: HtmlElement,
    window: Window,
    local: Rc<dyn Store>,
    clock: Rc<dyn Clock>,
}

impl WebDockPage {
    /// The page, or `None` when the browser has no window or no root element.
    pub fn new(ctx: &AppCtx) -> Option<Self> {
        let els = ctx.els();
        let window = dom::window().ok()?;
        let root = dom::document_element()?.dyn_into::<HtmlElement>().ok()?;
        Some(Self {
            list: els.options_container.clone(),
            handle: els.options_resize_handle.clone(),
            dock: els.options_dock.clone(),
            pin: els.options_pin_btn.clone().into(),
            root,
            window,
            local: ctx.local(),
            clock: ctx.clock(),
        })
    }
}

impl DockPage for WebDockPage {
    fn list_rect(&self) -> Rect {
        let rect = self.list.get_bounding_client_rect();
        Rect {
            top: rect.top(),
            height: rect.height(),
        }
    }

    fn list_offset_height(&self) -> f64 {
        f64::from(self.list.offset_height())
    }

    fn list_client_height(&self) -> f64 {
        f64::from(self.list.client_height())
    }

    fn list_scroll_height(&self) -> f64 {
        f64::from(self.list.scroll_height())
    }

    fn window_inner_height(&self) -> f64 {
        // `window.innerHeight || 0`: a value that is not a number counts as none.
        self.window
            .inner_height()
            .ok()
            .and_then(|height| height.as_f64())
            .filter(|height| !height.is_nan())
            .unwrap_or(0.0)
    }

    fn can_scroll_by(&self) -> bool {
        js_sys::Reflect::get(&self.window, &JsValue::from_str("scrollBy"))
            .is_ok_and(|function| function.is_function())
    }

    fn scroll_by(&self, dy: f64) {
        self.window.scroll_by_with_x_and_y(0.0, dy);
    }

    fn set_root_var(&self, name: &str, value: &str) {
        dom::set_style(&self.root, name, value);
    }

    fn remove_root_var(&self, name: &str) {
        dom::remove_style(&self.root, name);
    }

    fn set_handle_attr(&self, name: &str, value: &str) {
        dom::set_attr(&self.handle, name, value);
    }

    fn toggle_dock_class(&self, name: &str, on: bool) {
        dom::toggle_class(&self.dock, name, on);
    }

    fn set_pin_attr(&self, name: &str, value: &str) {
        dom::set_attr(&self.pin, name, value);
    }

    fn set_dragging(&self, on: bool) {
        dom::toggle_class(&self.handle, DRAGGING_CLASS, on);
    }

    fn capture_pointer(&self, id: i32) {
        // A pointer that is gone makes the browser throw. The old file ignores that.
        let _ = self.handle.set_pointer_capture(id);
    }

    fn release_pointer(&self, id: i32) {
        let _ = self.handle.release_pointer_capture(id);
    }

    fn stored(&self, key: &str) -> Option<String> {
        self.local.get(key)
    }

    fn store(&self, key: &str, value: &str) -> bool {
        self.local.set(key, value)
    }

    fn forget(&self, key: &str) -> bool {
        self.local.remove(key)
    }

    fn now_ms(&self) -> f64 {
        self.clock.now_ms()
    }
}

/// `init()` of the old file, run once at the start of the page.
pub fn init(ctx: &AppCtx) {
    let Some(page) = WebDockPage::new(ctx) else {
        return;
    };
    let els = ctx.els();
    let handle = els.options_resize_handle.clone();
    let pin = els.options_pin_btn.clone();
    let list = els.options_container.clone();
    // The tray and its button are both in the shell, so the dock can always be pinned.
    let dock = Rc::new(Dock::new(page, true));

    let what = "the options dock";
    let target = |element: &HtmlElement| -> EventTarget { element.clone().into() };

    let me = dock.clone();
    listen::keep(ctx, what, pin.as_ref(), "click", move |_: Event| {
        me.on_pin_click();
    });

    let me = dock.clone();
    listen::keep(
        ctx,
        what,
        &target(&handle),
        "pointerdown",
        move |event: PointerEvent| {
            let (_, y) = client_point(&event);
            if me.on_pointer_down(Some(i32::from(event.button())), event.pointer_id(), y) {
                event.prevent_default();
            }
        },
    );

    let me = dock.clone();
    listen::keep(
        ctx,
        what,
        &target(&handle),
        "pointermove",
        move |event: PointerEvent| {
            let (_, y) = client_point(&event);
            me.on_pointer_move(event.pointer_id(), y);
        },
    );

    for kind in ["pointerup", "pointercancel", "lostpointercapture"] {
        let me = dock.clone();
        listen::keep(
            ctx,
            what,
            &target(&handle),
            kind,
            move |event: PointerEvent| me.on_pointer_end(event.pointer_id()),
        );
    }

    let me = dock.clone();
    listen::keep(
        ctx,
        what,
        &target(&handle),
        "keydown",
        move |event: KeyboardEvent| {
            if me.on_key_down(&event.key(), event.shift_key()) {
                event.prevent_default();
            }
        },
    );

    let me = dock.clone();
    listen::keep(
        ctx,
        what,
        &target(&handle),
        "dblclick",
        move |event: Event| {
            if me.on_double_click() {
                event.prevent_default();
            }
        },
    );

    let me = dock.clone();
    listen::keep(ctx, what, &target(&handle), "focus", move |_: Event| {
        me.sync();
    });

    if let Ok(window) = dom::window() {
        let me = dock.clone();
        let window: EventTarget = window.into();
        listen::keep(ctx, what, &window, "resize", move |_: Event| me.sync());
    }

    if ResizeWatch::is_supported() {
        let me = dock.clone();
        match ResizeWatch::observe(&list, move || me.sync()) {
            Ok(watch) => ctx.keep(watch),
            Err(error) => console::warn_1(&JsValue::from_str(&format!(
                "{what} does not watch its size: {error}"
            ))),
        }
    }

    // The listeners hold the dock. It goes when the last of them is dropped.
}

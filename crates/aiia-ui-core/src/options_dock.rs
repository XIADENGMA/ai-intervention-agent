//! The options dock: the tray under the message that holds the option boxes. Port of
//! `feedback_options_dock.js`.
//!
//! The tray can be dragged taller or shorter at its top edge, resized with the keys of the grip,
//! pinned to the bottom of the window or let down into the page, and it remembers both choices.
//! This module has the rules and the whole behavior of the grip, with no browser in it. The
//! browser is behind [`DockPage`]: the layout it reads, the CSS variables and attributes it
//! writes, the pointer capture, the window scroll and the storage. `aiia-ui` implements the trait
//! on the real page. A test implements it with a model of the layout, which is how the replay of
//! `ui_options_dock.json` runs the real file and this code on the same steps.
//!
//! Every height is a number of pixels as a double, as in the old file. The old file rounds with
//! `Math.round`, and so does this one ([`jscompat::math_round`]).

use std::cell::Cell;

use serde_json::Value;

use crate::jscompat::{math_round, number_to_string, parse_json};

/// The `localStorage` key of the height the reader chose.
pub const STORAGE_KEY: &str = "aiia.feedbackOptionsHeight.v1";
/// The `localStorage` key of the choice to let the tray down into the page.
pub const PIN_STORAGE_KEY: &str = "aiia.feedbackOptionsPinned.v1";
pub const SCHEMA_VERSION: f64 = 1.0;
pub const MIN_HEIGHT_PX: f64 = 96.0;
pub const MAX_STORED_HEIGHT_PX: f64 = 4000.0;
/// What an arrow key moves the grip.
pub const ARROW_STEP_PX: f64 = 24.0;
/// What a page key, or an arrow key with Shift, moves the grip.
pub const PAGE_STEP_PX: f64 = 96.0;
/// The tray is never taller than this share of the window.
pub const VIEWPORT_MAX_PERCENT: f64 = 70.0;
/// The room kept clear above a pinned tray, beyond its height.
pub const RESERVE_MARGIN_PX: f64 = 16.0;
pub const HEIGHT_VAR: &str = "--aiia-options-height";
pub const RESERVE_VAR: &str = "--aiia-options-reserve";
pub const UNPINNED_CLASS: &str = "is-unpinned";
pub const DRAGGING_CLASS: &str = "is-dragging";

/// `Number.MAX_SAFE_INTEGER`, which the End key asks for.
const MAX_SAFE_INTEGER: f64 = 9_007_199_254_740_991.0;

/// `Math.max` for the finite numbers of this file.
fn js_max(a: f64, b: f64) -> f64 {
    if a == 0.0 && b == 0.0 {
        // `Math.max(-0, 0)` is 0.
        return if a.is_sign_negative() { b } else { a };
    }
    a.max(b)
}

/// `Math.min` for the finite numbers of this file.
fn js_min(a: f64, b: f64) -> f64 {
    if a == 0.0 && b == 0.0 {
        // `Math.min(-0, 0)` is -0.
        return if a.is_sign_negative() { a } else { b };
    }
    a.min(b)
}

/// `finiteNumberOrNull`: a number that is not NaN and not an infinity. A value that is no number
/// at all is `None` before it gets here.
fn finite(value: Option<f64>) -> Option<f64> {
    value.filter(|n| n.is_finite())
}

/// `clampHeight(value, min, max)`: the value between the limits, rounded. A `min` that is not a
/// number means 96, and a `max` that is not a number means no upper limit. The upper limit is
/// never below the lower one. `None` for a value that is not a finite number.
pub fn clamp_height(value: Option<f64>, min: Option<f64>, max: Option<f64>) -> Option<f64> {
    let n = finite(value)?;
    let lo = match finite(min) {
        None => MIN_HEIGHT_PX,
        Some(min) => js_max(0.0, min),
    };
    let hi = match finite(max) {
        None => js_max(n, lo),
        Some(max) => js_max(max, lo),
    };
    Some(math_round(js_min(js_max(n, lo), hi)))
}

/// `normalizeStoredHeight(value)`: a stored height is at least 96 and at most 4000, and a whole
/// number. `None` for anything else, a value below 96 included.
pub fn normalize_stored_height(value: Option<f64>) -> Option<f64> {
    let n = finite(value)?;
    if n < MIN_HEIGHT_PX {
        return None;
    }
    Some(math_round(js_min(n, MAX_STORED_HEIGHT_PX)))
}

/// What `resolveKey` says about a key of the grip.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct KeyResolution {
    /// The grip owns this key, so the page stops its default action.
    pub handled: bool,
    /// The new height. `None` is the Enter key, which asks for the default height, and also the
    /// answer for a key that is not handled.
    pub height: Option<f64>,
}

/// `resolveKey(key, shiftKey, current, min, max)`. The arrow keys move 24 px (96 with Shift), the
/// page keys 96, Home goes to the lowest and End to the highest height, and Enter asks for the
/// default. A current height that is not a number leaves every key unhandled.
pub fn resolve_key(
    key: &str,
    shift: bool,
    current: Option<f64>,
    min: Option<f64>,
    max: Option<f64>,
) -> KeyResolution {
    let unhandled = KeyResolution {
        handled: false,
        height: None,
    };
    let Some(now) = finite(current) else {
        return unhandled;
    };
    let arrow_step = if shift { PAGE_STEP_PX } else { ARROW_STEP_PX };
    let to = |height: f64| KeyResolution {
        handled: true,
        height: clamp_height(Some(height), min, max),
    };
    match key {
        "ArrowUp" => to(now + arrow_step),
        "ArrowDown" => to(now - arrow_step),
        "PageUp" => to(now + PAGE_STEP_PX),
        "PageDown" => to(now - PAGE_STEP_PX),
        "Home" => to(0.0),
        "End" => to(MAX_SAFE_INTEGER),
        "Enter" => KeyResolution {
            handled: true,
            height: None,
        },
        _ => unhandled,
    }
}

/// The object of a stored document, when it is one that carries the schema version of this file.
/// `JSON.parse` of an empty or broken text, a value that is no object, and another or no schema
/// version all end the same way: nothing usable.
fn stored_object(raw: Option<&str>) -> Option<serde_json::Map<String, Value>> {
    let raw = raw.filter(|text| !text.is_empty())?;
    let parsed = parse_json(raw).ok()?;
    let Value::Object(object) = parsed else {
        return None;
    };
    let version = object.get("schema_version").and_then(Value::as_f64);
    (version == Some(SCHEMA_VERSION)).then_some(object)
}

/// `readPersistedHeight()` from the stored text: the height of a document with the right schema
/// version, if it is a usable height.
pub fn read_persisted_height(raw: Option<&str>) -> Option<f64> {
    let object = stored_object(raw)?;
    normalize_stored_height(object.get("height_px").and_then(Value::as_f64))
}

/// `readPersistedPinned()` from the stored text. The tray is pinned unless the stored document
/// says, with the right schema version, that `pinned` is the boolean `false`.
pub fn read_persisted_pinned(raw: Option<&str>) -> bool {
    match stored_object(raw) {
        None => true,
        Some(object) => object.get("pinned") != Some(&Value::Bool(false)),
    }
}

/// What `persistHeight(height)` does to storage.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum HeightWrite {
    /// `null`: forget the height.
    Remove,
    /// Write this text.
    Set(String),
    /// The height is not one that can be stored. Nothing is written.
    Refused,
}

/// The write that `persistHeight(height)` makes. `now_ms` is `Date.now()`.
pub fn height_write(height: Option<f64>, now_ms: f64) -> HeightWrite {
    let Some(height) = height else {
        return HeightWrite::Remove;
    };
    match normalize_stored_height(Some(height)) {
        None => HeightWrite::Refused,
        Some(stored) => HeightWrite::Set(format!(
            "{{\"schema_version\":1,\"height_px\":{},\"saved_at\":{}}}",
            number_to_string(stored),
            number_to_string(now_ms)
        )),
    }
}

/// What `persistPinned(pinned)` does to storage.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum PinWrite {
    /// Pinned is the default, so nothing is kept for it.
    Remove,
    Set(String),
}

/// The write that `persistPinned(pinned)` makes. Only the value `false` is stored, so `unpinned`
/// is true only for that.
pub fn pin_write(unpinned: bool, now_ms: f64) -> PinWrite {
    if !unpinned {
        return PinWrite::Remove;
    }
    PinWrite::Set(format!(
        "{{\"schema_version\":1,\"pinned\":false,\"saved_at\":{}}}",
        number_to_string(now_ms)
    ))
}

/// The top edge and the height of the list, as `getBoundingClientRect` gives them.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Rect {
    pub top: f64,
    pub height: f64,
}

/// What the dock needs from the page. Every method takes `&self`, because a pointer capture can
/// call back into the dock before the method returns.
pub trait DockPage {
    /// `list.getBoundingClientRect()`.
    fn list_rect(&self) -> Rect;
    /// `list.offsetHeight`.
    fn list_offset_height(&self) -> f64;
    /// `list.clientHeight`.
    fn list_client_height(&self) -> f64;
    /// `list.scrollHeight`.
    fn list_scroll_height(&self) -> f64;
    /// `window.innerHeight || 0`.
    fn window_inner_height(&self) -> f64;
    /// `typeof window.scrollBy === "function"`.
    fn can_scroll_by(&self) -> bool;
    /// `window.scrollBy(0, dy)`.
    fn scroll_by(&self, dy: f64);
    /// `document.documentElement.style.setProperty(name, value)`.
    fn set_root_var(&self, name: &str, value: &str);
    /// `document.documentElement.style.removeProperty(name)`.
    fn remove_root_var(&self, name: &str);
    /// `setAttribute` on the grip.
    fn set_handle_attr(&self, name: &str, value: &str);
    /// `classList.toggle(name, on)` on the tray.
    fn toggle_dock_class(&self, name: &str, on: bool);
    /// `setAttribute` on the pin button.
    fn set_pin_attr(&self, name: &str, value: &str);
    /// Add or remove the dragging class of the grip.
    fn set_dragging(&self, on: bool);
    /// `handle.setPointerCapture(id)`. The page ignores a refusal.
    fn capture_pointer(&self, id: i32);
    /// `handle.releasePointerCapture(id)`. The page ignores a refusal.
    fn release_pointer(&self, id: i32);
    /// `localStorage.getItem(key)`. `None` when the key is absent or storage refuses.
    fn stored(&self, key: &str) -> Option<String>;
    /// `localStorage.setItem(key, value)`. False when storage refuses.
    fn store(&self, key: &str, value: &str) -> bool;
    /// `localStorage.removeItem(key)`. False when storage refuses.
    fn forget(&self, key: &str) -> bool;
    /// `Date.now()`.
    fn now_ms(&self) -> f64;
}

/// A drag of the grip that has begun.
#[derive(Debug, Clone, Copy)]
struct Drag {
    pointer_id: i32,
    start_y: f64,
    start_height: f64,
    /// The height variable when the drag began, which comes back when the drag moved nothing.
    start_value: Option<f64>,
    min: f64,
    max: f64,
}

/// The binding of the old file: one tray, its grip and its pin button.
///
/// Make it with [`Dock::new`], which is `init()` of the old file. Dropping it is `destroy()`: the
/// page layer owns the listeners and drops them with the dock.
pub struct Dock<P: DockPage> {
    page: P,
    pinnable: bool,
    pinned: Cell<bool>,
    /// `manualHeight`: the height the reader chose, or none.
    manual: Cell<Option<f64>>,
    drag: Cell<Option<Drag>>,
}

impl<P: DockPage> Dock<P> {
    /// `init()` after the elements are found. `pinnable` is true when the page has both the tray
    /// and its button: a button without its tray, or a tray without its button, stays pinned.
    pub fn new(page: P, pinnable: bool) -> Self {
        let pinned = if pinnable {
            read_persisted_pinned(page.stored(PIN_STORAGE_KEY).as_deref())
        } else {
            true
        };
        let manual = read_persisted_height(page.stored(STORAGE_KEY).as_deref());
        let dock = Self {
            page,
            pinnable,
            pinned: Cell::new(pinned),
            manual: Cell::new(manual),
            drag: Cell::new(None),
        };
        dock.write_height(manual);
        dock.apply_pinned(pinned);
        dock
    }

    pub fn page(&self) -> &P {
        &self.page
    }

    pub fn is_pinned(&self) -> bool {
        self.pinned.get()
    }

    /// The height the reader chose, or `None` for the default.
    pub fn manual_height(&self) -> Option<f64> {
        self.manual.get()
    }

    fn current_height(&self) -> f64 {
        math_round(self.page.list_rect().height)
    }

    /// `heightBounds()`: the lowest height, and the highest, which is what the options need up to
    /// 70 percent of the window.
    fn height_bounds(&self) -> (f64, f64) {
        let natural = self.page.list_offset_height() - self.page.list_client_height()
            + self.page.list_scroll_height();
        let viewport_max =
            ((self.page.window_inner_height() * VIEWPORT_MAX_PERCENT) / 100.0).floor();
        (
            MIN_HEIGHT_PX,
            js_max(MIN_HEIGHT_PX, js_min(natural, viewport_max)),
        )
    }

    /// `sync`: tell the grip its range and value, and tell the page how much room to keep clear
    /// of a pinned tray. It runs when the grip gets the focus, when the window changes size and
    /// when the list does.
    pub fn sync(&self) {
        let (min, max) = self.height_bounds();
        let now = clamp_height(Some(self.current_height()), Some(min), Some(max));
        self.page
            .set_handle_attr("aria-valuemin", &number_to_string(min));
        self.page
            .set_handle_attr("aria-valuemax", &number_to_string(max));
        self.page
            .set_handle_attr("aria-valuenow", &number_to_string(now.unwrap_or(min)));
        let shown = self.page.list_offset_height();
        // An unpinned list is part of the message, so nothing has to be kept clear of it.
        let covered = if self.pinned.get() && shown > 0.0 {
            shown + RESERVE_MARGIN_PX
        } else {
            0.0
        };
        self.page
            .set_root_var(RESERVE_VAR, &format!("{}px", number_to_string(covered)));
    }

    fn apply_pinned(&self, next: bool) {
        self.pinned.set(next);
        if self.pinnable {
            self.page.toggle_dock_class(UNPINNED_CLASS, !next);
            self.page
                .set_pin_attr("aria-pressed", if next { "true" } else { "false" });
        }
        self.sync();
    }

    /// A click on the pin button: flip the choice and keep it. The old file listens for the click
    /// only when it has both the tray and the button, and so does this.
    pub fn on_pin_click(&self) {
        if !self.pinnable {
            return;
        }
        self.apply_pinned(!self.pinned.get());
        self.persist_pinned();
    }

    fn persist_pinned(&self) -> bool {
        let page = &self.page;
        match pin_write(!self.pinned.get(), page.now_ms()) {
            PinWrite::Remove => page.forget(PIN_STORAGE_KEY),
            PinWrite::Set(text) => page.store(PIN_STORAGE_KEY, &text),
        }
    }

    /// `persistHeight(height)`: true when the choice is kept, or forgotten for `None`.
    pub fn persist_height(&self, height: Option<f64>) -> bool {
        let page = &self.page;
        match height_write(height, page.now_ms()) {
            HeightWrite::Remove => page.forget(STORAGE_KEY),
            HeightWrite::Set(text) => page.store(STORAGE_KEY, &text),
            HeightWrite::Refused => false,
        }
    }

    /// `writeHeight`: remember the choice and write it to the variable of the stylesheet.
    fn write_height(&self, height: Option<f64>) {
        self.manual.set(height);
        match height {
            None => self.page.remove_root_var(HEIGHT_VAR),
            Some(height) => self
                .page
                .set_root_var(HEIGHT_VAR, &format!("{}px", number_to_string(height))),
        }
    }

    /// `resizeTo`: write the height, and when that moved the top edge of the list on screen, scroll
    /// the window by as much, so that the edge the reader holds stays under the pointer.
    fn resize_to(&self, height: Option<f64>) {
        let before = self.page.list_rect();
        self.write_height(height);
        let after = self.page.list_rect();
        let shift = math_round(after.height - before.height + (after.top - before.top));
        if shift != 0.0 && self.page.can_scroll_by() {
            self.page.scroll_by(shift);
        }
    }

    /// `pointerdown` on the grip. Gives true when the page has to stop the default action, which
    /// is a selection of text. Only the primary button starts a drag. An event with no `button`
    /// counts as one.
    pub fn on_pointer_down(&self, button: Option<i32>, pointer_id: i32, client_y: f64) -> bool {
        if button.is_some_and(|button| button != 0) {
            return false;
        }
        let (min, max) = self.height_bounds();
        self.drag.set(Some(Drag {
            pointer_id,
            start_y: client_y,
            start_height: self.current_height(),
            start_value: self.manual.get(),
            min,
            max,
        }));
        self.page.set_dragging(true);
        self.page.capture_pointer(pointer_id);
        true
    }

    /// `pointermove` on the grip.
    pub fn on_pointer_move(&self, pointer_id: i32, client_y: f64) {
        let Some(drag) = self.drag.get() else {
            return;
        };
        if pointer_id != drag.pointer_id {
            return;
        }
        let next = clamp_height(
            Some(drag.start_height + (drag.start_y - client_y)),
            Some(drag.min),
            Some(drag.max),
        );
        if next.is_some() {
            self.resize_to(next);
        }
    }

    /// `pointerup`, `pointercancel` and `lostpointercapture` on the grip. A drag that moved
    /// nothing puts back the choice it found. Every end of a drag writes the choice to storage,
    /// also one that moved nothing.
    pub fn on_pointer_end(&self, pointer_id: i32) {
        let Some(finished) = self.drag.get() else {
            return;
        };
        if pointer_id != finished.pointer_id {
            return;
        }
        self.drag.set(None);
        self.page.set_dragging(false);
        self.page.release_pointer(finished.pointer_id);
        if (self.current_height() - finished.start_height).abs() < 1.0 {
            self.write_height(finished.start_value);
        }
        self.sync();
        self.persist_height(self.manual.get());
    }

    /// `keydown` on the grip. Gives true when the page has to stop the default action.
    pub fn on_key_down(&self, key: &str, shift: bool) -> bool {
        let (min, max) = self.height_bounds();
        let result = resolve_key(
            key,
            shift,
            Some(self.current_height()),
            Some(min),
            Some(max),
        );
        if !result.handled {
            return false;
        }
        let before = self.current_height();
        let previous = self.manual.get();
        self.resize_to(result.height);
        if result.height.is_some() && (self.current_height() - before).abs() < 1.0 {
            // The key moved nothing (the list is at a limit, or shorter than the minimum): do not
            // remember its height.
            self.write_height(previous);
            self.sync();
            return true;
        }
        self.sync();
        self.persist_height(self.manual.get());
        true
    }

    /// `dblclick` on the grip: back to the default height, which is forgotten. Always stops the
    /// default action, which is a selection of a word.
    pub fn on_double_click(&self) -> bool {
        self.resize_to(None);
        self.sync();
        self.persist_height(self.manual.get());
        true
    }
}

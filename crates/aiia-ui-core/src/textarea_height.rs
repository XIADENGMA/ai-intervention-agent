//! The height memory of the message box. Port of `feedback_textarea_height.js`.
//!
//! The reader can drag the grip in the corner of the box to make it taller. The page keeps that
//! height and gives it back at the next visit. It keeps nothing else: a size that the box takes by
//! itself (its first size at load, a narrower window, a phone that turns) is not a choice of the
//! reader and is never saved. The one thing that tells a drag from the rest is the `height` of the
//! `style` attribute of the box. Only the grip writes it.
//!
//! The browser is behind [`HeightPage`]. The page layer owns the observer (or, where there is no
//! `ResizeObserver`, the `mouseup` and `touchend` listeners) and the timer of the debounce. It
//! restarts the timer of [`DEBOUNCE_MS`] on every report of a size change, and calls
//! [`HeightBinding::on_settled`] when the timer runs out.

use std::cell::RefCell;

use serde_json::Value;

use crate::jscompat::{number_to_string, parse_json};

/// The `localStorage` key of the height.
pub const STORAGE_KEY: &str = "aiia.feedbackTextareaHeight.v1";
pub const SCHEMA_VERSION: f64 = 1.0;
pub const MIN_HEIGHT_PX: f64 = 100.0;
pub const MAX_HEIGHT_PX: f64 = 800.0;
/// How long the page waits after the last report of a size change before it looks at the box.
pub const DEBOUNCE_MS: u32 = 150;
/// The id of the message box.
pub const TARGET_ID: &str = "feedback-text";

/// `_clamp(value)`: the height between 100 and 800 px. It does not round: a stored 312.5 stays.
pub fn clamp(value: f64) -> f64 {
    value.clamp(MIN_HEIGHT_PX, MAX_HEIGHT_PX)
}

/// `readPersistedHeight()` from the stored text. The height of a document with the right schema
/// version, if it is a finite number, clamped. `None` for anything else.
pub fn read_persisted_height(raw: Option<&str>) -> Option<f64> {
    let raw = raw.filter(|text| !text.is_empty())?;
    let Value::Object(object) = parse_json(raw).ok()? else {
        return None;
    };
    if object.get("schema_version").and_then(Value::as_f64) != Some(SCHEMA_VERSION) {
        return None;
    }
    let height = object.get("height_px").and_then(Value::as_f64)?;
    height.is_finite().then(|| clamp(height))
}

/// The text that `persistHeight(height)` writes. `None` when the height is no finite number, in
/// which case the page does not write at all. `now_ms` is `Date.now()`.
pub fn persist_text(height: f64, now_ms: f64) -> Option<String> {
    if !height.is_finite() {
        return None;
    }
    Some(format!(
        "{{\"schema_version\":1,\"height_px\":{},\"saved_at\":{}}}",
        number_to_string(clamp(height)),
        number_to_string(now_ms)
    ))
}

/// What the height memory needs from the page.
pub trait HeightPage {
    /// `textarea.style.height`, the empty text when there is none.
    fn inline_height(&self) -> String;
    /// `textarea.style.height = text`.
    fn set_inline_height(&self, text: &str);
    /// `textarea.offsetHeight`.
    fn offset_height(&self) -> f64;
    /// `localStorage.getItem(key)`. `None` when the key is absent or storage refuses.
    fn stored(&self, key: &str) -> Option<String>;
    /// `localStorage.setItem(key, value)`. False when storage refuses.
    fn store(&self, key: &str, value: &str) -> bool;
    /// `Date.now()`.
    fn now_ms(&self) -> f64;
}

/// `persistHeight(height)`: true when the height was written.
pub fn persist_height<P: HeightPage>(page: &P, height: f64) -> bool {
    match persist_text(height, page.now_ms()) {
        None => false,
        Some(text) => page.store(STORAGE_KEY, &text),
    }
}

/// `applyPersistedHeight(textarea)`: put the stored height in the `style` of the box.
fn apply_persisted<P: HeightPage>(page: &P) -> bool {
    let Some(height) = read_persisted_height(page.stored(STORAGE_KEY).as_deref()) else {
        return false;
    };
    page.set_inline_height(&format!("{}px", number_to_string(height)));
    true
}

/// The binding of the old file: the message box and the inline height that it accounted for.
pub struct HeightBinding<P: HeightPage> {
    page: P,
    /// The inline height this binding has accounted for: the one the box had when it was bound
    /// (the one applied from the store included) or the last one it looked at.
    inline: RefCell<String>,
}

impl<P: HeightPage> HeightBinding<P> {
    /// `init()` after the box is found: apply the stored height, then bind.
    pub fn new(page: P) -> Self {
        apply_persisted(&page);
        let inline = RefCell::new(page.inline_height());
        Self { page, inline }
    }

    pub fn page(&self) -> &P {
        &self.page
    }

    /// `applyPersistedHeight(textarea)` on the bound box. The height applied here is not a drag, so
    /// the binding takes it as accounted for. A second `init()` of the old file does this too.
    pub fn apply_persisted(&self) -> bool {
        let applied = apply_persisted(&self.page);
        if applied {
            *self.inline.borrow_mut() = self.page.inline_height();
        }
        applied
    }

    /// The debounce ran out. A drag of the grip is what changed the inline height, and only then
    /// is the rendered height looked at. A height outside the limits is not saved, and the
    /// inline height is accounted for all the same.
    pub fn on_settled(&self) {
        let inline = self.page.inline_height();
        if inline == *self.inline.borrow() {
            return;
        }
        *self.inline.borrow_mut() = inline;
        let height = self.page.offset_height();
        if (MIN_HEIGHT_PX..=MAX_HEIGHT_PX).contains(&height) {
            persist_height(&self.page, height);
        }
    }
}

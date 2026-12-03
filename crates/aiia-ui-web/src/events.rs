//! `addEventListener` as a guard.
//!
//! A [`Listener`] owns the closure that the browser calls. Dropping it removes the listener and
//! frees the closure, so no handler outlives the part of the page that wanted it.

use std::any::Any;

use wasm_bindgen::convert::FromWasmAbi;
use wasm_bindgen::prelude::*;
use web_sys::{CustomEvent, CustomEventInit, Event, EventInit, EventTarget, MouseEvent};

use crate::error::{WebError, warn};

#[must_use = "a listener is removed when its guard drops"]
pub struct Listener {
    target: EventTarget,
    kind: String,
    capture: bool,
    function: js_sys::Function,
    _closure: Box<dyn Any>,
}

impl Listener {
    /// Listen for `kind` on `target`. `E` is the event type the browser passes in: `Event`,
    /// `MouseEvent`, `KeyboardEvent`, `CustomEvent`, and so on.
    pub fn add<E>(
        target: &EventTarget,
        kind: &str,
        handler: impl FnMut(E) + 'static,
    ) -> Result<Self, WebError>
    where
        E: FromWasmAbi + 'static,
    {
        Self::register(target, kind, false, handler)
    }

    /// Like [`Listener::add`], in the capture phase. The removal uses the same flag, which the
    /// browser needs to find the listener again.
    pub fn add_capture<E>(
        target: &EventTarget,
        kind: &str,
        handler: impl FnMut(E) + 'static,
    ) -> Result<Self, WebError>
    where
        E: FromWasmAbi + 'static,
    {
        Self::register(target, kind, true, handler)
    }

    fn register<E>(
        target: &EventTarget,
        kind: &str,
        capture: bool,
        handler: impl FnMut(E) + 'static,
    ) -> Result<Self, WebError>
    where
        E: FromWasmAbi + 'static,
    {
        Self::register_boxed(target, kind, capture, Box::new(handler))
    }

    /// The part of `register` that does not depend on the type of the closure. Each call site has
    /// a closure of its own, and a copy of all this for each of them was the bulk of the code of
    /// every `init`. Now there is one copy for each type of event.
    #[inline(never)]
    fn register_boxed<E>(
        target: &EventTarget,
        kind: &str,
        capture: bool,
        handler: Box<dyn FnMut(E)>,
    ) -> Result<Self, WebError>
    where
        E: FromWasmAbi + 'static,
    {
        let closure = Closure::<dyn FnMut(E)>::wrap_assert_unwind_safe(handler);
        let function: js_sys::Function =
            closure.as_ref().unchecked_ref::<js_sys::Function>().clone();
        target
            .add_event_listener_with_callback_and_bool(kind, &function, capture)
            .map_err(|error| WebError::from_js(&error))?;
        Ok(Self {
            target: target.clone(),
            kind: kind.to_owned(),
            capture,
            function,
            _closure: Box::new(closure),
        })
    }
}

impl Drop for Listener {
    fn drop(&mut self) {
        if let Err(error) = self.target.remove_event_listener_with_callback_and_bool(
            &self.kind,
            &self.function,
            self.capture,
        ) {
            warn("removeEventListener", &error);
        }
    }
}

/// The `keyCode` that a browser reports for a key that an input method took. Safari still reports
/// it for the key that ends a composition, after `isComposing` has turned false.
pub const IME_KEY_CODE: u32 = 229;

/// A key that belongs to an input method. Every key handler of the page returns on it first, so an
/// Enter that confirms a candidate never submits, sends or picks.
pub fn is_ime_key(event: &web_sys::KeyboardEvent) -> bool {
    is_ime(event.is_composing(), event.key_code())
}

/// The rule of [`is_ime_key`] over the two values that it reads.
pub fn is_ime(is_composing: bool, key_code: u32) -> bool {
    is_composing || key_code == IME_KEY_CODE
}

/// `event.clientX` and `event.clientY` as doubles. `web-sys` gives them as `i32`, which cuts off the
/// fraction that a pointer event has on a zoomed page or a screen with a scale. The old code reads
/// them as doubles, and the rules that were replayed against it expect the fraction.
pub fn client_point(event: &MouseEvent) -> (f64, f64) {
    let read = |name: &str, fallback: i32| {
        js_sys::Reflect::get(event, &JsValue::from_str(name))
            .ok()
            .and_then(|value| value.as_f64())
            .unwrap_or_else(|| f64::from(fallback))
    };
    (
        read("clientX", event.client_x()),
        read("clientY", event.client_y()),
    )
}

/// Fire `new CustomEvent(name, { detail })` at `target`, as the page does for `aiia:langchange`.
/// The result is `false` when a listener called `preventDefault`.
pub fn dispatch_custom(
    target: &EventTarget,
    name: &str,
    detail: &JsValue,
) -> Result<bool, WebError> {
    let init = CustomEventInit::new();
    init.set_detail(detail);
    let event = CustomEvent::new_with_event_init_dict(name, &init)
        .map_err(|error| WebError::from_js(&error))?;
    target
        .dispatch_event(&event)
        .map_err(|error| WebError::from_js(&error))
}

/// Fire `new Event(name, { bubbles: true })` at `target`, as the page does for `input` after it
/// changes the text of a box by script. The result is `false` when a listener called
/// `preventDefault`, and also when the event could not be made.
pub fn dispatch_bubbling(target: &EventTarget, name: &str) -> bool {
    let init = EventInit::new();
    init.set_bubbles(true);
    Event::new_with_event_init_dict(name, &init)
        .ok()
        .and_then(|event| target.dispatch_event(&event).ok())
        .unwrap_or(false)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_composing_key_and_the_code_229_belong_to_the_input_method() {
        assert!(is_ime(true, 13));
        assert!(is_ime(false, IME_KEY_CODE));
        assert!(is_ime(true, IME_KEY_CODE));
        assert!(!is_ime(false, 13));
    }
}

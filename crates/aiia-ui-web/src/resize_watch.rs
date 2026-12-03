//! `ResizeObserver` as a guard.
//!
//! A [`ResizeWatch`] owns the observer and the closure that the browser calls. Dropping it
//! disconnects the observer and frees the closure. The browser reports the size of an element once
//! as soon as it is observed, and then at each change, so the callback runs at the start too.

use js_sys::Reflect;
use wasm_bindgen::prelude::*;
use web_sys::{Element, ResizeObserver};

use crate::error::WebError;

#[must_use = "an observer is disconnected when its guard drops"]
pub struct ResizeWatch {
    observer: ResizeObserver,
    _closure: Closure<dyn FnMut()>,
}

impl ResizeWatch {
    /// `typeof ResizeObserver !== "undefined"`. A page that runs in an old browser falls back to
    /// other events.
    pub fn is_supported() -> bool {
        Reflect::get(&js_sys::global(), &JsValue::from_str("ResizeObserver"))
            .map(|value| value.is_function())
            .unwrap_or(false)
    }

    /// Watch the size of `element`. The browser passes the entries and the observer to the
    /// callback, and the callback does not read them.
    pub fn observe(element: &Element, callback: impl FnMut() + 'static) -> Result<Self, WebError> {
        let closure = Closure::<dyn FnMut()>::new(callback);
        let observer = ResizeObserver::new(closure.as_ref().unchecked_ref())
            .map_err(|error| WebError::from_js(&error))?;
        observer.observe(element);
        Ok(Self {
            observer,
            _closure: closure,
        })
    }
}

impl Drop for ResizeWatch {
    fn drop(&mut self) {
        self.observer.disconnect();
    }
}

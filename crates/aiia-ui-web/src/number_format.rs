//! `new Intl.NumberFormat(locale).format(value)`.
//!
//! The call goes through `Reflect`, so a browser without `Intl`, and a locale that the browser
//! refuses, give `None` and not a panic. The old page falls back to the plain number in both
//! cases, and so do the callers of this function.

use js_sys::{Array, Function, Reflect};
use wasm_bindgen::{JsCast, JsValue};

/// The number as the browser writes it for `locale`, or in its own language when `locale` is
/// `None`. `None` when `Intl.NumberFormat` is missing or throws.
pub fn format(locale: Option<&str>, value: f64) -> Option<String> {
    let intl = Reflect::get(&js_sys::global(), &JsValue::from_str("Intl")).ok()?;
    if intl.is_undefined() || intl.is_null() {
        return None;
    }
    let constructor = Reflect::get(&intl, &JsValue::from_str("NumberFormat"))
        .ok()?
        .dyn_into::<Function>()
        .ok()?;
    let arguments = Array::new();
    if let Some(locale) = locale {
        arguments.push(&JsValue::from_str(locale));
    }
    let formatter = Reflect::construct(&constructor, &arguments).ok()?;
    let format = Reflect::get(&formatter, &JsValue::from_str("format"))
        .ok()?
        .dyn_into::<Function>()
        .ok()?;
    format
        .call1(&formatter, &JsValue::from_f64(value))
        .ok()?
        .as_string()
}

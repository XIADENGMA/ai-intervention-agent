//! `new Intl.NumberFormat(locale, options).format(value)`.
//!
//! The call goes through `Reflect`, so a browser without `Intl`, and a locale that the browser
//! refuses, give `None` and not a panic. The old page falls back to the plain number in both
//! cases, and so do the callers of this function.

use js_sys::{Array, Function, Object, Reflect};
use wasm_bindgen::{JsCast, JsValue};

/// `new Intl[name](...arguments)`. `None` when `Intl` or the constructor is missing, or when the
/// constructor throws, which a locale that the browser refuses does.
pub(crate) fn construct_intl(name: &str, arguments: &Array) -> Option<JsValue> {
    let intl = Reflect::get(&js_sys::global(), &JsValue::from_str("Intl")).ok()?;
    if intl.is_undefined() || intl.is_null() {
        return None;
    }
    let constructor = Reflect::get(&intl, &JsValue::from_str(name))
        .ok()?
        .dyn_into::<Function>()
        .ok()?;
    Reflect::construct(&constructor, arguments).ok()
}

/// `object[method](argument)`, as text. `None` when the method is missing, throws, or does not
/// answer with a string.
pub(crate) fn call_for_text(object: &JsValue, method: &str, argument: &JsValue) -> Option<String> {
    let method = Reflect::get(object, &JsValue::from_str(method))
        .ok()?
        .dyn_into::<Function>()
        .ok()?;
    method.call1(object, argument).ok()?.as_string()
}

/// The number as the browser writes it for `locale`, or in its own language when `locale` is
/// `None`. `None` when `Intl.NumberFormat` is missing or throws.
pub fn format(locale: Option<&str>, value: f64) -> Option<String> {
    let arguments = Array::new();
    if let Some(locale) = locale {
        arguments.push(&JsValue::from_str(locale));
    }
    let formatter = construct_intl("NumberFormat", &arguments)?;
    call_for_text(&formatter, "format", &JsValue::from_f64(value))
}

/// `AIIA_I18N.formatNumber(value, { maximumFractionDigits })`: the same call with the option that
/// the old helper passes.
pub fn format_with_fraction_digits(
    locale: &str,
    value: f64,
    max_fraction_digits: u32,
) -> Option<String> {
    let options = Object::new();
    Reflect::set(
        &options,
        &JsValue::from_str("maximumFractionDigits"),
        &JsValue::from_f64(f64::from(max_fraction_digits)),
    )
    .ok()?;
    let arguments = Array::of2(&JsValue::from_str(locale), &options);
    let formatter = construct_intl("NumberFormat", &arguments)?;
    call_for_text(&formatter, "format", &JsValue::from_f64(value))
}

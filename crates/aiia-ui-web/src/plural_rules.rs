//! `new Intl.PluralRules(locale, options).select(value)`.
//!
//! `i18n.js` makes a cardinal rule with `new Intl.PluralRules(lang)` and an ordinal one with
//! `new Intl.PluralRules(lang, { type: "ordinal" })`. A browser without `Intl.PluralRules`, and a
//! language that it refuses, give `None`, and the caller takes the plain rule: one for exactly 1
//! and other for the rest of the cardinals, other for every ordinal.

use js_sys::{Array, Object, Reflect};
use wasm_bindgen::JsValue;

use crate::number_format::{call_for_text, construct_intl};

/// The category name that the browser gives `value` in `locale`: `zero`, `one`, `two`, `few`,
/// `many` or `other`. `None` when `Intl.PluralRules` is missing or throws.
pub fn select(locale: &str, ordinal: bool, value: f64) -> Option<String> {
    let arguments = Array::new();
    arguments.push(&JsValue::from_str(locale));
    if ordinal {
        let options = Object::new();
        Reflect::set(
            &options,
            &JsValue::from_str("type"),
            &JsValue::from_str("ordinal"),
        )
        .ok()?;
        arguments.push(&options);
    }
    let rules = construct_intl("PluralRules", &arguments)?;
    call_for_text(&rules, "select", &JsValue::from_f64(value))
}

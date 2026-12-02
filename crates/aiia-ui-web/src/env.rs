//! Facts about the page and the browser that the boot reads once: the address, the language of
//! the browser, and the values that the inline scripts of the shell leave on `window`.
//!
//! Each reader gives `None` for a value that is absent or empty, as the old scripts treat it.
//! A browser that throws on the lookup counts as absent.

use js_sys::{JsString, Reflect};
use wasm_bindgen::prelude::wasm_bindgen;
use wasm_bindgen::{JsCast, JsValue};
use web_sys::UrlSearchParams;

use crate::dom;

#[wasm_bindgen]
extern "C" {
    /// The global `String` function, called as a function. `String(value)` gives the text of any
    /// value, and `Reflect` alone cannot do that.
    #[wasm_bindgen(js_name = String)]
    fn js_string(value: &JsValue) -> JsString;
}

/// `window.location.search`, with its leading `?`. Empty when the address has no query.
pub fn location_search() -> String {
    dom::window()
        .ok()
        .and_then(|window| window.location().search().ok())
        .unwrap_or_default()
}

/// `new URLSearchParams(search).get(name)`: the first value of the first parameter with that
/// name, decoded.
pub fn query_param(search: &str, name: &str) -> Option<String> {
    UrlSearchParams::new_with_str(search).ok()?.get(name)
}

/// `navigator.language`.
pub fn navigator_language() -> Option<String> {
    dom::window()
        .ok()?
        .navigator()
        .language()
        .filter(|language| !language.is_empty())
}

fn window_value(name: &str) -> Option<JsValue> {
    let window = dom::window().ok()?;
    Reflect::get(window.unchecked_ref(), &JsValue::from_str(name)).ok()
}

/// `String(window[name])` when the value is truthy, else `None`.
pub fn window_text(name: &str) -> Option<String> {
    let value = window_value(name)?;
    if value.is_falsy() {
        return None;
    }
    js_string(&value).as_string()
}

/// `window[name]` as JSON, when it is a value that `JSON.stringify` can write. The inline
/// scripts of the shell leave plain data there, such as the locale table, so a copy through JSON
/// loses nothing.
pub fn window_json(name: &str) -> Option<serde_json::Value> {
    let value = window_value(name)?;
    if value.is_undefined() {
        return None;
    }
    let text = js_sys::JSON::stringify(&value).ok()?.as_string()?;
    serde_json::from_str(&text).ok()
}

//! Calls through `Reflect` into the objects that the page does not own: Prism and MathJax.
//!
//! Both are scripts that may be missing: a blocked file, a failed load, a page that has not run
//! them yet. A typed binding would trap on a missing global, so every lookup here gives `None`
//! and the caller goes on without the script, as the old page did with `typeof Prism !==
//! "undefined"`.

use js_sys::{Array, Function, Reflect};
use wasm_bindgen::{JsCast, JsValue};
use web_sys::console;

fn key(name: &str) -> JsValue {
    JsValue::from_str(name)
}

/// A value that is neither `undefined` nor `null`.
pub fn present(value: JsValue) -> Option<JsValue> {
    if value.is_undefined() || value.is_null() {
        None
    } else {
        Some(value)
    }
}

/// `window[name]`, or `None` when it is `undefined` or `null`.
pub fn global(name: &str) -> Option<JsValue> {
    let window = web_sys::window()?;
    present(Reflect::get(&window, &key(name)).ok()?)
}

/// `Boolean(window[name])`.
pub fn global_flag(name: &str) -> bool {
    global(name).is_some_and(|value| value.is_truthy())
}

/// `target[name]`, or `None` when it is `undefined` or `null`.
pub fn get(target: &JsValue, name: &str) -> Option<JsValue> {
    present(Reflect::get(target, &key(name)).ok()?)
}

/// `target[name] = value`. Gives `false` when the browser refuses.
pub fn set(target: &JsValue, name: &str, value: &JsValue) -> bool {
    Reflect::set(target, &key(name), value).unwrap_or(false)
}

/// `window[name] = value`.
pub fn set_global(name: &str, value: &JsValue) -> bool {
    match web_sys::window() {
        Some(window) => set(&window, name, value),
        None => false,
    }
}

/// `target[method](...args)` with `target` as `this`. The error is what the call threw, or a
/// message when `method` is not a function.
pub fn call(target: &JsValue, method: &str, args: &[&JsValue]) -> Result<JsValue, JsValue> {
    let function: Function = Reflect::get(target, &key(method))?
        .dyn_into()
        .map_err(|_| JsValue::from_str(&format!("{method} is not a function")))?;
    let list = Array::new();
    for arg in args {
        list.push(arg);
    }
    function.apply(target, &list)
}

/// `console.debug(first)` when `window.AIIA_DEBUG` is set: `_debugLog` of `multi_task.js`.
pub fn debug_log(message: &str) {
    if global_flag("AIIA_DEBUG") {
        console::debug_1(&key(message));
    }
}

/// `console.warn(what, error)`.
pub fn warn(what: &str, error: &JsValue) {
    console::warn_2(&key(what), error);
}

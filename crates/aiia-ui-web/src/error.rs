use wasm_bindgen::{JsCast, JsValue};

/// A browser call that failed. The page keeps the text, not the `JsValue`, so an error can cross
/// an `await` and show up in a log without holding a JavaScript object.
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub enum WebError {
    #[error("the page has no window")]
    NoWindow,
    #[error("the page has no document")]
    NoDocument,
    #[error("the browser refused the call: {0}")]
    Js(String),
}

impl WebError {
    /// Read the message out of whatever a call threw: an `Error`, a string or something else.
    pub fn from_js(value: &JsValue) -> Self {
        Self::Js(describe(value))
    }
}

pub(crate) fn describe(value: &JsValue) -> String {
    if let Some(error) = value.dyn_ref::<js_sys::Error>() {
        return String::from(error.message());
    }
    if let Some(text) = value.as_string() {
        return text;
    }
    "an exception that is not an Error".to_owned()
}

/// Log a failure that the caller can do nothing about, for example a refused `classList.add`.
/// A silent `let _ =` would hide a programming error, and a panic would take the page down.
pub(crate) fn warn(context: &str, value: &JsValue) {
    web_sys::console::warn_2(&JsValue::from_str(context), value);
}

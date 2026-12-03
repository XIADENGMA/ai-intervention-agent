//! Read text from the clipboard, as `insertCodeFromClipboard` of `app.js` does.
//!
//! Safari lets a clipboard read through only when the call starts inside the click handler.
//! [`begin_read`] therefore makes the call at once, and the waiting goes to
//! [`PendingRead::finish`]:
//!
//! ```text
//! let pending = clipboard_read::begin_read();   // in the handler, before any await
//! spawn_local(async move { let text = pending.finish().await; /* use the result */ });
//! ```
//!
//! The lookup goes through `Reflect` because `navigator.clipboard` does not exist on an insecure
//! page, and a typed call on `undefined` would trap.

use js_sys::{Function, Promise, Reflect};
use wasm_bindgen::{JsCast, JsValue};
use wasm_bindgen_futures::JsFuture;

use crate::dom;

/// What a failed read threw: `error.name` and `error.message`, each as text, empty when the
/// thrown value had none.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ReadError {
    pub name: String,
    pub message: String,
}

impl ReadError {
    fn from_js(value: &JsValue) -> Self {
        let read = |key: &str| {
            Reflect::get(value, &JsValue::from_str(key))
                .ok()
                .and_then(|field| field.as_string())
                .unwrap_or_default()
        };
        Self {
            name: read("name"),
            message: read("message"),
        }
    }
}

/// `window.isSecureContext`. A page without a window is not a secure context.
pub fn is_secure_context() -> bool {
    dom::window().is_ok_and(|window| window.is_secure_context())
}

fn clipboard() -> Option<JsValue> {
    let navigator = dom::window().ok()?.navigator();
    let clipboard = Reflect::get(&navigator, &JsValue::from_str("clipboard")).ok()?;
    (!clipboard.is_undefined() && !clipboard.is_null()).then_some(clipboard)
}

fn read_function(clipboard: &JsValue) -> Option<Function> {
    Reflect::get(clipboard, &JsValue::from_str("readText"))
        .ok()?
        .dyn_into()
        .ok()
}

/// `navigator.clipboard && typeof navigator.clipboard.readText === "function"`.
pub fn can_read() -> bool {
    clipboard().is_some_and(|clipboard| read_function(&clipboard).is_some())
}

/// A read that has started.
pub enum PendingRead {
    /// The call threw before it returned a promise.
    Failed(ReadError),
    Waiting(Promise),
}

/// Start the read. Call it from inside the user's gesture, before the first `await`. The caller
/// checks [`can_read`] first. Without a clipboard the result is a failure with no name.
pub fn begin_read() -> PendingRead {
    let Some(clipboard) = clipboard() else {
        return PendingRead::Failed(ReadError::from_js(&JsValue::UNDEFINED));
    };
    let Some(read) = read_function(&clipboard) else {
        return PendingRead::Failed(ReadError::from_js(&JsValue::UNDEFINED));
    };
    match read.call0(&clipboard) {
        Err(thrown) => PendingRead::Failed(ReadError::from_js(&thrown)),
        Ok(value) => match value.dyn_into::<Promise>() {
            Ok(promise) => PendingRead::Waiting(promise),
            // `await` of a plain value gives the value, so a function that returns a string is
            // read as if it had resolved to it.
            Err(plain) => PendingRead::Waiting(Promise::resolve(&plain)),
        },
    }
}

impl PendingRead {
    /// Wait for the text. A value that is not a string is read as the empty text, which the page
    /// treats as an empty clipboard.
    pub async fn finish(self) -> Result<String, ReadError> {
        match self {
            Self::Failed(error) => Err(error),
            Self::Waiting(promise) => match JsFuture::from(promise).await {
                Ok(value) => Ok(value.as_string().unwrap_or_default()),
                Err(thrown) => Err(ReadError::from_js(&thrown)),
            },
        }
    }
}

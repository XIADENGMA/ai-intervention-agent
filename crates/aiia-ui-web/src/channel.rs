//! `BroadcastChannel` as a guard.
//!
//! Tabs of one origin talk through a named channel. This is the raw wrapper: a message is a
//! `JsValue`, and the code that uses the channel decides its shape (`features.md` F-041).

use wasm_bindgen::JsValue;
use web_sys::{BroadcastChannel, MessageEvent};

use crate::error::WebError;
use crate::events::Listener;

/// An open channel. Dropping it removes the listener and closes the channel.
#[must_use = "the channel closes when its guard drops"]
pub struct Channel {
    inner: BroadcastChannel,
    _listener: Listener,
}

impl Channel {
    /// Open the channel `name` and call `on_message` with the data of each message that another
    /// tab posts. A tab does not receive its own messages.
    pub fn open(
        name: &str,
        mut on_message: impl FnMut(JsValue) + 'static,
    ) -> Result<Self, WebError> {
        let inner = BroadcastChannel::new(name).map_err(|error| WebError::from_js(&error))?;
        let listener = Listener::add(inner.as_ref(), "message", move |event: MessageEvent| {
            on_message(event.data());
        })?;
        Ok(Self {
            inner,
            _listener: listener,
        })
    }

    pub fn post(&self, message: &JsValue) -> Result<(), WebError> {
        self.inner
            .post_message(message)
            .map_err(|error| WebError::from_js(&error))
    }

    /// Post a JSON text as the object it describes, as `postMessage({ ... })` would.
    pub fn post_json(&self, json: &str) -> Result<(), WebError> {
        let value = js_sys::JSON::parse(json).map_err(|error| WebError::from_js(&error))?;
        self.post(&value)
    }
}

impl Drop for Channel {
    fn drop(&mut self) {
        self.inner.close();
    }
}

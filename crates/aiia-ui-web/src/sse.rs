//! `EventSource` as a guard.
//!
//! This is the raw wrapper. It opens the stream, passes each named event to a handler and closes
//! the stream on drop. The rules that drive it (which tab owns the stream, when to reconnect,
//! what a gap means) belong to the code that uses it.

use wasm_bindgen::JsCast;
use web_sys::{EventSource, EventSourceInit, MessageEvent};

use crate::error::WebError;
use crate::events::Listener;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ReadyState {
    Connecting,
    Open,
    Closed,
}

impl ReadyState {
    fn from_code(code: u16) -> Self {
        match code {
            0 => Self::Connecting,
            1 => Self::Open,
            _ => Self::Closed,
        }
    }
}

/// One event of the stream.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SseMessage {
    /// The event name, `message` when the server names none.
    pub name: String,
    pub data: String,
    pub last_event_id: String,
}

/// An open stream. Dropping it removes the listeners and closes the connection, so the browser
/// does not reconnect.
#[must_use = "the stream closes when its guard drops"]
pub struct EventStream {
    source: EventSource,
    _listeners: Vec<Listener>,
}

impl EventStream {
    /// Open `url` and call `on_event` for each event whose name is in `names`. `on_open` runs
    /// when a connection is made, again after each automatic reconnect. `on_error` runs when the
    /// connection fails. The browser retries by itself unless the stream is closed, and
    /// [`EventStream::ready_state`] tells which.
    pub fn open(
        url: &str,
        names: &[&str],
        on_event: impl FnMut(SseMessage) + 'static,
        mut on_open: impl FnMut() + 'static,
        mut on_error: impl FnMut() + 'static,
    ) -> Result<Self, WebError> {
        let init = EventSourceInit::new();
        init.set_with_credentials(false);
        let source = EventSource::new_with_event_source_init_dict(url, &init)
            .map_err(|error| WebError::from_js(&error))?;
        let target: &web_sys::EventTarget = source.as_ref();
        let mut listeners = Vec::with_capacity(names.len() + 2);

        listeners.push(Listener::add(target, "open", move |_: web_sys::Event| {
            on_open()
        })?);
        listeners.push(Listener::add(target, "error", move |_: web_sys::Event| {
            on_error()
        })?);

        let shared = std::rc::Rc::new(std::cell::RefCell::new(on_event));
        for name in names {
            let handler = std::rc::Rc::clone(&shared);
            let name_owned = (*name).to_owned();
            listeners.push(Listener::add(
                target,
                name,
                move |event: web_sys::Event| {
                    let Some(message) = event.dyn_ref::<MessageEvent>() else {
                        return;
                    };
                    let message = SseMessage {
                        name: name_owned.clone(),
                        data: message.data().as_string().unwrap_or_default(),
                        last_event_id: message.last_event_id(),
                    };
                    (handler.borrow_mut())(message);
                },
            )?);
        }
        Ok(Self {
            source,
            _listeners: listeners,
        })
    }

    pub fn ready_state(&self) -> ReadyState {
        ReadyState::from_code(self.source.ready_state())
    }

    pub fn close(&self) {
        self.source.close();
    }
}

impl Drop for EventStream {
    fn drop(&mut self) {
        self.source.close();
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn ready_state_codes_follow_the_eventsource_constants() {
        assert_eq!(ReadyState::from_code(0), ReadyState::Connecting);
        assert_eq!(ReadyState::from_code(1), ReadyState::Open);
        assert_eq!(ReadyState::from_code(2), ReadyState::Closed);
    }
}

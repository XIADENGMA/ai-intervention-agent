//! What the driver asks of the browser besides `fetch`, storage and timers: the task stream, the
//! channel between tabs, the events of the page, the address and a reload.
//!
//! The driver codes against [`Browser`]. [`WebBrowser`] is the page. A test uses the fake in
//! `fakes.rs`, which runs on the host.

use std::any::Any;
use std::rc::Rc;

use aiia_ui_core::live::{ChannelSupport, PageEvent};
use aiia_ui_web::channel::Channel;
use aiia_ui_web::events::Listener;
use aiia_ui_web::sse::EventStream;
use aiia_ui_web::{dom, env, visibility};
use js_sys::Reflect;
use serde_json::Value;
use wasm_bindgen::JsValue;

/// What a stream tells the driver.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum SourceEvent {
    /// The connection opened, again after each automatic reconnect of the browser.
    Open,
    Error,
    Message {
        name: String,
        data: String,
        last_event_id: String,
    },
}

/// What a page event tells the driver.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PageNotice {
    Visibility { hidden: bool },
    BeforeUnload,
    Online,
    PageShow { persisted: bool },
}

/// A channel to the other tabs. Dropping it closes the channel.
pub trait ChannelPort {
    /// Send `message` to the other tabs. `false` when the browser refused.
    fn post(&self, message: &Value) -> bool;
}

pub trait Browser {
    /// `document.hidden`.
    fn hidden(&self) -> bool;
    /// `typeof EventSource !== "undefined"`.
    fn event_source_supported(&self) -> bool;
    /// Whether a channel of this name can be opened. The probe opens one and closes it again.
    fn probe_channel(&self, name: &str) -> ChannelSupport;
    /// `new URLSearchParams(location.search).get(name)`.
    fn query_param(&self, name: &str) -> Option<String>;
    /// `Math.random()`.
    fn random(&self) -> f64;
    /// `new EventSource(url)` with a listener for each of `names`. Dropping the guard closes the
    /// stream. An `Err` carries the reason that the browser gave.
    fn open_source(
        &self,
        url: &str,
        names: &[&str],
        on_event: Rc<dyn Fn(SourceEvent)>,
    ) -> Result<Box<dyn Any>, String>;
    /// `new BroadcastChannel(name)`. `on_message` gets the data of each message as JSON.
    fn open_channel(
        &self,
        name: &str,
        on_message: Rc<dyn Fn(Value)>,
    ) -> Result<Box<dyn ChannelPort>, String>;
    /// Listen for one kind of page event. Dropping the guard removes the listener.
    fn listen(
        &self,
        event: PageEvent,
        on_notice: Rc<dyn Fn(PageNotice)>,
    ) -> Result<Box<dyn Any>, String>;
    /// `refreshPageSafely()` (`app.js:2195-2213`): reload, and when that throws go to the origin,
    /// and when that throws too go to a blank page.
    fn reload(&self);
    /// `console.warn`: a thing that failed and that the page carries on without.
    fn warn(&self, message: &str);
    /// `console.error(what, detail)`: a load that failed, with the reason as a second argument.
    fn error(&self, what: &str, detail: &str);
}

/// The names that the page listens for on the task stream. The browser gives `open` and `error`
/// besides.
pub const STREAM_EVENTS: &[&str] = &["task_changed", "config_changed", "gap_warning", "heartbeat"];

/// The browser of the page.
#[derive(Debug, Clone, Copy, Default)]
pub struct WebBrowser;

/// `typeof name !== "undefined"`. A global that exists with the value `undefined` counts as
/// missing, which is how a page or a test takes a feature away.
fn has_global(name: &str) -> bool {
    dom::window()
        .ok()
        .and_then(|window| Reflect::get(&window, &JsValue::from_str(name)).ok())
        .is_some_and(|value| !value.is_undefined())
}

/// The data of a message as JSON, or `None` when it has none that JSON can hold.
fn json_of(data: &JsValue) -> Option<Value> {
    let text = js_sys::JSON::stringify(data).ok()?.as_string()?;
    serde_json::from_str(&text).ok()
}

struct WebChannel(Channel);

impl ChannelPort for WebChannel {
    fn post(&self, message: &Value) -> bool {
        let Ok(text) = serde_json::to_string(message) else {
            return false;
        };
        self.0.post_json(&text).is_ok()
    }
}

fn boxed<T: 'static>(guard: T) -> Box<dyn Any> {
    Box::new(guard)
}

impl Browser for WebBrowser {
    fn hidden(&self) -> bool {
        visibility::is_hidden()
    }

    fn event_source_supported(&self) -> bool {
        has_global("EventSource")
    }

    fn probe_channel(&self, name: &str) -> ChannelSupport {
        if !has_global("BroadcastChannel") {
            return ChannelSupport::None;
        }
        // The probe is dropped at once, which closes it.
        match Channel::open(name, |_| {}) {
            Ok(_) => ChannelSupport::Works,
            Err(_) => ChannelSupport::Broken,
        }
    }

    fn query_param(&self, name: &str) -> Option<String> {
        env::query_param(&env::location_search(), name)
    }

    fn random(&self) -> f64 {
        js_sys::Math::random()
    }

    fn open_source(
        &self,
        url: &str,
        names: &[&str],
        on_event: Rc<dyn Fn(SourceEvent)>,
    ) -> Result<Box<dyn Any>, String> {
        let on_open = Rc::clone(&on_event);
        let on_error = Rc::clone(&on_event);
        EventStream::open(
            url,
            names,
            move |message| {
                on_event(SourceEvent::Message {
                    name: message.name,
                    data: message.data,
                    last_event_id: message.last_event_id,
                });
            },
            move || on_open(SourceEvent::Open),
            move || on_error(SourceEvent::Error),
        )
        .map(boxed)
        .map_err(|error| error.to_string())
    }

    fn open_channel(
        &self,
        name: &str,
        on_message: Rc<dyn Fn(Value)>,
    ) -> Result<Box<dyn ChannelPort>, String> {
        Channel::open(name, move |data| {
            if let Some(value) = json_of(&data) {
                on_message(value);
            }
        })
        .map(|channel| Box::new(WebChannel(channel)) as Box<dyn ChannelPort>)
        .map_err(|error| error.to_string())
    }

    fn listen(
        &self,
        event: PageEvent,
        on_notice: Rc<dyn Fn(PageNotice)>,
    ) -> Result<Box<dyn Any>, String> {
        let window = dom::window().map_err(|error| error.to_string())?;
        let target: &web_sys::EventTarget = window.as_ref();
        let listener = match event {
            PageEvent::VisibilityChange => {
                return visibility::on_change(move |hidden| {
                    on_notice(PageNotice::Visibility { hidden });
                })
                .map(boxed)
                .map_err(|error| error.to_string());
            }
            PageEvent::BeforeUnload => {
                Listener::add(target, "beforeunload", move |_: web_sys::Event| {
                    on_notice(PageNotice::BeforeUnload);
                })
            }
            PageEvent::Online => Listener::add(target, "online", move |_: web_sys::Event| {
                on_notice(PageNotice::Online);
            }),
            PageEvent::PageShow => {
                Listener::add(target, "pageshow", move |event: web_sys::Event| {
                    // `persisted` is on `PageTransitionEvent`, which the wrapper has no feature
                    // for. A plain lookup reads the same property.
                    let persisted = Reflect::get(&event, &JsValue::from_str("persisted"))
                        .ok()
                        .and_then(|value| value.as_bool())
                        .unwrap_or(false);
                    on_notice(PageNotice::PageShow { persisted });
                })
            }
        };
        listener.map(boxed).map_err(|error| error.to_string())
    }

    fn reload(&self) {
        let Ok(window) = dom::window() else {
            return;
        };
        let location = window.location();
        let Err(reload_error) = location.reload() else {
            return;
        };
        web_sys::console::error_2(&JsValue::from_str("Page reload failed:"), &reload_error);
        let redirected = location
            .origin()
            .and_then(|origin| location.set_href(&origin));
        let Err(redirect_error) = redirected else {
            return;
        };
        web_sys::console::error_2(&JsValue::from_str("Page redirect failed:"), &redirect_error);
        if let Err(blank_error) = location.set_href("about:blank") {
            web_sys::console::error_2(
                &JsValue::from_str("All page navigation failed:"),
                &blank_error,
            );
        }
    }

    fn warn(&self, message: &str) {
        web_sys::console::warn_1(&JsValue::from_str(message));
    }

    fn error(&self, what: &str, detail: &str) {
        web_sys::console::error_2(&JsValue::from_str(what), &JsValue::from_str(detail));
    }
}

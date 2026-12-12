//! The browser calls behind notifications: the `Notification` API, the service worker that shows
//! them, vibration, the facts about the page that the notification manager reads, and the
//! listeners on `document` that it needs.
//!
//! The manager reaches the browser through two traits. [`Page`] is the page itself: its address,
//! its title, whether the person has used it, and the console. [`System`] is the notification
//! machinery: permission, the service worker and the page notification. [`WebPage`] and
//! [`WebSystem`] are the real ones. [`doubles`] holds stand-ins that run on the host and write
//! what happens to a [`doubles::Trace`], so a test can compare it with a recording of the old
//! page.
//!
//! A call that the browser lets only a gesture make, such as `Notification.requestPermission()`,
//! happens when the method is called and not when its future is first polled. The caller must
//! then call the method inside the gesture handler.

use std::any::Any;
use std::cell::Cell;
use std::future::Future;
use std::pin::Pin;
use std::rc::Rc;

use js_sys::{Array, Function, Object, Reflect};
use wasm_bindgen::JsCast;
use wasm_bindgen::prelude::*;
use wasm_bindgen_futures::JsFuture;
use web_sys::{EventTarget, Notification, NotificationOptions, NotificationPermission};

use crate::dom;
use crate::error::WebError;
use crate::events::dispatch_custom;

/// A future that no thread needs to share, as the page runs on one thread.
pub type LocalFuture<T> = Pin<Box<dyn Future<Output = T>>>;

/// The script of the service worker. The server sends it with `Service-Worker-Allowed: /`.
pub const WORKER_URL: &str = "/notification-service-worker.js";

/// The event that `window` gets when the permission changes. The settings dialog listens.
pub const PERMISSION_EVENT: &str = "notification-permission-changed";

/// `Notification.permission`.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Permission {
    Default,
    Granted,
    Denied,
}

impl Permission {
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::Default => "default",
            Self::Granted => "granted",
            Self::Denied => "denied",
        }
    }

    /// The browser's own word. A word that is not one of the three counts as `default`, the state
    /// in which the page may still ask.
    pub fn parse(text: &str) -> Self {
        match text {
            "granted" => Self::Granted,
            "denied" => Self::Denied,
            _ => Self::Default,
        }
    }
}

impl From<NotificationPermission> for Permission {
    fn from(permission: NotificationPermission) -> Self {
        match permission {
            NotificationPermission::Granted => Self::Granted,
            NotificationPermission::Denied => Self::Denied,
            _ => Self::Default,
        }
    }
}

/// How a listener on `document` is added.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct ListenOptions {
    pub passive: bool,
    /// The browser removes the listener after its first call.
    pub once: bool,
}

/// The two levels of the console that the manager writes. The old page also wrote `debug` lines,
/// which nothing depends on, and the port leaves them out.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Level {
    Warn,
    Error,
}

/// What one system notification says. The service worker and the page `Notification` take the
/// same options object, which [`WebSystem`] and [`WebWorker`] build from this.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SystemNotice {
    pub title: String,
    pub body: String,
    pub icon: String,
    pub tag: String,
    pub require_interaction: bool,
    pub silent: bool,
    /// `data.url`, where a click on the notification goes.
    pub url: String,
}

/// The page and its console.
pub trait Page {
    /// `navigator.userAgent`.
    fn user_agent(&self) -> String;
    /// `window.location.href`.
    fn href(&self) -> String;
    /// `window.isSecureContext`, when the browser gives a boolean.
    fn secure_context(&self) -> Option<bool>;
    /// `navigator.userActivation.isActive`. `None` when the browser has no such object.
    fn user_active(&self) -> Option<bool>;
    /// `navigator.userActivation.hasBeenActive`.
    fn has_been_active(&self) -> Option<bool>;
    /// The tab is in the background or the window has no focus. `false` when the check throws.
    fn is_away(&self) -> bool;
    fn title(&self) -> String;
    fn set_title(&self, title: &str);
    /// `window.focus()`.
    fn focus_window(&self);
    /// `'vibrate' in navigator`.
    fn can_vibrate(&self) -> bool;
    /// `navigator.vibrate(pattern)`.
    fn vibrate(&self, pattern: &[u32]) -> Result<(), WebError>;
    /// Fire [`PERMISSION_EVENT`] at `window`.
    fn announce_permission(&self, permission: Permission);
    /// `document.addEventListener(kind, handler, options)`. Dropping the guard removes it.
    fn listen_document(
        &self,
        kind: &str,
        options: ListenOptions,
        handler: Rc<dyn Fn()>,
    ) -> Result<Box<dyn Any>, WebError>;
    /// `window.addEventListener(kind, handler, options)`. Dropping the guard removes it.
    fn listen_window(
        &self,
        kind: &str,
        options: ListenOptions,
        handler: Rc<dyn Fn()>,
    ) -> Result<Box<dyn Any>, WebError>;
    /// `console.warn` or `console.error`, with the detail as the second argument.
    fn log(&self, level: Level, message: &str, detail: Option<&str>);
}

/// A notification that the page made with `new Notification(...)`.
pub trait PageNotice {
    fn close(&self);
    /// Whether [`PageNotice::close`] was called.
    fn is_closed(&self) -> bool;
}

/// The registration of the service worker.
pub trait Worker {
    /// `registration.showNotification(...)`. The call happens now.
    fn show(&self, notice: &SystemNotice) -> LocalFuture<Result<(), WebError>>;
    /// Whether `registration.getNotifications({ tag })` lists a notification. `true` when the
    /// browser cannot say, because the method is missing or throws: the notification is then
    /// taken as shown.
    fn is_displayed(&self, tag: &str) -> LocalFuture<bool>;
}

/// The notification machinery of the browser.
pub trait System {
    /// `'Notification' in window`.
    fn supported(&self) -> bool;
    /// `Notification.permission`.
    fn permission(&self) -> Permission;
    /// `Notification.requestPermission()`. The call happens now, so the caller must be inside the
    /// gesture handler when it calls this.
    fn request_permission(&self) -> LocalFuture<Result<Permission, WebError>>;
    /// `'serviceWorker' in navigator`. The caller adds the secure context rule.
    fn has_worker_api(&self) -> bool;
    /// Register [`WORKER_URL`] and wait until it is ready.
    fn register_worker(&self) -> LocalFuture<Result<Rc<dyn Worker>, WebError>>;
    /// `new Notification(title, options)`. `on_click` runs when the person clicks it.
    fn open(
        &self,
        notice: &SystemNotice,
        on_click: Rc<dyn Fn()>,
    ) -> Result<Rc<dyn PageNotice>, WebError>;
}

fn js_error(value: &JsValue) -> WebError {
    WebError::from_js(value)
}

fn set(target: &Object, name: &str, value: &JsValue) -> Result<(), WebError> {
    Reflect::set(target, &JsValue::from_str(name), value)
        .map(|_| ())
        .map_err(|error| js_error(&error))
}

/// The options object of `showNotification` and `new Notification`. The keys come in the order
/// that the old page writes them.
fn notice_options(notice: &SystemNotice) -> Result<NotificationOptions, WebError> {
    let options = Object::new();
    set(&options, "body", &JsValue::from_str(&notice.body))?;
    set(&options, "icon", &JsValue::from_str(&notice.icon))?;
    set(&options, "tag", &JsValue::from_str(&notice.tag))?;
    set(
        &options,
        "requireInteraction",
        &JsValue::from_bool(notice.require_interaction),
    )?;
    set(&options, "silent", &JsValue::from_bool(notice.silent))?;
    let data = Object::new();
    set(&data, "url", &JsValue::from_str(&notice.url))?;
    set(&options, "data", &data)?;
    Ok(options.unchecked_into())
}

/// A listener on `document` or `window` with the `passive` and `once` options.
///
/// The browser may call a handler while the handler drops its own guard. The closure is therefore
/// freed in a microtask, after the call has returned.
#[must_use = "a listener is removed when its guard drops"]
struct DomListener {
    target: EventTarget,
    kind: String,
    function: Function,
    closure: Option<Closure<dyn FnMut()>>,
}

impl DomListener {
    fn add(
        target: EventTarget,
        kind: &str,
        options: ListenOptions,
        handler: Rc<dyn Fn()>,
    ) -> Result<Self, WebError> {
        let closure = Closure::<dyn FnMut()>::new(move || handler());
        let function: Function = closure.as_ref().unchecked_ref::<Function>().clone();
        let init = web_sys::AddEventListenerOptions::new();
        init.set_passive(options.passive);
        init.set_once(options.once);
        target
            .add_event_listener_with_callback_and_add_event_listener_options(kind, &function, &init)
            .map_err(|error| js_error(&error))?;
        Ok(Self {
            target,
            kind: kind.to_owned(),
            function,
            closure: Some(closure),
        })
    }

    fn on_document(
        kind: &str,
        options: ListenOptions,
        handler: Rc<dyn Fn()>,
    ) -> Result<Self, WebError> {
        let document = dom::document()?;
        Self::add(document.into(), kind, options, handler)
    }

    fn on_window(
        kind: &str,
        options: ListenOptions,
        handler: Rc<dyn Fn()>,
    ) -> Result<Self, WebError> {
        let window = dom::window()?;
        Self::add(window.into(), kind, options, handler)
    }
}

impl Drop for DomListener {
    fn drop(&mut self) {
        // The capture flag is false for every listener here, so the options need not match.
        if let Err(error) = self
            .target
            .remove_event_listener_with_callback(&self.kind, &self.function)
        {
            crate::error::warn("removeEventListener", &error);
        }
        if let Some(closure) = self.closure.take() {
            wasm_bindgen_futures::spawn_local(async move { drop(closure) });
        }
    }
}

/// The page of the browser.
#[derive(Debug, Clone, Copy, Default)]
pub struct WebPage;

fn activation_flag(name: &str) -> Option<bool> {
    let navigator = dom::window().ok()?.navigator();
    let activation = Reflect::get(&navigator, &JsValue::from_str("userActivation")).ok()?;
    if activation.is_falsy() {
        return None;
    }
    Reflect::get(&activation, &JsValue::from_str(name))
        .ok()?
        .as_bool()
}

impl Page for WebPage {
    fn user_agent(&self) -> String {
        dom::window()
            .ok()
            .and_then(|window| window.navigator().user_agent().ok())
            .unwrap_or_default()
    }

    fn href(&self) -> String {
        dom::window()
            .ok()
            .and_then(|window| window.location().href().ok())
            .unwrap_or_default()
    }

    fn secure_context(&self) -> Option<bool> {
        let window = dom::window().ok()?;
        Reflect::get(&window, &JsValue::from_str("isSecureContext"))
            .ok()?
            .as_bool()
    }

    fn user_active(&self) -> Option<bool> {
        activation_flag("isActive")
    }

    fn has_been_active(&self) -> Option<bool> {
        activation_flag("hasBeenActive")
    }

    fn is_away(&self) -> bool {
        let Ok(document) = dom::document() else {
            return false;
        };
        let hidden = document.hidden();
        match document.has_focus() {
            Ok(focused) => hidden || !focused,
            Err(_) => false,
        }
    }

    fn title(&self) -> String {
        dom::document()
            .map(|document| document.title())
            .unwrap_or_default()
    }

    fn set_title(&self, title: &str) {
        if let Ok(document) = dom::document() {
            document.set_title(title);
        }
    }

    fn focus_window(&self) {
        if let Ok(window) = dom::window()
            && let Err(error) = window.focus()
        {
            crate::error::warn("window.focus", &error);
        }
    }

    fn can_vibrate(&self) -> bool {
        dom::window().ok().is_some_and(|window| {
            Reflect::has(&window.navigator(), &JsValue::from_str("vibrate")).unwrap_or(false)
        })
    }

    fn vibrate(&self, pattern: &[u32]) -> Result<(), WebError> {
        let navigator = dom::window()?.navigator();
        let function = Reflect::get(&navigator, &JsValue::from_str("vibrate"))
            .map_err(|error| js_error(&error))?
            .dyn_into::<Function>()
            .map_err(|_| WebError::Js("navigator.vibrate is not a function".to_owned()))?;
        let pattern: Array = pattern
            .iter()
            .map(|ms| JsValue::from_f64(f64::from(*ms)))
            .collect();
        function
            .call1(&navigator, &pattern)
            .map(|_| ())
            .map_err(|error| js_error(&error))
    }

    fn announce_permission(&self, permission: Permission) {
        let Ok(window) = dom::window() else {
            return;
        };
        let detail = Object::new();
        if set(
            &detail,
            "permission",
            &JsValue::from_str(permission.as_str()),
        )
        .is_err()
        {
            return;
        }
        if let Err(error) = dispatch_custom(window.as_ref(), PERMISSION_EVENT, &detail) {
            crate::error::warn(PERMISSION_EVENT, &JsValue::from_str(&error.to_string()));
        }
    }

    fn listen_document(
        &self,
        kind: &str,
        options: ListenOptions,
        handler: Rc<dyn Fn()>,
    ) -> Result<Box<dyn Any>, WebError> {
        Ok(Box::new(DomListener::on_document(kind, options, handler)?))
    }

    fn listen_window(
        &self,
        kind: &str,
        options: ListenOptions,
        handler: Rc<dyn Fn()>,
    ) -> Result<Box<dyn Any>, WebError> {
        Ok(Box::new(DomListener::on_window(kind, options, handler)?))
    }

    fn log(&self, level: Level, message: &str, detail: Option<&str>) {
        let message = JsValue::from_str(message);
        match (level, detail) {
            (Level::Warn, None) => web_sys::console::warn_1(&message),
            (Level::Warn, Some(detail)) => {
                web_sys::console::warn_2(&message, &JsValue::from_str(detail));
            }
            (Level::Error, None) => web_sys::console::error_1(&message),
            (Level::Error, Some(detail)) => {
                web_sys::console::error_2(&message, &JsValue::from_str(detail));
            }
        }
    }
}

/// A `Notification` that is on screen. Its click handler goes when the handle drops.
struct WebPageNotice {
    notification: Notification,
    closed: Cell<bool>,
    onclick: Option<Closure<dyn FnMut()>>,
}

impl PageNotice for WebPageNotice {
    fn close(&self) {
        self.closed.set(true);
        self.notification.close();
    }

    fn is_closed(&self) -> bool {
        self.closed.get()
    }
}

impl Drop for WebPageNotice {
    fn drop(&mut self) {
        self.notification.set_onclick(None);
        if let Some(closure) = self.onclick.take() {
            wasm_bindgen_futures::spawn_local(async move { drop(closure) });
        }
    }
}

/// The service worker registration of the page.
pub struct WebWorker {
    registration: web_sys::ServiceWorkerRegistration,
}

impl Worker for WebWorker {
    fn show(&self, notice: &SystemNotice) -> LocalFuture<Result<(), WebError>> {
        let promise = notice_options(notice).and_then(|options| {
            self.registration
                .show_notification_with_options(&notice.title, &options)
                .map_err(|error| js_error(&error))
        });
        Box::pin(async move {
            JsFuture::from(promise?)
                .await
                .map(|_| ())
                .map_err(|error| js_error(&error))
        })
    }

    fn is_displayed(&self, tag: &str) -> LocalFuture<bool> {
        let registration: JsValue = self.registration.clone().into();
        let tag = tag.to_owned();
        Box::pin(async move {
            // Any failure counts as shown: the call is a check that must not turn a shown
            // notification into a fallback.
            let shown = async {
                let method = Reflect::get(&registration, &JsValue::from_str("getNotifications"))
                    .ok()?
                    .dyn_into::<Function>()
                    .ok()?;
                let filter = Object::new();
                set(&filter, "tag", &JsValue::from_str(&tag)).ok()?;
                let promise = method.call1(&registration, &filter).ok()?;
                let list = JsFuture::from(promise.dyn_into::<js_sys::Promise>().ok()?)
                    .await
                    .ok()?;
                Some(
                    !list.is_falsy()
                        && Reflect::get(&list, &JsValue::from_str("length"))
                            .ok()
                            .and_then(|length| length.as_f64())
                            .is_some_and(|length| length > 0.0),
                )
            };
            shown.await.unwrap_or(true)
        })
    }
}

/// The notification machinery of the browser.
#[derive(Debug, Clone, Copy, Default)]
pub struct WebSystem;

impl System for WebSystem {
    fn supported(&self) -> bool {
        dom::window().ok().is_some_and(|window| {
            Reflect::has(&window, &JsValue::from_str("Notification")).unwrap_or(false)
        })
    }

    fn permission(&self) -> Permission {
        Notification::permission().into()
    }

    fn request_permission(&self) -> LocalFuture<Result<Permission, WebError>> {
        match Notification::request_permission() {
            Ok(promise) => Box::pin(async move {
                let answer = JsFuture::from(promise)
                    .await
                    .map_err(|error| js_error(&error))?;
                Ok(Permission::parse(&answer.as_string().unwrap_or_default()))
            }),
            Err(error) => Box::pin(std::future::ready(Err(js_error(&error)))),
        }
    }

    fn has_worker_api(&self) -> bool {
        dom::window().ok().is_some_and(|window| {
            Reflect::has(&window.navigator(), &JsValue::from_str("serviceWorker")).unwrap_or(false)
        })
    }

    fn register_worker(&self) -> LocalFuture<Result<Rc<dyn Worker>, WebError>> {
        let container = dom::window().map(|window| window.navigator().service_worker());
        Box::pin(async move {
            let container = container?;
            JsFuture::from(container.register(WORKER_URL))
                .await
                .map_err(|error| js_error(&error))?;
            let ready = container.ready().map_err(|error| js_error(&error))?;
            let registration = JsFuture::from(ready)
                .await
                .map_err(|error| js_error(&error))?
                .dyn_into::<web_sys::ServiceWorkerRegistration>()
                .map_err(|_| WebError::Js("the service worker is not ready".to_owned()))?;
            Ok(Rc::new(WebWorker { registration }) as Rc<dyn Worker>)
        })
    }

    fn open(
        &self,
        notice: &SystemNotice,
        on_click: Rc<dyn Fn()>,
    ) -> Result<Rc<dyn PageNotice>, WebError> {
        let options = notice_options(notice)?;
        let notification = Notification::new_with_options(&notice.title, &options)
            .map_err(|error| js_error(&error))?;
        let closure = Closure::<dyn FnMut()>::new(move || on_click());
        notification.set_onclick(Some(closure.as_ref().unchecked_ref()));
        Ok(Rc::new(WebPageNotice {
            notification,
            closed: Cell::new(false),
            onclick: Some(closure),
        }))
    }
}

pub mod doubles {
    //! Stand-ins for the browser, for tests on the host.
    //!
    //! Each one writes what happens to a [`Trace`], in the vocabulary that the recorder of the old
    //! page uses: `console`, `title`, `focus`, `vibrate`, `listen`, `window_event`, `permission`,
    //! `sw`, `notification`. A test sets what the browser answers through the public fields and
    //! calls [`FakePage::fire`] and [`FakeSystem::click_notification`] to play what a person does.

    use std::cell::RefCell;
    use std::task::Poll;

    use serde_json::{Value, json};

    use super::*;

    /// A future that answers on its second poll, as the promise of a browser does: an `await` on
    /// it always gives the other tasks a turn, which a future that is ready at once would not.
    pub fn resolved<T: 'static>(value: T) -> LocalFuture<T> {
        let mut value = Some(value);
        let mut yielded = false;
        Box::pin(std::future::poll_fn(move |cx| {
            if !yielded {
                yielded = true;
                cx.waker().wake_by_ref();
                return Poll::Pending;
            }
            match value.take() {
                Some(value) => Poll::Ready(value),
                None => Poll::Pending,
            }
        }))
    }

    /// The events of one test, in the order that they happened. Clones share the list.
    #[derive(Debug, Clone, Default)]
    pub struct Trace(Rc<RefCell<Vec<Value>>>);

    impl Trace {
        pub fn push(&self, event: Value) {
            self.0.borrow_mut().push(event);
        }

        pub fn len(&self) -> usize {
            self.0.borrow().len()
        }

        pub fn is_empty(&self) -> bool {
            self.0.borrow().is_empty()
        }

        /// The events from position `from` on.
        pub fn since(&self, from: usize) -> Vec<Value> {
            self.0.borrow().iter().skip(from).cloned().collect()
        }
    }

    /// What `navigator.vibrate` does.
    #[derive(Debug, Clone, Copy, PartialEq, Eq)]
    pub enum Vibration {
        Absent,
        Works,
        Throws,
    }

    /// A listener that an event reaches: whether it is still on, what it runs, and whether it was
    /// added with `once`.
    type Due = (Rc<Cell<bool>>, Rc<dyn Fn()>, bool);

    struct Registered {
        kind: String,
        options: ListenOptions,
        handler: Rc<dyn Fn()>,
        live: Rc<Cell<bool>>,
    }

    /// The guard that [`FakePage::listen_document`] returns.
    struct FakeListener {
        kind: String,
        live: Rc<Cell<bool>>,
        trace: Trace,
    }

    impl Drop for FakeListener {
        fn drop(&mut self) {
            // A listener that ran once is gone already, and removing it again does nothing.
            if self.live.replace(false) {
                self.trace
                    .push(json!({"e": "listen", "op": "remove", "type": self.kind}));
            }
        }
    }

    pub struct FakePage {
        pub trace: Trace,
        pub user_agent: RefCell<String>,
        pub href: RefCell<String>,
        pub secure: Cell<Option<bool>>,
        /// `(isActive, hasBeenActive)`, or `None` for a browser without `userActivation`.
        pub activation: Cell<Option<(bool, bool)>>,
        pub away: Cell<bool>,
        pub title: RefCell<String>,
        pub vibration: Cell<Vibration>,
        pub vibrate_message: RefCell<String>,
        listeners: RefCell<Vec<Registered>>,
    }

    impl FakePage {
        pub fn new(trace: Trace) -> Self {
            Self {
                trace,
                user_agent: RefCell::new("Mozilla/5.0 (fake)".to_owned()),
                href: RefCell::new("https://example.test/".to_owned()),
                secure: Cell::new(Some(true)),
                activation: Cell::new(None),
                away: Cell::new(false),
                title: RefCell::new(String::new()),
                vibration: Cell::new(Vibration::Works),
                vibrate_message: RefCell::new("vibrate failed".to_owned()),
                listeners: RefCell::default(),
            }
        }

        /// How many document listeners of this kind are on.
        pub fn listener_count(&self, kind: &str) -> usize {
            self.listeners
                .borrow()
                .iter()
                .filter(|entry| entry.kind == kind && entry.live.get())
                .count()
        }

        /// Play an event on `document`. A listener that was added with `once` goes before its
        /// handler runs, and a listener that an earlier handler removed does not run.
        pub fn fire(&self, kind: &str) {
            let due: Vec<Due> = self
                .listeners
                .borrow()
                .iter()
                .filter(|entry| entry.kind == kind && entry.live.get())
                .map(|entry| {
                    (
                        Rc::clone(&entry.live),
                        Rc::clone(&entry.handler),
                        entry.options.once,
                    )
                })
                .collect();
            for (live, handler, once) in due {
                if !live.get() {
                    continue;
                }
                if once {
                    live.set(false);
                }
                handler();
            }
            self.listeners.borrow_mut().retain(|entry| entry.live.get());
        }
    }

    impl Page for FakePage {
        fn user_agent(&self) -> String {
            self.user_agent.borrow().clone()
        }

        fn href(&self) -> String {
            self.href.borrow().clone()
        }

        fn secure_context(&self) -> Option<bool> {
            self.secure.get()
        }

        fn user_active(&self) -> Option<bool> {
            self.activation.get().map(|(active, _)| active)
        }

        fn has_been_active(&self) -> Option<bool> {
            self.activation.get().map(|(_, been)| been)
        }

        fn is_away(&self) -> bool {
            self.away.get()
        }

        fn title(&self) -> String {
            self.title.borrow().clone()
        }

        fn set_title(&self, title: &str) {
            *self.title.borrow_mut() = title.to_owned();
            self.trace.push(json!({"e": "title", "value": title}));
        }

        fn focus_window(&self) {
            self.trace.push(json!({"e": "focus"}));
        }

        fn can_vibrate(&self) -> bool {
            self.vibration.get() != Vibration::Absent
        }

        fn vibrate(&self, pattern: &[u32]) -> Result<(), WebError> {
            self.trace.push(json!({"e": "vibrate", "pattern": pattern}));
            if self.vibration.get() == Vibration::Throws {
                return Err(WebError::Js(self.vibrate_message.borrow().clone()));
            }
            Ok(())
        }

        fn announce_permission(&self, permission: Permission) {
            self.trace.push(json!({
                "e": "window_event",
                "name": PERMISSION_EVENT,
                "detail": {"permission": permission.as_str()},
            }));
        }

        fn listen_document(
            &self,
            kind: &str,
            options: ListenOptions,
            handler: Rc<dyn Fn()>,
        ) -> Result<Box<dyn Any>, WebError> {
            self.trace.push(json!({
                "e": "listen",
                "op": "add",
                "type": kind,
                "passive": options.passive,
                "once": options.once,
            }));
            let live = Rc::new(Cell::new(true));
            self.listeners.borrow_mut().push(Registered {
                kind: kind.to_owned(),
                options,
                handler,
                live: Rc::clone(&live),
            });
            Ok(Box::new(FakeListener {
                kind: kind.to_owned(),
                live,
                trace: self.trace.clone(),
            }))
        }

        fn listen_window(
            &self,
            kind: &str,
            options: ListenOptions,
            handler: Rc<dyn Fn()>,
        ) -> Result<Box<dyn Any>, WebError> {
            // The notify recorder's fake `window` historically had no `addEventListener`, so the
            // old goldens never saw these lines. Register the handler for host tests, but do not
            // push a trace entry. The real `WebPage` still listens on `window`.
            let live = Rc::new(Cell::new(true));
            self.listeners.borrow_mut().push(Registered {
                kind: kind.to_owned(),
                options,
                handler,
                live: Rc::clone(&live),
            });
            Ok(Box::new(FakeListener {
                kind: kind.to_owned(),
                live,
                trace: self.trace.clone(),
            }))
        }

        fn log(&self, level: Level, message: &str, _detail: Option<&str>) {
            let level = match level {
                Level::Warn => "warn",
                Level::Error => "error",
            };
            self.trace
                .push(json!({"e": "console", "level": level, "msg": message}));
        }
    }

    /// The options object as the recorder writes it.
    pub fn options_json(notice: &SystemNotice) -> Value {
        json!({
            "body": notice.body,
            "icon": notice.icon,
            "tag": notice.tag,
            "requireInteraction": notice.require_interaction,
            "silent": notice.silent,
            "data": {"url": notice.url},
        })
    }

    /// What `Notification.requestPermission()` does.
    #[derive(Debug, Clone, PartialEq, Eq)]
    pub enum Prompt {
        /// The person answers at once. The stored permission becomes that answer.
        Answer(Permission),
        /// The prompt resolves with this answer, and `Notification.permission` does not change.
        /// WebKit does this: the call returns `denied` while the permission stays `default`.
        AnswerKeeping(Permission),
        /// The call throws.
        Throws(String),
        /// The prompt stays open until a test calls [`FakeSystem::answer_prompt`].
        Open,
    }

    /// What the service worker does with a notification.
    #[derive(Debug, Clone, Copy, PartialEq, Eq)]
    pub enum Listing {
        /// `getNotifications` lists it.
        Shown,
        /// `getNotifications` lists nothing: an embedded webview dropped the notification.
        Dropped,
        Throws,
        /// The registration has no `getNotifications`.
        Missing,
    }

    /// What `register` and `showNotification` of the worker do, shared by the system and the
    /// workers that it hands out.
    pub struct WorkerScript {
        pub register_error: RefCell<Option<String>>,
        pub show_error: RefCell<Option<String>>,
        pub listing: Cell<Listing>,
    }

    impl Default for WorkerScript {
        fn default() -> Self {
            Self {
                register_error: RefCell::new(None),
                show_error: RefCell::new(None),
                listing: Cell::new(Listing::Shown),
            }
        }
    }

    pub struct FakeWorker {
        script: Rc<WorkerScript>,
        trace: Trace,
    }

    impl Worker for FakeWorker {
        fn show(&self, notice: &SystemNotice) -> LocalFuture<Result<(), WebError>> {
            self.trace.push(json!({
                "e": "sw",
                "op": "show",
                "title": notice.title,
                "options": options_json(notice),
            }));
            let result = match self.script.show_error.borrow().clone() {
                Some(message) => Err(WebError::Js(message)),
                None => Ok(()),
            };
            resolved(result)
        }

        fn is_displayed(&self, tag: &str) -> LocalFuture<bool> {
            let shown = match self.script.listing.get() {
                Listing::Missing => true,
                listing => {
                    self.trace
                        .push(json!({"e": "sw", "op": "query", "tag": tag}));
                    !matches!(listing, Listing::Dropped)
                }
            };
            resolved(shown)
        }
    }

    /// A page notification that a test can click.
    pub struct FakePageNotice {
        closed: Cell<bool>,
        trace: Trace,
    }

    impl PageNotice for FakePageNotice {
        fn close(&self) {
            self.closed.set(true);
            self.trace.push(json!({"e": "notification", "op": "close"}));
        }

        fn is_closed(&self) -> bool {
            self.closed.get()
        }
    }

    struct Opened {
        on_click: Rc<dyn Fn()>,
    }

    pub struct FakeSystem {
        pub trace: Trace,
        pub api: Cell<bool>,
        pub permission: Cell<Permission>,
        pub prompt: RefCell<Prompt>,
        pub worker_api: Cell<bool>,
        pub worker: Rc<WorkerScript>,
        /// The constructor of `Notification` throws with this message.
        pub open_error: RefCell<Option<String>>,
        waiting: RefCell<Vec<Rc<RefCell<Option<Permission>>>>>,
        opened: RefCell<Vec<Opened>>,
    }

    impl FakeSystem {
        pub fn new(trace: Trace) -> Self {
            Self {
                trace,
                api: Cell::new(true),
                permission: Cell::new(Permission::Default),
                prompt: RefCell::new(Prompt::Answer(Permission::Default)),
                worker_api: Cell::new(true),
                worker: Rc::new(WorkerScript::default()),
                open_error: RefCell::new(None),
                waiting: RefCell::default(),
                opened: RefCell::default(),
            }
        }

        /// Answer the prompt that stays open. Every call that waits gets this answer.
        pub fn answer_prompt(&self, permission: Permission) {
            self.permission.set(permission);
            for slot in self.waiting.borrow_mut().drain(..) {
                *slot.borrow_mut() = Some(permission);
            }
        }

        /// The person clicks the page notification that was opened last.
        pub fn click_notification(&self) {
            let handler = self
                .opened
                .borrow()
                .last()
                .map(|opened| Rc::clone(&opened.on_click));
            if let Some(handler) = handler {
                handler();
            }
        }
    }

    impl System for FakeSystem {
        fn supported(&self) -> bool {
            self.api.get()
        }

        fn permission(&self) -> Permission {
            self.permission.get()
        }

        fn request_permission(&self) -> LocalFuture<Result<Permission, WebError>> {
            self.trace.push(json!({"e": "permission", "op": "request"}));
            match self.prompt.borrow().clone() {
                Prompt::Throws(message) => resolved(Err(WebError::Js(message))),
                Prompt::Answer(permission) => {
                    self.permission.set(permission);
                    resolved(Ok(permission))
                }
                Prompt::AnswerKeeping(permission) => resolved(Ok(permission)),
                Prompt::Open => {
                    let slot = Rc::new(RefCell::new(None));
                    self.waiting.borrow_mut().push(Rc::clone(&slot));
                    Box::pin(std::future::poll_fn(move |_| match *slot.borrow() {
                        Some(permission) => Poll::Ready(Ok(permission)),
                        None => Poll::Pending,
                    }))
                }
            }
        }

        fn has_worker_api(&self) -> bool {
            self.worker_api.get()
        }

        fn register_worker(&self) -> LocalFuture<Result<Rc<dyn Worker>, WebError>> {
            self.trace
                .push(json!({"e": "sw", "op": "register", "url": WORKER_URL}));
            if let Some(message) = self.worker.register_error.borrow().clone() {
                return resolved(Err(WebError::Js(message)));
            }
            self.trace.push(json!({"e": "sw", "op": "ready"}));
            let worker = FakeWorker {
                script: Rc::clone(&self.worker),
                trace: self.trace.clone(),
            };
            resolved(Ok(Rc::new(worker) as Rc<dyn Worker>))
        }

        fn open(
            &self,
            notice: &SystemNotice,
            on_click: Rc<dyn Fn()>,
        ) -> Result<Rc<dyn PageNotice>, WebError> {
            if let Some(message) = self.open_error.borrow().clone() {
                return Err(WebError::Js(message));
            }
            self.trace.push(json!({
                "e": "notification",
                "op": "new",
                "title": notice.title,
                "options": options_json(notice),
            }));
            self.opened.borrow_mut().push(Opened { on_click });
            Ok(Rc::new(FakePageNotice {
                closed: Cell::new(false),
                trace: self.trace.clone(),
            }))
        }
    }
}

#[cfg(test)]
mod tests {
    use std::cell::Cell;
    use std::task::{Context, Poll, Waker};

    use serde_json::json;

    use super::doubles::{FakePage, FakeSystem, Prompt, Trace};
    use super::*;

    /// Poll twice: a double answers on the second poll, like a promise that has settled.
    fn poll<T>(future: &mut LocalFuture<T>) -> Poll<T> {
        let mut context = Context::from_waker(Waker::noop());
        match future.as_mut().poll(&mut context) {
            Poll::Pending => future.as_mut().poll(&mut context),
            ready => ready,
        }
    }

    #[test]
    fn a_permission_word_that_is_unknown_counts_as_default() {
        for permission in [Permission::Default, Permission::Granted, Permission::Denied] {
            assert_eq!(Permission::parse(permission.as_str()), permission);
        }
        assert_eq!(Permission::parse("prompt"), Permission::Default);
    }

    #[test]
    fn a_listener_added_with_once_runs_once_and_leaves_no_remove_line() {
        let trace = Trace::default();
        let page = FakePage::new(trace.clone());
        let calls = Rc::new(Cell::new(0));
        let counter = Rc::clone(&calls);
        let guard = page
            .listen_document(
                "click",
                ListenOptions {
                    passive: true,
                    once: true,
                },
                Rc::new(move || counter.set(counter.get() + 1)),
            )
            .expect("the fake adds a listener");
        page.fire("click");
        page.fire("click");
        assert_eq!(calls.get(), 1);
        assert_eq!(page.listener_count("click"), 0);
        drop(guard);
        assert_eq!(
            trace.since(0),
            [json!({"e": "listen", "op": "add", "type": "click", "passive": true, "once": true})]
        );
    }

    #[test]
    fn dropping_the_guard_removes_a_listener_that_is_still_on() {
        let trace = Trace::default();
        let page = FakePage::new(trace.clone());
        let calls = Rc::new(Cell::new(0));
        let counter = Rc::clone(&calls);
        let guard = page
            .listen_document(
                "keydown",
                ListenOptions::default(),
                Rc::new(move || counter.set(counter.get() + 1)),
            )
            .expect("the fake adds a listener");
        page.fire("keydown");
        page.fire("keydown");
        assert_eq!(calls.get(), 2);
        assert_eq!(page.listener_count("keydown"), 1);
        drop(guard);
        page.fire("keydown");
        assert_eq!(calls.get(), 2);
        assert_eq!(
            trace.since(1),
            [json!({"e": "listen", "op": "remove", "type": "keydown"})]
        );
    }

    #[test]
    fn a_prompt_that_stays_open_answers_every_waiting_call_when_a_test_says_so() {
        let system = FakeSystem::new(Trace::default());
        *system.prompt.borrow_mut() = Prompt::Open;
        let mut first = system.request_permission();
        let mut second = system.request_permission();
        assert!(poll(&mut first).is_pending());
        assert!(poll(&mut second).is_pending());

        system.answer_prompt(Permission::Granted);
        assert!(matches!(
            poll(&mut first),
            Poll::Ready(Ok(Permission::Granted))
        ));
        assert!(matches!(
            poll(&mut second),
            Poll::Ready(Ok(Permission::Granted))
        ));
        assert_eq!(system.permission(), Permission::Granted);
    }

    #[test]
    fn the_listing_of_the_worker_decides_whether_the_notification_counts_as_shown() {
        let trace = Trace::default();
        let system = FakeSystem::new(trace.clone());
        let mut registration = system.register_worker();
        let Poll::Ready(Ok(worker)) = poll(&mut registration) else {
            panic!("the fake registers at once");
        };
        let mut shown = worker.is_displayed("a");
        assert!(matches!(poll(&mut shown), Poll::Ready(true)));
        system.worker.listing.set(doubles::Listing::Dropped);
        let mut dropped = worker.is_displayed("b");
        assert!(matches!(poll(&mut dropped), Poll::Ready(false)));
        system.worker.listing.set(doubles::Listing::Missing);
        let mut unknown = worker.is_displayed("c");
        assert!(matches!(poll(&mut unknown), Poll::Ready(true)));
        let tags: Vec<_> = trace
            .since(0)
            .into_iter()
            .filter(|event| event["op"] == "query")
            .map(|event| event["tag"].clone())
            .collect();
        assert_eq!(tags, [json!("a"), json!("b")]);
    }
}

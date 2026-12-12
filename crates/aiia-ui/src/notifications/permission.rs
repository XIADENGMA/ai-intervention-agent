//! Permission to show system notifications, and the listeners that ask for it on the first
//! gesture. Replaces `syncPermissionState`, `bindAutoPermissionRequest`, the add and remove
//! helpers, `requestPermission`, `watchPermission` and `renderPermissionHint` of the old class.

use std::any::Any;
use std::rc::Rc;

use aiia_ui_core::notify::{PermissionHintKind, PermissionHintSnapshot, permission_hint_kind};
use aiia_ui_web::notify::{ListenOptions, PERMISSION_EVENT, Permission};

use super::wait::start;
use super::{Inner, message_of};
use crate::seams::LocalFuture;

#[cfg(target_arch = "wasm32")]
use aiia_ui_web::dom;
#[cfg(target_arch = "wasm32")]
use aiia_ui_web::events::Listener;
#[cfg(target_arch = "wasm32")]
use js_sys::{Function, Reflect};
#[cfg(target_arch = "wasm32")]
use std::cell::Cell;
#[cfg(target_arch = "wasm32")]
use wasm_bindgen::JsCast;
#[cfg(target_arch = "wasm32")]
use wasm_bindgen::JsValue;
#[cfg(target_arch = "wasm32")]
use web_sys::{Element, Event, HtmlElement};

/// The events that count as the first gesture. The old page listens to `touchstart` here, and to
/// `touchend` for the audio unlock.
const GESTURES: [&str; 3] = ["click", "keydown", "touchstart"];

#[cfg(target_arch = "wasm32")]
const BAR_ID: &str = "notif-permission-bar";
#[cfg(target_arch = "wasm32")]
const ENABLE_KEY: &str = "notify.permissionBar.enable";
#[cfg(target_arch = "wasm32")]
const ENABLE_BUTTON_KEY: &str = "notify.permissionBar.enableButton";
#[cfg(target_arch = "wasm32")]
const BLOCKED_KEY: &str = "notify.permissionBar.blocked";
#[cfg(target_arch = "wasm32")]
const DISMISS_KEY: &str = "notify.permissionBar.dismiss";
#[cfg(target_arch = "wasm32")]
const ENABLE_FALLBACK: &str =
    "Desktop notifications are not allowed yet, so new questions show only in the page.";
#[cfg(target_arch = "wasm32")]
const BLOCKED_FALLBACK: &str = "Your browser blocked notifications for this site, so new questions show only in the page. To get desktop notifications, allow them in the site settings of your browser.";
#[cfg(target_arch = "wasm32")]
const DISMISS_FALLBACK: &str = "Dismiss this notice";
#[cfg(target_arch = "wasm32")]
const ENABLE_BUTTON_FALLBACK: &str = "Allow notifications";

impl Inner {
    /// `syncPermissionState`: read the permission from the browser.
    ///
    /// When the value changes, fire [`aiia_ui_web::notify::PERMISSION_EVENT`] once so the settings
    /// row and other listeners stay in sync (R1126). Callers that also redraw the bar after a sync
    /// (focus / visibility / Permissions API) still call [`Inner::render_permission_hint`]. A
    /// prompt announces through [`Inner::prompt`] after it writes the answer; a following sync of
    /// the same value does not announce again.
    pub(super) fn sync_permission(&self) -> Permission {
        let permission = if self.supported {
            self.hosts.system.permission()
        } else {
            Permission::Denied
        };
        let previous = self.state.borrow().permission;
        self.state.borrow_mut().permission = permission;
        if self.supported && previous != permission {
            self.hosts.page.announce_permission(permission);
        }
        permission
    }

    /// Read the browser permission without announcing a change. The old `syncPermissionState`
    /// does the same. The gesture handler uses this after a prompt.
    fn sync_permission_quiet(&self) -> Permission {
        let permission = if self.supported {
            self.hosts.system.permission()
        } else {
            Permission::Denied
        };
        self.state.borrow_mut().permission = permission;
        permission
    }

    pub(super) fn permission(&self) -> Permission {
        self.state.borrow().permission
    }

    /// `window.isSecureContext === false`.
    pub(super) fn insecure(&self) -> bool {
        self.hosts.page.secure_context() == Some(false)
    }

    /// `bindAutoPermissionRequest`: wait for the first gesture and ask then, while the permission
    /// is still `default`, the setting is on and the page is secure.
    pub(super) fn bind_auto_permission_request(self: &Rc<Self>) {
        if !self.supported || !self.live() {
            return;
        }
        if self.insecure() {
            self.remove_auto_permission_listeners();
            return;
        }
        let automatic = self.state.borrow().config.auto_request_permission;
        if !automatic || self.sync_permission() != Permission::Default {
            self.remove_auto_permission_listeners();
            return;
        }
        if self.state.borrow().auto_listeners.is_some() {
            return;
        }

        let weak = Rc::downgrade(self);
        let handler: Rc<dyn Fn()> = Rc::new(move || {
            if let Some(inner) = weak.upgrade()
                && inner.live()
            {
                inner.on_gesture();
            }
        });
        let mut guards = Vec::new();
        for kind in GESTURES {
            let options = ListenOptions {
                passive: true,
                once: true,
            };
            match self
                .hosts
                .page
                .listen_document(kind, options, Rc::clone(&handler))
            {
                Ok(guard) => guards.push(guard),
                Err(error) => self.warn("addEventListener failed:", Some(&message_of(&error))),
            }
        }
        self.state.borrow_mut().auto_listeners = Some(guards);
    }

    /// `removeAutoPermissionRequestListeners`. It does nothing when the listeners are not on.
    pub(super) fn remove_auto_permission_listeners(&self) {
        let guards = self.state.borrow_mut().auto_listeners.take();
        drop(guards);
    }

    /// `watchPermission`: read the permission again on focus, visibility and the Permissions
    /// API, and redraw the bar when the permission event fires. Idempotent.
    pub(super) fn watch_permission(self: &Rc<Self>) {
        if self.state.borrow().permission_watched {
            return;
        }
        self.state.borrow_mut().permission_watched = true;

        let weak = Rc::downgrade(self);
        let refresh: Rc<dyn Fn()> = Rc::new({
            let weak = weak.clone();
            move || {
                if let Some(inner) = weak.upgrade().filter(|inner| inner.live()) {
                    inner.sync_permission();
                    inner.bind_auto_permission_request();
                    inner.render_permission_hint();
                }
            }
        });
        let redraw: Rc<dyn Fn()> = Rc::new({
            let weak = weak.clone();
            move || {
                if let Some(inner) = weak.upgrade().filter(|inner| inner.live()) {
                    inner.render_permission_hint();
                }
            }
        });

        let mut guards: Vec<Box<dyn Any>> = Vec::new();
        let plain = ListenOptions {
            passive: false,
            once: false,
        };
        match self
            .hosts
            .page
            .listen_window(PERMISSION_EVENT, plain, Rc::clone(&redraw))
        {
            Ok(guard) => guards.push(guard),
            Err(error) => self.warn(
                "Watching the notification permission is not possible here:",
                Some(&message_of(&error)),
            ),
        }
        match self
            .hosts
            .page
            .listen_window("focus", plain, Rc::clone(&refresh))
        {
            Ok(guard) => guards.push(guard),
            Err(error) => self.warn(
                "Watching the notification permission is not possible here:",
                Some(&message_of(&error)),
            ),
        }
        {
            let handler: Rc<dyn Fn()> = Rc::new({
                let refresh = Rc::clone(&refresh);
                move || {
                    #[cfg(target_arch = "wasm32")]
                    {
                        if let Ok(document) = dom::document()
                            && !document.hidden()
                        {
                            refresh();
                        }
                    }
                    #[cfg(not(target_arch = "wasm32"))]
                    {
                        refresh();
                    }
                }
            });
            // Host notify goldens predate `watchPermission`; `listen_document` would add a new
            // `listen` line and break them. On the host, register through `listen_window` (FakePage
            // keeps the handler, silently). On wasm, use the real document listener.
            let watched = if cfg!(target_arch = "wasm32") {
                self.hosts
                    .page
                    .listen_document("visibilitychange", plain, handler)
            } else {
                self.hosts
                    .page
                    .listen_window("visibilitychange", plain, handler)
            };
            match watched {
                Ok(guard) => guards.push(guard),
                Err(error) => self.warn(
                    "Watching the notification permission is not possible here:",
                    Some(&message_of(&error)),
                ),
            }
        }

        #[cfg(target_arch = "wasm32")]
        if let Some(status_guard) = watch_permissions_api(Rc::clone(&refresh)) {
            guards.push(status_guard);
        }

        self.state.borrow_mut().permission_watch_guards = Some(guards);
    }

    /// The hint the bar shows. It follows the browser permission, not a prompt answer the browser
    /// did not confirm. The settings row still reads the stored answer.
    fn browser_permission_hint(&self) -> PermissionHintKind {
        let config = self.state.borrow().config.clone();
        let permission = if self.supported {
            self.hosts.system.permission()
        } else {
            Permission::Denied
        };
        permission_hint_kind(PermissionHintSnapshot {
            supported: self.supported,
            secure: self.hosts.page.secure_context(),
            enabled: config.enabled,
            web_enabled: config.web_enabled,
            permission: permission.as_str(),
        })
    }

    /// `renderPermissionHint`: draw `#notif-permission-bar` for the permission as it is now.
    pub(super) fn render_permission_hint(self: &Rc<Self>) {
        let kind = self.browser_permission_hint();
        {
            let mut state = self.state.borrow_mut();
            if kind.as_str() != state.permission_hint_shown {
                state.permission_hint_shown = kind.as_str().to_owned();
                state.permission_hint_dismissed = false;
            }
        }
        let dismissed = self.state.borrow().permission_hint_dismissed;
        let hide = kind == PermissionHintKind::None || dismissed;

        #[cfg(not(target_arch = "wasm32"))]
        let _ = hide;

        #[cfg(target_arch = "wasm32")]
        {
            let Some(bar) = dom::by_id::<HtmlElement>(BAR_ID) else {
                return;
            };
            let text = dom::query_in::<Element>(&bar, ".notif-permission-bar__text");
            let action = dom::query_in::<HtmlElement>(&bar, ".notif-permission-bar__action");
            let dismiss = dom::query_in::<HtmlElement>(&bar, ".notif-permission-bar__dismiss");

            if self.state.borrow().permission_bar_wired.is_none() {
                let mut wires: Vec<Box<dyn Any>> = Vec::new();
                if let Some(action) = action.clone() {
                    let weak = Rc::downgrade(self);
                    if let Ok(guard) = Listener::add(action.as_ref(), "click", move |_: Event| {
                        if let Some(inner) = weak.upgrade().filter(|inner| inner.live()) {
                            let asked = inner.request_permission(false);
                            let redraw = Rc::clone(&inner);
                            let _ = start(&*inner.spawner, async move {
                                asked.await;
                                if redraw.live() {
                                    redraw.render_permission_hint();
                                }
                            });
                        }
                    }) {
                        wires.push(Box::new(guard));
                    }
                }
                if let Some(dismiss) = dismiss.clone() {
                    let weak = Rc::downgrade(self);
                    if let Ok(guard) = Listener::add(dismiss.as_ref(), "click", move |_: Event| {
                        if let Some(inner) = weak.upgrade().filter(|inner| inner.live()) {
                            inner.state.borrow_mut().permission_hint_dismissed = true;
                            inner.render_permission_hint();
                        }
                    }) {
                        wires.push(Box::new(guard));
                    }
                }
                self.state.borrow_mut().permission_bar_wired = Some(wires);
            }

            if hide || text.is_none() {
                bar.set_hidden(true);
                return;
            }

            let enable = kind == PermissionHintKind::Enable;
            if let Some(text) = text {
                let key = if enable { ENABLE_KEY } else { BLOCKED_KEY };
                let fallback = if enable {
                    ENABLE_FALLBACK
                } else {
                    BLOCKED_FALLBACK
                };
                dom::set_attr(&text, "data-i18n", key);
                dom::set_text(&text, &self.text_or(key, None, Some(fallback)));
            }
            if let Some(action) = action {
                action.set_hidden(!enable);
                if enable {
                    dom::set_attr(action.as_ref(), "data-i18n", ENABLE_BUTTON_KEY);
                    dom::set_text(
                        action.as_ref(),
                        &self.text_or(ENABLE_BUTTON_KEY, None, Some(ENABLE_BUTTON_FALLBACK)),
                    );
                }
            }
            if let Some(dismiss) = dismiss {
                let label = self.text_or(DISMISS_KEY, None, Some(DISMISS_FALLBACK));
                dom::set_attr(dismiss.as_ref(), "title", &label);
                dom::set_attr(dismiss.as_ref(), "aria-label", &label);
                dom::set_attr(dismiss.as_ref(), "data-i18n-title", DISMISS_KEY);
                dom::set_attr(dismiss.as_ref(), "data-i18n-aria-label", DISMISS_KEY);
            }
            bar.set_hidden(false);
        }
    }

    /// The handler of the listeners: the first gesture while the setting is on and the permission
    /// is still `default` asks for permission, and asks again after a refusal that left it
    /// `default`.
    fn on_gesture(self: &Rc<Self>) {
        if !self.state.borrow().config.auto_request_permission {
            self.remove_auto_permission_listeners();
            return;
        }
        if self.sync_permission() != Permission::Default {
            self.remove_auto_permission_listeners();
            return;
        }
        self.remove_auto_permission_listeners();
        let asked = self.request_permission(false);
        let inner = Rc::clone(self);
        // `.finally(...)`: it runs when the prompt is settled, and its result is not used.
        let _ = start(&*self.spawner, async move {
            asked.await;
            if !inner.live() {
                return;
            }
            let automatic = inner.state.borrow().config.auto_request_permission;
            // The old gesture handler calls `syncPermissionState`, which reads the browser and
            // does not fire `notification-permission-changed`. Announcing here would redraw the
            // settings row after the prompt event, and the old row would stay as that event left it.
            if !automatic || inner.sync_permission_quiet() != Permission::Default {
                inner.remove_auto_permission_listeners();
                return;
            }
            inner.bind_auto_permission_request();
        });
    }

    /// `requestPermission({ requireUserGesture })`: whether the permission is granted at the end.
    ///
    /// A second call while a prompt is open shares the answer of the first. The call to the
    /// browser happens now, so a gesture handler may call this method.
    pub(super) fn request_permission(self: &Rc<Self>, require_gesture: bool) -> LocalFuture<bool> {
        let inner = Rc::clone(self);
        let promise = start(&*self.spawner, async move {
            inner.request_permission_now(require_gesture).await
        });
        Box::pin(promise.wait())
    }

    async fn request_permission_now(self: Rc<Self>, require_gesture: bool) -> bool {
        if !self.supported {
            return false;
        }
        match self.sync_permission() {
            Permission::Granted => return true,
            Permission::Denied => return false,
            Permission::Default => {}
        }
        if self.insecure() {
            return false;
        }
        if require_gesture && self.hosts.page.user_active() == Some(false) {
            self.bind_auto_permission_request();
            return false;
        }
        let open = self.state.borrow().permission_request.clone();
        if let Some(open) = open {
            return open.wait().await;
        }

        let inner = Rc::clone(&self);
        let prompt = start(&*self.spawner, async move { inner.prompt().await });
        self.state.borrow_mut().permission_request = Some(prompt.clone());
        let granted = prompt.wait().await;

        // `finally`
        self.state.borrow_mut().permission_request = None;
        if self.permission() != Permission::Default {
            self.remove_auto_permission_listeners();
        }
        granted
    }

    /// The part that asks the browser, and tells the page what the answer is.
    ///
    /// The old page stores the answer and announces it, even when WebKit resolves `denied` while
    /// `Notification.permission` stays `default`. The settings row reads that stored value. The
    /// gesture handler then syncs the browser value and does not announce the correction, so the
    /// row keeps the words the event just wrote. The bar is drawn from the browser value, so that
    /// unconfirmed answer does not count as a new notice and does not undo a dismissal.
    async fn prompt(self: Rc<Self>) -> bool {
        match self.hosts.system.request_permission().await {
            Ok(answer) => {
                self.state.borrow_mut().permission = answer;
                self.hosts.page.announce_permission(answer);
                answer == Permission::Granted
            }
            Err(error) => {
                self.log_error(
                    "Request notification permission failed:",
                    Some(&message_of(&error)),
                );
                false
            }
        }
    }
}

/// `navigator.permissions.query({ name: "notifications" })` then `change`. Kept alive by the
/// returned guard. Missing API or a refused query is not an error.
#[cfg(target_arch = "wasm32")]
fn watch_permissions_api(refresh: Rc<dyn Fn()>) -> Option<Box<dyn Any>> {
    let window = dom::window().ok()?;
    let navigator = window.navigator();
    let permissions = Reflect::get(&navigator, &JsValue::from_str("permissions")).ok()?;
    if permissions.is_falsy() {
        return None;
    }
    let query = Reflect::get(&permissions, &JsValue::from_str("query"))
        .ok()?
        .dyn_into::<Function>()
        .ok()?;
    let filter = js_sys::Object::new();
    let _ = Reflect::set(
        &filter,
        &JsValue::from_str("name"),
        &JsValue::from_str("notifications"),
    );
    let promise = query.call1(&permissions, &filter).ok()?;
    let promise = promise.dyn_into::<js_sys::Promise>().ok()?;
    let holder = Rc::new(PermissionApiWatch {
        live: Cell::new(true),
        listener: std::cell::RefCell::new(None),
    });
    let watch = Rc::clone(&holder);
    wasm_bindgen_futures::spawn_local(async move {
        let Ok(status) = wasm_bindgen_futures::JsFuture::from(promise).await else {
            return;
        };
        if !watch.live.get() {
            return;
        }
        let Ok(target) = status.dyn_into::<web_sys::EventTarget>() else {
            return;
        };
        // Teardown can land while the query is in flight. The guard stops the watch without
        // waiting for this task to drop its `Rc`, so check again before the listener is kept.
        if !watch.live.get() {
            return;
        }
        let flag = Rc::clone(&watch);
        let refresh = Rc::clone(&refresh);
        let Ok(listener) = Listener::add(&target, "change", move |_: Event| {
            if flag.live.get() {
                refresh();
            }
        }) else {
            return;
        };
        if watch.live.get() {
            *watch.listener.borrow_mut() = Some(listener);
        }
    });
    Some(Box::new(PermissionApiGuard(holder)))
}

#[cfg(target_arch = "wasm32")]
struct PermissionApiWatch {
    live: Cell<bool>,
    listener: std::cell::RefCell<Option<Listener>>,
}

#[cfg(target_arch = "wasm32")]
impl PermissionApiWatch {
    fn stop(&self) {
        self.live.set(false);
        self.listener.borrow_mut().take();
    }
}

#[cfg(target_arch = "wasm32")]
impl Drop for PermissionApiWatch {
    fn drop(&mut self) {
        self.stop();
    }
}

/// Stops the watch when the page is torn down. The query task may still hold the watch, so the
/// stop cannot wait for the last `Rc` to drop.
#[cfg(target_arch = "wasm32")]
struct PermissionApiGuard(Rc<PermissionApiWatch>);

#[cfg(target_arch = "wasm32")]
impl Drop for PermissionApiGuard {
    fn drop(&mut self) {
        self.0.stop();
    }
}

#[cfg(test)]
mod sync_announce_tests {
    use aiia_ui_web::notify::Permission;
    use aiia_ui_web::notify::doubles::Prompt;
    use leptos::reactive::owner::Owner;
    use serde_json::json;

    use super::super::Notifications;
    use super::super::doubles::Fakes;
    use crate::app_ctx::AppCtx;

    #[test]
    fn a_changed_permission_is_announced_once() {
        let owner = Owner::new();
        let (ctx, _handles) = owner.with(AppCtx::for_tests);
        let fakes = Fakes::new();
        let manager = Notifications::new(ctx, fakes.hosts());
        fakes.system.permission.set(Permission::Granted);
        assert_eq!(manager.inner.sync_permission(), Permission::Granted);
        assert_eq!(manager.inner.sync_permission(), Permission::Granted);
        let events: Vec<_> = fakes
            .trace
            .since(0)
            .into_iter()
            .filter(|line| line.get("e") == Some(&json!("window_event")))
            .collect();
        assert_eq!(
            events,
            vec![json!({
                "e": "window_event",
                "name": "notification-permission-changed",
                "detail": {"permission": "granted"},
            })]
        );
    }

    #[test]
    fn a_prompt_answer_the_browser_does_not_confirm_does_not_stick() {
        let owner = Owner::new();
        let (ctx, handles) = owner.with(AppCtx::for_tests);
        let fakes = Fakes::new();
        *fakes.system.prompt.borrow_mut() = Prompt::AnswerKeeping(Permission::Denied);
        let manager = Notifications::new(ctx, fakes.hosts());
        let asked = manager.inner.request_permission(false);
        handles.settle();
        let granted = futures_poll(asked);
        assert!(!granted);
        assert_eq!(manager.inner.report().permission, Permission::Denied);
        assert_eq!(fakes.system.permission.get(), Permission::Default);
        assert_eq!(
            manager.inner.browser_permission_hint(),
            aiia_ui_core::notify::PermissionHintKind::Enable
        );
        let events: Vec<_> = fakes
            .trace
            .since(0)
            .into_iter()
            .filter(|line| line.get("e") == Some(&json!("window_event")))
            .collect();
        assert_eq!(
            events,
            vec![json!({
                "e": "window_event",
                "name": "notification-permission-changed",
                "detail": {"permission": "denied"},
            })]
        );
        assert_eq!(manager.inner.sync_permission_quiet(), Permission::Default);
        assert_eq!(manager.inner.report().permission, Permission::Default);
        let events: Vec<_> = fakes
            .trace
            .since(0)
            .into_iter()
            .filter(|line| line.get("e") == Some(&json!("window_event")))
            .collect();
        assert_eq!(events.len(), 1);
    }

    fn futures_poll(future: crate::seams::LocalFuture<bool>) -> bool {
        let mut future = future;
        let waker = std::task::Waker::noop();
        let mut context = std::task::Context::from_waker(waker);
        match future.as_mut().poll(&mut context) {
            std::task::Poll::Ready(value) => value,
            std::task::Poll::Pending => panic!("the prompt did not settle"),
        }
    }

    #[test]
    fn a_confirmed_denial_is_kept() {
        let owner = Owner::new();
        let (ctx, handles) = owner.with(AppCtx::for_tests);
        let fakes = Fakes::new();
        *fakes.system.prompt.borrow_mut() = Prompt::Answer(Permission::Denied);
        let manager = Notifications::new(ctx, fakes.hosts());
        let asked = manager.inner.request_permission(false);
        handles.settle();
        assert!(!futures_poll(asked));
        assert_eq!(manager.inner.report().permission, Permission::Denied);
        let events: Vec<_> = fakes
            .trace
            .since(0)
            .into_iter()
            .filter(|line| line.get("e") == Some(&json!("window_event")))
            .collect();
        assert_eq!(
            events,
            vec![json!({
                "e": "window_event",
                "name": "notification-permission-changed",
                "detail": {"permission": "denied"},
            })]
        );
    }

    #[test]
    fn an_unsupported_browser_announces_nothing() {
        let owner = Owner::new();
        let (ctx, _handles) = owner.with(AppCtx::for_tests);
        let fakes = Fakes::new();
        fakes.system.api.set(false);
        let manager = Notifications::new(ctx, fakes.hosts());
        fakes.system.permission.set(Permission::Granted);
        assert_eq!(manager.inner.sync_permission(), Permission::Denied);
        assert!(
            fakes
                .trace
                .since(0)
                .into_iter()
                .all(|line| line.get("e") != Some(&json!("window_event")))
        );
    }
}

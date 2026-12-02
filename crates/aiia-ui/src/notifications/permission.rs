//! Permission to show system notifications, and the listeners that ask for it on the first
//! gesture. Replaces `syncPermissionState`, `bindAutoPermissionRequest`, the add and remove
//! helpers and `requestPermission` of the old class.

use std::rc::Rc;

use aiia_ui_web::notify::{ListenOptions, Permission};

use super::wait::start;
use super::{Inner, message_of};
use crate::seams::LocalFuture;

/// The events that count as the first gesture. The old page listens to `touchstart` here, and to
/// `touchend` for the audio unlock.
const GESTURES: [&str; 3] = ["click", "keydown", "touchstart"];

impl Inner {
    /// `syncPermissionState`: read the permission from the browser.
    pub(super) fn sync_permission(&self) -> Permission {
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
            if !automatic || inner.sync_permission() != Permission::Default {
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

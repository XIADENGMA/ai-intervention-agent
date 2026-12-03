//! The "Add to Home Screen" hint for Safari on iPhone and iPad.
//!
//! Replaces `static/js/ios_a2hs_hint.js`. A banner shows 1.5 s after the page starts, in a tab of
//! Safari for iOS and not in an installed page, and says how to add the page to the home screen.
//! A tap on its close button ends the hint for good. The dismissal goes to `localStorage`, to a
//! flag on `window` and to the server, so the next load of the page shows no banner.
//!
//! The rules are in [`aiia_ui_core::ios_hint`]: which browsers get the hint, when it counts as
//! dismissed and what a dismissal writes. This module decides when to show the banner. It reaches
//! the browser through two hosts, [`Device`] and [`BannerView`]. Tests give it doubles that write
//! one trace, which `tools/golden/js/ui_ios_banner.mjs` records from the old script.

mod web;

use std::cell::{Cell, RefCell};
use std::rc::Rc;

use aiia_ui_core::ios_hint as rules;
use aiia_ui_web::clock::Clock;
use aiia_ui_web::http::{Http, HttpRequest};
use aiia_ui_web::spawn::Spawner;
use aiia_ui_web::storage::Store;
use aiia_ui_web::timers::{Scheduler, TimerToken};

use crate::app_ctx::AppCtx;
use crate::notifications::wait::start;

/// The key of the probe that finds out whether `localStorage` takes a write.
const PROBE_KEY: &str = "__aiia_ios_a2hs_probe__";

/// The server keeps the dismissal too, so a page that starts with an empty `localStorage` still
/// knows it.
const DISMISS_URL: &str = "/api/system/ios-a2hs-dismiss";

/// Each text of the banner: the key of the translation, and the English words that stand in when
/// the translation is missing.
const TITLE: (&str, &str) = ("page.iosA2hs.title", "Add to your Home Screen");
const DESCRIPTION: (&str, &str) = ("page.iosA2hs.desc", "Tap Share, then Add to Home Screen");
const DISMISS_LABEL: (&str, &str) = ("page.iosA2hs.dismissAriaLabel", "Dismiss this hint");
const DISMISS_TITLE: (&str, &str) = ("page.iosA2hs.dismissTitle", "Dismiss");

/// What the hint reads from the browser, and the one flag that it sets.
pub trait Device {
    /// `navigator.userAgent`, or an empty text.
    fn user_agent(&self) -> String;
    /// `navigator.platform`, or an empty text.
    fn platform(&self) -> String;
    /// `navigator.maxTouchPoints`, or zero.
    fn max_touch_points(&self) -> f64;
    /// `navigator.standalone === true`. Safari sets it for a page that started from the home
    /// screen.
    fn navigator_standalone(&self) -> bool;
    /// `matchMedia("(display-mode: standalone)").matches`. A browser without `matchMedia`, or one
    /// that throws, says no.
    fn display_standalone(&self) -> bool;
    /// `window.AIIA_IOS_A2HS_DISMISSED === true`. The template of the page sets it when the server
    /// knows of a dismissal.
    fn dismissed_flag(&self) -> bool;
    /// Set that flag, so a check later in the same page agrees.
    fn set_dismissed_flag(&self);
}

/// The four texts of the banner, in the language on screen.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Texts {
    pub title: String,
    pub description: String,
    pub dismiss_label: String,
    pub dismiss_title: String,
}

/// The banner on screen.
pub trait Banner {
    /// Add the class that fades the banner in.
    fn show(&self);
    /// Take the banner out of the page. Calling it again does nothing. The close button keeps its
    /// listener, because this runs from the click on that button.
    fn remove(&self);
}

pub trait BannerView {
    /// Whether the page holds an element with the id of the banner.
    fn exists(&self) -> bool;
    /// Build the banner and add it to the page. `on_dismiss` runs when the person taps the close
    /// button. `None` when the page cannot take it.
    fn open(&self, texts: &Texts, on_dismiss: Rc<dyn Fn()>) -> Option<Rc<dyn Banner>>;
}

/// The browser, as the hint reaches it.
#[derive(Clone)]
pub struct Hosts {
    pub device: Rc<dyn Device>,
    pub view: Rc<dyn BannerView>,
}

impl Hosts {
    /// The browser of the page.
    pub fn web() -> Self {
        Self {
            device: Rc::new(web::WebDevice),
            view: Rc::new(web::WebBannerView),
        }
    }
}

#[derive(Default)]
struct State {
    /// The wait before the banner shows.
    delay: Option<TimerToken>,
    /// The wait for the frame that fades the banner in.
    frame: Option<TimerToken>,
    banner: Option<Rc<dyn Banner>>,
}

struct Inner {
    hosts: Hosts,
    ctx: AppCtx,
    store: Rc<dyn Store>,
    clock: Rc<dyn Clock>,
    scheduler: Rc<dyn Scheduler>,
    spawner: Rc<dyn Spawner>,
    http: Rc<dyn Http>,
    /// Cleared when the page is torn down. A timer or a click that is still waiting then does
    /// nothing, because the context behind the seams is gone.
    alive: Cell<bool>,
    state: RefCell<State>,
}

impl Inner {
    fn new(ctx: AppCtx, hosts: Hosts) -> Rc<Self> {
        Rc::new(Self {
            hosts,
            store: ctx.local(),
            clock: ctx.clock(),
            scheduler: ctx.scheduler(),
            spawner: ctx.spawner(),
            http: ctx.http(),
            ctx,
            alive: Cell::new(true),
            state: RefCell::new(State::default()),
        })
    }

    /// `_isStorageAvailable`: a write and a removal of a probe key. Safari in private mode refused
    /// writes for years, and the probe finds that out before the real write.
    fn storage_available(&self) -> bool {
        self.store.set(PROBE_KEY, "1") && self.store.remove(PROBE_KEY)
    }

    /// `_isDismissed`: the flag of the template first, then the entry in `localStorage`.
    fn is_dismissed(&self) -> bool {
        if self.hosts.device.dismissed_flag() {
            return true;
        }
        if !self.storage_available() {
            return false;
        }
        rules::dismissed_in_storage(self.store.get(rules::STORAGE_KEY).as_deref())
    }

    /// `_isAlreadyStandalone`.
    fn is_standalone(&self) -> bool {
        self.hosts.device.navigator_standalone() || self.hosts.device.display_standalone()
    }

    fn is_ios_safari(&self) -> bool {
        let device = &self.hosts.device;
        rules::is_ios_safari(
            &device.user_agent(),
            &device.platform(),
            device.max_touch_points(),
        )
    }

    /// `_maybeShow`: decide now, and decide again when the wait is over. The page may have been
    /// dismissed or installed in between.
    fn maybe_show(self: &Rc<Self>) {
        if self.is_dismissed() || self.is_standalone() || !self.is_ios_safari() {
            return;
        }
        let weak = Rc::downgrade(self);
        let delay = self.scheduler.after(
            rules::SHOW_DELAY_MS,
            Box::new(move || {
                if let Some(inner) = weak.upgrade().filter(|inner| inner.alive.get()) {
                    inner.show();
                }
            }),
        );
        self.state.borrow_mut().delay = Some(delay);
    }

    fn show(self: &Rc<Self>) {
        if self.is_dismissed() || self.is_standalone() || self.hosts.view.exists() {
            return;
        }
        let texts = self.texts();
        let weak = Rc::downgrade(self);
        let on_dismiss: Rc<dyn Fn()> = Rc::new(move || {
            if let Some(inner) = weak.upgrade().filter(|inner| inner.alive.get()) {
                inner.dismiss();
            }
        });
        let Some(banner) = self.hosts.view.open(&texts, on_dismiss) else {
            return;
        };

        let fading = Rc::clone(&banner);
        let frame = self.scheduler.next_frame(Box::new(move || fading.show()));
        let mut state = self.state.borrow_mut();
        state.banner = Some(banner);
        state.frame = Some(frame);
    }

    /// `_resolveLabel`: the translation, unless the table has no entry. A table answers a missing
    /// key with the key, and an empty text counts as missing too.
    fn label(&self, (key, english): (&str, &str)) -> String {
        let text = self.ctx.seams().translate.t(key, None);
        if text.is_empty() || text == key {
            english.to_owned()
        } else {
            text
        }
    }

    fn texts(&self) -> Texts {
        Texts {
            title: self.label(TITLE),
            description: self.label(DESCRIPTION),
            dismiss_label: self.label(DISMISS_LABEL),
            dismiss_title: self.label(DISMISS_TITLE),
        }
    }

    /// The click on the close button: remember the dismissal, then take the banner away.
    fn dismiss(self: &Rc<Self>) {
        self.set_dismissed();
        let banner = self.state.borrow().banner.clone();
        if let Some(banner) = banner {
            banner.remove();
        }
    }

    /// `_setDismissed`. The server hears of it first, and `localStorage` is written only when it
    /// takes a write.
    fn set_dismissed(&self) {
        self.hosts.device.set_dismissed_flag();
        self.tell_server();
        if !self.storage_available() {
            return;
        }
        let record = rules::dismissed_record(self.clock.now_ms());
        // A refused write leaves the flag and the server to carry the dismissal.
        let _ = self.store.set(rules::STORAGE_KEY, &record);
    }

    /// `_persistDismissToServer`: a request that nobody waits for and that survives the page.
    fn tell_server(&self) {
        let http = Rc::clone(&self.http);
        let request = HttpRequest::post(DISMISS_URL).with_keepalive();
        // The request goes out now, as `fetch` does, and its answer is not read.
        let _ = start(&*self.spawner, async move {
            let _ = http.send(request).await;
        });
    }

    /// Stop the waits and let go of the banner, so that nothing of the hint outlives the page.
    fn shut_down(&self) {
        self.alive.set(false);
        let state = std::mem::take(&mut *self.state.borrow_mut());
        drop(state);
    }
}

/// Dropping it shuts the hint down. The context keeps it until the page is torn down.
pub struct Shutdown(Rc<Inner>);

impl Drop for Shutdown {
    fn drop(&mut self) {
        self.0.shut_down();
    }
}

/// The hint. Clones share one hint.
#[derive(Clone)]
pub struct IosHint {
    inner: Rc<Inner>,
}

impl IosHint {
    pub fn new(ctx: AppCtx, hosts: Hosts) -> Self {
        Self {
            inner: Inner::new(ctx, hosts),
        }
    }

    /// The guard that shuts the hint down. Give it to [`AppCtx::keep`].
    pub fn shutdown_guard(&self) -> Shutdown {
        Shutdown(Rc::clone(&self.inner))
    }

    /// Decide whether the banner is due, and wait for its time.
    pub fn start(&self) {
        self.inner.maybe_show();
    }
}

/// Start the hint of the page. The old script ran when the document was ready, which is when the
/// page starts.
pub fn init(ctx: &AppCtx) {
    let hint = IosHint::new(*ctx, Hosts::web());
    ctx.keep(hint.shutdown_guard());
    hint.start();
}

/// Doubles for the browser, for tests on the host.
pub mod doubles {
    use aiia_ui_web::notify::doubles::Trace;
    use serde_json::json;

    use super::*;

    /// A browser that a test sets by hand. Setting the flag writes a line to the trace.
    pub struct FakeDevice {
        trace: Trace,
        pub user_agent: RefCell<String>,
        pub platform: RefCell<String>,
        pub max_touch_points: Cell<f64>,
        pub navigator_standalone: Cell<bool>,
        pub display_standalone: Cell<bool>,
        pub flag: Cell<bool>,
    }

    impl FakeDevice {
        pub fn new(trace: Trace) -> Self {
            Self {
                trace,
                user_agent: RefCell::default(),
                platform: RefCell::default(),
                max_touch_points: Cell::new(0.0),
                navigator_standalone: Cell::new(false),
                display_standalone: Cell::new(false),
                flag: Cell::new(false),
            }
        }
    }

    impl Device for FakeDevice {
        fn user_agent(&self) -> String {
            self.user_agent.borrow().clone()
        }

        fn platform(&self) -> String {
            self.platform.borrow().clone()
        }

        fn max_touch_points(&self) -> f64 {
            self.max_touch_points.get()
        }

        fn navigator_standalone(&self) -> bool {
            self.navigator_standalone.get()
        }

        fn display_standalone(&self) -> bool {
            self.display_standalone.get()
        }

        fn dismissed_flag(&self) -> bool {
            self.flag.get()
        }

        fn set_dismissed_flag(&self) {
            self.flag.set(true);
            self.trace.push(json!({
                "e": "window",
                "op": "set",
                "name": "AIIA_IOS_A2HS_DISMISSED",
                "value": true,
            }));
        }
    }

    struct FakeBanner {
        trace: Trace,
        attached: Cell<bool>,
        /// The close handler stays after the banner is taken out, as the listener does.
        on_dismiss: Rc<dyn Fn()>,
    }

    impl Banner for FakeBanner {
        fn show(&self) {
            self.trace.push(json!({"e": "banner", "op": "visible"}));
        }

        fn remove(&self) {
            if self.attached.replace(false) {
                self.trace.push(json!({"e": "banner", "op": "remove"}));
            }
        }
    }

    pub struct FakeBannerView {
        trace: Trace,
        /// An element with the id of the banner that the page held before the hint made its own.
        pub stand_in: Cell<bool>,
        /// The page cannot take a banner.
        pub refuse: Cell<bool>,
        last: RefCell<Option<Rc<FakeBanner>>>,
    }

    impl FakeBannerView {
        pub fn new(trace: Trace) -> Self {
            Self {
                trace,
                stand_in: Cell::new(false),
                refuse: Cell::new(false),
                last: RefCell::new(None),
            }
        }

        /// The person taps the close button of the banner that opened last. The button works
        /// after the banner is gone from the page, as a detached element still takes events.
        pub fn tap_dismiss(&self) {
            let handler = self
                .last
                .borrow()
                .as_ref()
                .map(|banner| Rc::clone(&banner.on_dismiss));
            if let Some(handler) = handler {
                handler();
            }
        }
    }

    impl BannerView for FakeBannerView {
        fn exists(&self) -> bool {
            self.stand_in.get()
                || self
                    .last
                    .borrow()
                    .as_ref()
                    .is_some_and(|banner| banner.attached.get())
        }

        fn open(&self, texts: &Texts, on_dismiss: Rc<dyn Fn()>) -> Option<Rc<dyn Banner>> {
            if self.refuse.get() {
                return None;
            }
            self.trace.push(json!({
                "e": "banner",
                "op": "open",
                "title": texts.title,
                "desc": texts.description,
                "label": texts.dismiss_label,
                "hint": texts.dismiss_title,
            }));
            let banner = Rc::new(FakeBanner {
                trace: self.trace.clone(),
                attached: Cell::new(true),
                on_dismiss,
            });
            *self.last.borrow_mut() = Some(Rc::clone(&banner));
            Some(banner)
        }
    }
}

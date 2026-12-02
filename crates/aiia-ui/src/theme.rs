//! The theme of the page: `data-theme` on `<html>`, the `theme-color` meta, the toggle button and
//! the `theme-changed` event. This is the DOM side of `theme.js`. The rules are in
//! [`aiia_ui_core::theme`].
//!
//! [`Manager`] holds the rules and a [`ThemeDom`]. Each event of the page goes to the rules, which
//! answer with a list of [`Op`]. The manager runs the list on the DOM, in order. The web
//! implementation is [`WebThemeDom`], and [`doubles::FakeThemeDom`] stands in on the host.

use std::cell::RefCell;
use std::rc::{Rc, Weak};

use aiia_ui_core::theme::{InitInput, Op, STORAGE_KEY, Theme, ThemeCore};
use aiia_ui_web::dom;
use aiia_ui_web::events::{Listener, dispatch_custom};
use leptos::prelude::*;
use wasm_bindgen::JsValue;
use wasm_bindgen::prelude::wasm_bindgen;
use web_sys::{Event, MediaQueryList, MediaQueryListEvent, StorageEvent, console};

use crate::app_ctx::AppCtx;
use crate::boot;
use crate::seams::ThemeControl;

const MEDIA_QUERY: &str = "(prefers-color-scheme: light)";
const BUTTONS: &str = ".theme-toggle-btn";
const META: &str = r#"meta[name="theme-color"]"#;

/// What the page does for a [`Manager`]: the reads that the rules need, and the writes.
pub trait ThemeDom {
    /// `matchMedia('(prefers-color-scheme: light)').matches`, or `None` without `matchMedia`.
    fn prefers_light(&self) -> Option<bool>;
    /// The stored setting.
    fn saved(&self) -> Option<String>;
    /// For each `.theme-toggle-btn`, whether it carries `data-theme-bound`.
    fn bound(&self) -> Vec<bool>;
    /// Do one thing. `hooks` are what a listener that this call installs calls back into.
    fn run(&self, op: &Op, hooks: &Hooks);
}

/// The ways back from a listener into the manager. Each holds the manager weakly, so a listener
/// that outlives the manager does nothing.
#[derive(Clone)]
pub struct Hooks {
    /// The media query changed. The argument is `matches`.
    pub system: Rc<dyn Fn(bool)>,
    /// A `storage` event: its `key` and its `newValue`.
    pub storage: Rc<dyn Fn(Option<String>, Option<String>)>,
    /// A click on a bound toggle button.
    pub click: Rc<dyn Fn()>,
    /// `aiia:langchange`.
    pub language: Rc<dyn Fn()>,
}

impl Hooks {
    fn new(manager: &Weak<Manager>) -> Self {
        let weak = manager.clone();
        let system = Rc::new(move |light: bool| {
            if let Some(manager) = weak.upgrade() {
                manager.on_system(light);
            }
        });
        let weak = manager.clone();
        let storage = Rc::new(move |key: Option<String>, value: Option<String>| {
            if let Some(manager) = weak.upgrade() {
                manager.on_storage(key.as_deref(), value.as_deref());
            }
        });
        let weak = manager.clone();
        let click = Rc::new(move || {
            if let Some(manager) = weak.upgrade() {
                manager.toggle();
            }
        });
        let weak = manager.clone();
        let language = Rc::new(move || {
            if let Some(manager) = weak.upgrade() {
                manager.on_language();
            }
        });
        Self {
            system,
            storage,
            click,
            language,
        }
    }
}

/// `ThemeManager`.
pub struct Manager {
    core: RefCell<ThemeCore>,
    dom: Rc<dyn ThemeDom>,
    mirror: RwSignal<Theme>,
    hooks: Hooks,
}

impl Manager {
    /// `mirror` is `AppCtx::theme`. It always holds the setting.
    pub fn new(dom: Rc<dyn ThemeDom>, mirror: RwSignal<Theme>) -> Rc<Self> {
        Rc::new_cyclic(|weak| Self {
            core: RefCell::new(ThemeCore::new()),
            dom,
            mirror,
            hooks: Hooks::new(weak),
        })
    }

    /// `init`. `default` is the setting when nothing is stored.
    pub fn init(&self, default: &Theme) {
        let prefers_light = self.dom.prefers_light();
        let saved = self.dom.saved();
        let bound = self.dom.bound();
        self.drive(|core| {
            core.init(InitInput {
                prefers_light,
                saved: saved.as_deref(),
                default,
                bound: &bound,
            })
        });
    }

    /// `setTheme`. A setting that is not one of the three words changes nothing.
    pub fn set(&self, theme: Theme) {
        self.drive(|core| core.set_theme(theme));
    }

    /// `toggle`, and the click of a toggle button.
    pub fn toggle(&self) {
        self.drive(ThemeCore::toggle);
    }

    /// `getTheme`.
    pub fn theme(&self) -> Theme {
        self.core.borrow().theme().clone()
    }

    /// `getEffectiveTheme`.
    pub fn effective(&self) -> Option<String> {
        self.core.borrow().effective().map(str::to_owned)
    }

    fn on_system(&self, light: bool) {
        self.drive(|core| core.system_changed(light));
    }

    fn on_storage(&self, key: Option<&str>, new_value: Option<&str>) {
        self.drive(|core| core.storage_changed(key, new_value));
    }

    /// `aiia:langchange`, and the label pass that follows the first translation of the page.
    pub fn on_language(&self) {
        self.drive(|core| core.language_changed());
    }

    /// Ask the rules, then run what they answer. The rules are not borrowed while the list runs,
    /// because a listener of `theme-changed` may call back into the manager.
    fn drive(&self, ask: impl FnOnce(&mut ThemeCore) -> Vec<Op>) {
        let ops = {
            let mut core = self.core.borrow_mut();
            let ops = ask(&mut core);
            // A signal that is gone means that the page is gone: there is nothing to mirror to.
            let _ = self.mirror.try_set(core.theme().clone());
            ops
        };
        for op in &ops {
            self.dom.run(op, &self.hooks);
        }
    }
}

impl ThemeControl for Manager {
    fn toggle(&self) {
        Manager::toggle(self);
    }
}

/// The `init` of slice S10 for the theme. The old script ran at `DOMContentLoaded`.
///
/// The old page translated first, in the inline script, so the label of the toggle button that
/// `theme.js` wrote afterwards was the one that stayed. Here the first translation is a task that
/// starts after the `init` functions return, and it would overwrite the label. A task queued
/// behind it writes the labels once more. When the table has to be fetched, the translation ends
/// later still, and the order is the one of the old page again.
pub fn init(ctx: &AppCtx) {
    let dom: Rc<dyn ThemeDom> = Rc::new(WebThemeDom::new(*ctx));
    let manager = Manager::new(dom, ctx.theme);
    manager.init(&Theme::Auto);
    ctx.update_seams(|seams| seams.theme = manager.clone());
    let weak = Rc::downgrade(&manager);
    ctx.spawner().spawn(Box::pin(async move {
        if let Some(manager) = weak.upgrade() {
            manager.on_language();
        }
    }));
    ctx.keep(manager);
}

/// Flip the theme of the page that is running, as the `t` key does. The browser test calls it,
/// because the slice that binds the key comes later. Gives `false` when no page is running.
#[wasm_bindgen]
pub fn toggle_theme() -> bool {
    match boot::running_ctx() {
        Some(ctx) => {
            ctx.seams().theme.toggle();
            true
        }
        None => false,
    }
}

/// The browser behind a [`Manager`].
pub struct WebThemeDom {
    ctx: AppCtx,
    query: RefCell<Option<MediaQueryList>>,
    guards: RefCell<Vec<Listener>>,
}

impl WebThemeDom {
    pub fn new(ctx: AppCtx) -> Self {
        Self {
            ctx,
            query: RefCell::new(None),
            guards: RefCell::new(Vec::new()),
        }
    }

    /// `getSystemPreferenceMediaQuery`: made on the first ask and kept.
    fn query(&self) -> Option<MediaQueryList> {
        if let Some(query) = self.query.borrow().as_ref() {
            return Some(query.clone());
        }
        let query = dom::window().ok()?.match_media(MEDIA_QUERY).ok()??;
        *self.query.borrow_mut() = Some(query.clone());
        Some(query)
    }

    fn hold(&self, listener: Result<Listener, aiia_ui_web::WebError>, what: &str) {
        match listener {
            Ok(listener) => self.guards.borrow_mut().push(listener),
            Err(error) => console::warn_1(&JsValue::from_str(&format!(
                "Cannot listen to {what}: {error}"
            ))),
        }
    }

    /// `updateMetaThemeColor`: find the meta or make it, then write its color.
    fn write_meta(color: &str) {
        let found = dom::query::<web_sys::Element>(META);
        let meta = match found {
            Some(meta) => meta,
            None => {
                let Ok(meta) = dom::create("meta") else {
                    return;
                };
                dom::set_attr(&meta, "name", "theme-color");
                if let Some(head) = dom::query::<web_sys::Element>("head")
                    && let Err(error) = head.append_child(&meta)
                {
                    console::warn_2(&JsValue::from_str("appendChild"), &error);
                }
                meta
            }
        };
        dom::set_attr(&meta, "content", color);
    }

    fn announce(theme: Option<&str>, mode: &str) {
        let detail = js_sys::Object::new();
        let theme = theme.map_or(JsValue::NULL, JsValue::from_str);
        let written =
            js_sys::Reflect::set(&detail, &JsValue::from_str("theme"), &theme).and_then(|_| {
                js_sys::Reflect::set(
                    &detail,
                    &JsValue::from_str("mode"),
                    &JsValue::from_str(mode),
                )
            });
        if let Err(error) = written {
            console::warn_2(&JsValue::from_str("theme-changed detail"), &error);
            return;
        }
        let sent =
            dom::window().and_then(|window| dispatch_custom(&window, "theme-changed", &detail));
        if let Err(error) = sent {
            console::warn_1(&JsValue::from_str(&format!(
                "theme-changed was not sent: {error}"
            )));
        }
    }
}

impl ThemeDom for WebThemeDom {
    fn prefers_light(&self) -> Option<bool> {
        self.query().map(|query| query.matches())
    }

    fn saved(&self) -> Option<String> {
        self.ctx.local().get(STORAGE_KEY)
    }

    fn bound(&self) -> Vec<bool> {
        dom::query_all(BUTTONS)
            .iter()
            .map(|button| button.has_attribute("data-theme-bound"))
            .collect()
    }

    fn run(&self, op: &Op, hooks: &Hooks) {
        match op {
            Op::WatchSystem => {
                if let Some(query) = self.query() {
                    let call = hooks.system.clone();
                    let listener =
                        Listener::add(&query, "change", move |event: MediaQueryListEvent| {
                            call(event.matches());
                        });
                    self.hold(listener, "the system theme");
                }
            }
            Op::WatchStorage => {
                if let Ok(window) = dom::window() {
                    let call = hooks.storage.clone();
                    let listener = Listener::add(&window, "storage", move |event: StorageEvent| {
                        call(event.key(), event.new_value());
                    });
                    self.hold(listener, "storage events");
                }
            }
            Op::WatchLanguage => {
                if let Ok(window) = dom::window() {
                    let call = hooks.language.clone();
                    let listener =
                        Listener::add(&window, "aiia:langchange", move |_: Event| call());
                    self.hold(listener, "language changes");
                }
            }
            Op::Bind(index) => {
                if let Some(button) = dom::query_all(BUTTONS).get(*index) {
                    let call = hooks.click.clone();
                    let listener = Listener::add(button, "click", move |_: Event| call());
                    self.hold(listener, "the theme button");
                    dom::set_attr(button, "data-theme-bound", "true");
                }
            }
            Op::Save(value) => {
                if !self.ctx.local().set(STORAGE_KEY, value) {
                    console::warn_1(&JsValue::from_str(
                        "Cannot save theme preference to localStorage",
                    ));
                }
            }
            Op::Html(value) => {
                if let Some(html) = dom::document_element() {
                    match value {
                        Some(value) => dom::set_attr(&html, "data-theme", value),
                        None => dom::remove_attr(&html, "data-theme"),
                    }
                }
            }
            Op::Meta(color) => Self::write_meta(color),
            Op::Announce { theme, mode } => Self::announce(theme.as_deref(), mode),
            Op::Buttons { light, auto, label } => {
                let translate = self.ctx.seams().translate;
                let text = label.text(|key| translate.t(key, None));
                for button in dom::query_all(BUTTONS) {
                    dom::toggle_class(&button, "is-light", *light);
                    dom::toggle_class(&button, "is-auto", *auto);
                    dom::set_attr(&button, "aria-label", &text);
                    dom::set_attr(&button, "title", &text);
                }
            }
        }
    }
}

/// A page made of data, for tests on the host. It writes down what the page would show, and a
/// line in a trace for each call that reaches it, in the words that the recorder of
/// `ui_theme.mjs` uses.
pub mod doubles {
    use std::cell::{Cell, RefCell};
    use std::collections::{BTreeMap, BTreeSet, HashMap};
    use std::rc::Rc;

    use serde_json::{Value, json};

    use super::{Hooks, ThemeDom};
    use aiia_ui_core::theme::{Op, STORAGE_KEY};

    type SystemHook = Rc<dyn Fn(bool)>;
    type StorageHook = Rc<dyn Fn(Option<String>, Option<String>)>;

    #[derive(Default)]
    struct FakeButton {
        classes: BTreeSet<String>,
        attributes: BTreeMap<String, String>,
        clicks: Vec<Rc<dyn Fn()>>,
    }

    #[derive(Default)]
    pub struct FakeThemeDom {
        /// The media query: `None` is a browser without `matchMedia`.
        pub prefers: Cell<Option<bool>>,
        stored: RefCell<BTreeMap<String, String>>,
        pub fail_get: Cell<bool>,
        pub fail_set: Cell<bool>,
        html: RefCell<Option<String>>,
        meta: RefCell<Option<String>>,
        buttons: RefCell<Vec<FakeButton>>,
        /// The translations. `None` is a page without them: a label is its key.
        table: RefCell<Option<HashMap<String, String>>>,
        trace: RefCell<Vec<String>>,
        system: RefCell<Vec<SystemHook>>,
        storage: RefCell<Vec<StorageHook>>,
        language: RefCell<Vec<Rc<dyn Fn()>>>,
    }

    impl FakeThemeDom {
        /// A page with one button per entry of `bound`, true when the button carries
        /// `data-theme-bound` already, and a `theme-color` meta when `meta` is true.
        pub fn new(bound: &[bool], meta: bool) -> Self {
            let fake = Self::default();
            *fake.buttons.borrow_mut() = bound
                .iter()
                .map(|bound| {
                    let mut button = FakeButton::default();
                    if *bound {
                        button
                            .attributes
                            .insert("data-theme-bound".into(), "true".into());
                    }
                    button
                })
                .collect();
            if meta {
                *fake.meta.borrow_mut() = Some("#D97757".into());
            }
            fake
        }

        pub fn set_table(&self, table: Option<HashMap<String, String>>) {
            *self.table.borrow_mut() = table;
        }

        /// Another tab wrote this value, or a script did, without an event.
        pub fn write_stored(&self, key: &str, value: &str) {
            self.stored
                .borrow_mut()
                .insert(key.to_owned(), value.to_owned());
        }

        pub fn fire_system(&self, light: bool) {
            let hooks: Vec<_> = self.system.borrow().clone();
            for hook in hooks {
                hook(light);
            }
        }

        pub fn fire_storage(&self, key: Option<&str>, new_value: Option<&str>) {
            let hooks: Vec<_> = self.storage.borrow().clone();
            for hook in hooks {
                hook(key.map(str::to_owned), new_value.map(str::to_owned));
            }
        }

        pub fn fire_language(&self) {
            let hooks: Vec<_> = self.language.borrow().clone();
            for hook in hooks {
                hook();
            }
        }

        /// Click the button at `index`. A button that was never bound has no listener.
        pub fn fire_click(&self, index: usize) {
            let clicks: Vec<_> = self
                .buttons
                .borrow()
                .get(index)
                .map(|button| button.clicks.clone())
                .unwrap_or_default();
            for click in clicks {
                click();
            }
        }

        /// The lines since the last call.
        pub fn take_trace(&self) -> Vec<String> {
            std::mem::take(&mut *self.trace.borrow_mut())
        }

        /// What the page shows now: `<html data-theme>`, the meta, and the buttons.
        pub fn shown(&self) -> Value {
            let buttons: Vec<Value> = self
                .buttons
                .borrow()
                .iter()
                .map(|button| {
                    json!({
                        "classes": button.classes.iter().collect::<Vec<_>>(),
                        "aria_label": button.attributes.get("aria-label"),
                        "title": button.attributes.get("title"),
                        "bound": button.attributes.contains_key("data-theme-bound"),
                    })
                })
                .collect();
            json!({
                "html": { "data-theme": *self.html.borrow() },
                "meta": *self.meta.borrow(),
                "buttons": buttons,
            })
        }

        fn note(&self, line: String) {
            self.trace.borrow_mut().push(line);
        }

        fn translate(&self, key: &str) -> String {
            match self.table.borrow().as_ref() {
                Some(table) => table.get(key).cloned().unwrap_or_else(|| key.to_owned()),
                None => key.to_owned(),
            }
        }
    }

    impl ThemeDom for FakeThemeDom {
        fn prefers_light(&self) -> Option<bool> {
            self.prefers.get()
        }

        fn saved(&self) -> Option<String> {
            if self.fail_get.get() {
                return None;
            }
            self.stored.borrow().get(STORAGE_KEY).cloned()
        }

        fn bound(&self) -> Vec<bool> {
            self.buttons
                .borrow()
                .iter()
                .map(|button| button.attributes.contains_key("data-theme-bound"))
                .collect()
        }

        fn run(&self, op: &Op, hooks: &Hooks) {
            match op {
                Op::WatchSystem => {
                    self.note("listen media change".into());
                    self.system.borrow_mut().push(hooks.system.clone());
                }
                Op::WatchStorage => {
                    self.note("listen window storage".into());
                    self.storage.borrow_mut().push(hooks.storage.clone());
                }
                Op::WatchLanguage => {
                    self.note("listen window aiia:langchange".into());
                    self.language.borrow_mut().push(hooks.language.clone());
                }
                Op::Bind(index) => {
                    self.note(format!("btn{index}.listen click"));
                    self.note(format!("btn{index}.attr data-theme-bound=true"));
                    if let Some(button) = self.buttons.borrow_mut().get_mut(*index) {
                        button.clicks.push(hooks.click.clone());
                        button
                            .attributes
                            .insert("data-theme-bound".into(), "true".into());
                    }
                }
                Op::Save(value) => {
                    if self.fail_set.get() {
                        self.note("warn save".into());
                    } else {
                        self.note(format!("storage.set {STORAGE_KEY}={value}"));
                        self.write_stored(STORAGE_KEY, value);
                    }
                }
                Op::Html(value) => match value {
                    Some(value) => {
                        self.note(format!("html.attr data-theme={value}"));
                        *self.html.borrow_mut() = Some(value.clone());
                    }
                    None => {
                        self.note("html.remove data-theme".into());
                        *self.html.borrow_mut() = None;
                    }
                },
                Op::Meta(color) => {
                    if self.meta.borrow().is_none() {
                        self.note("meta.create".into());
                    }
                    self.note(format!("meta.content={color}"));
                    *self.meta.borrow_mut() = Some((*color).to_owned());
                }
                Op::Announce { theme, mode } => {
                    let theme = serde_json::to_string(theme).unwrap_or_default();
                    let mode = serde_json::to_string(mode).unwrap_or_default();
                    self.note(format!(
                        "event theme-changed {{\"theme\":{theme},\"mode\":{mode}}}"
                    ));
                }
                Op::Buttons { light, auto, label } => {
                    let text = label.text(|key| self.translate(key));
                    let count = self.buttons.borrow().len();
                    for index in 0..count {
                        self.note(format!("btn{index}.class is-light={light}"));
                        self.note(format!("btn{index}.class is-auto={auto}"));
                        self.note(format!("btn{index}.attr aria-label={text}"));
                        self.note(format!("btn{index}.attr title={text}"));
                        if let Some(button) = self.buttons.borrow_mut().get_mut(index) {
                            for (name, on) in [("is-light", *light), ("is-auto", *auto)] {
                                if on {
                                    button.classes.insert(name.to_owned());
                                } else {
                                    button.classes.remove(name);
                                }
                            }
                            button.attributes.insert("aria-label".into(), text.clone());
                            button.attributes.insert("title".into(), text.clone());
                        }
                    }
                }
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use leptos::reactive::owner::Owner;

    use super::doubles::FakeThemeDom;
    use super::*;

    fn with_manager(
        bound: &[bool],
        run: impl FnOnce(Rc<Manager>, Rc<FakeThemeDom>, RwSignal<Theme>),
    ) {
        let owner = Owner::new();
        owner.with(|| {
            let mirror = RwSignal::new(Theme::Auto);
            let dom = Rc::new(FakeThemeDom::new(bound, true));
            dom.prefers.set(Some(true));
            let manager = Manager::new(dom.clone(), mirror);
            manager.init(&Theme::Auto);
            run(manager, dom, mirror);
        });
        owner.cleanup();
    }

    #[test]
    fn the_mirror_holds_the_setting_after_every_change() {
        with_manager(&[false], |manager, dom, mirror| {
            assert_eq!(mirror.get_untracked(), Theme::Auto);
            manager.toggle();
            assert_eq!(mirror.get_untracked(), Theme::Dark);
            dom.write_stored(STORAGE_KEY, "light");
            dom.fire_storage(Some(STORAGE_KEY), Some("light"));
            assert_eq!(mirror.get_untracked(), Theme::Light);
            manager.set(Theme::Other("sepia".into()));
            assert_eq!(mirror.get_untracked(), Theme::Light);
            dom.fire_click(0);
            assert_eq!(mirror.get_untracked(), Theme::Dark);
        });
    }

    #[test]
    fn the_seam_toggles_like_the_t_key() {
        with_manager(&[], |manager, _dom, mirror| {
            let control: Rc<dyn ThemeControl> = manager;
            control.toggle();
            assert_eq!(mirror.get_untracked(), Theme::Dark);
            control.toggle();
            assert_eq!(mirror.get_untracked(), Theme::Light);
        });
    }

    #[test]
    fn a_listener_that_outlives_the_manager_does_nothing() {
        let owner = Owner::new();
        owner.with(|| {
            let dom = Rc::new(FakeThemeDom::new(&[false], true));
            dom.prefers.set(Some(false));
            let manager = Manager::new(dom.clone(), RwSignal::new(Theme::Auto));
            manager.init(&Theme::Auto);
            dom.take_trace();
            drop(manager);
            dom.fire_system(true);
            dom.fire_storage(Some(STORAGE_KEY), Some("light"));
            dom.fire_language();
            dom.fire_click(0);
            assert!(dom.take_trace().is_empty());
        });
        owner.cleanup();
    }
}

//! The tab bar as the page draws it.
//!
//! [`WebTabsView`] is the page and [`doubles::FakeTabsView`] is a stand-in for tests. The calls
//! are the DOM work of `renderTaskTabs`, `createTaskTab`, `updateCountdownRingColors`,
//! `_flashCopyOnSourceElement` and `refreshTaskTabTooltips`. What to draw is decided in
//! `aiia_ui_core::task_diff`, and this file draws it.
//!
//! The shell always has the bar and its container, because `Els::bind` refuses to start without
//! them, so none of the calls has a case for a missing element.

use std::cell::{Cell, RefCell};
use std::rc::{Rc, Weak};

use aiia_ui_core::js::number_to_string;
use aiia_ui_core::tab_overflow::overflow;
use aiia_ui_core::task_diff::{RING_RADIUS, TabView};
use aiia_ui_web::dom;
use aiia_ui_web::els::Els;
use aiia_ui_web::events::Listener;
use wasm_bindgen::{JsCast, JsValue};
use web_sys::{Element, Event, HtmlElement, console};

/// A tab that has begun to leave. The page removes it when the animation ends, or 300 ms later.
pub type ExitHandle = u64;

/// How a new tab comes in.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Enter {
    /// The class of the animation alone, for the tabs that arrive one or two at a time.
    Plain,
    /// The class and a delay, for the tabs of a rebuilt bar, which come in one after the other.
    After(u32),
}

/// What a new tab needs beyond what `aiia_ui_core::task_diff::tab_view` decided.
#[derive(Debug, Clone, PartialEq)]
pub struct TabLook {
    /// The server calls the task active. The tab is made with the active mark, and the mark is set
    /// again for every tab at the end of a render.
    pub server_active: bool,
    pub enter: Enter,
    /// The second line of the tooltip of the label.
    pub hint_suffix: String,
    /// The tooltip of the ring, or empty when the tab has none.
    pub ring_title: String,
}

pub trait TabsView {
    /// The ids of the tabs on screen that are not leaving, in bar order.
    fn shown(&self) -> Vec<String>;
    /// Hide or show the whole bar.
    fn set_hidden(&self, hidden: bool);
    /// Start the exit of the first tab of this id. `None` when no tab has it.
    fn begin_exit(&self, id: &str) -> Option<ExitHandle>;
    /// Take a leaving tab out of the bar, unless it is out already.
    fn finish_exit(&self, handle: ExitHandle);
    /// `createTaskTab`, with the animation class, and put the tab last in the bar.
    fn append(&self, tab: &TabView, look: &TabLook);
    /// `tabsContainer.innerHTML = ""`.
    fn empty(&self);
    /// Mark the tab of `active` and unmark the others, for every tab that is not leaving.
    fn mark_active(&self, active: Option<&str>);
    /// `_updateTabsOverflowHint`.
    fn update_overflow(&self);
    /// The color of the circle of the ring of one task.
    fn set_ring_stroke(&self, id: &str, stroke: &str);
    /// `refreshTaskTabTooltips`: every label that can be copied gets the id and this hint.
    fn set_tooltips(&self, suffix: &str);
    /// `_flashCopyOnSourceElement`: flash every element that shows this id. Gives what ends the
    /// flash, or nothing when no element shows the id.
    fn flash(&self, id: &str, ok: bool) -> Option<Box<dyn FnOnce()>>;
}

const SVG_NS: &str = "http://www.w3.org/2000/svg";

fn svg(tag: &str) -> Option<Element> {
    dom::document()
        .ok()?
        .create_element_ns(Some(SVG_NS), tag)
        .ok()
}

fn warn(what: &str, error: &JsValue) {
    console::warn_2(&JsValue::from_str(what), error);
}

/// The first element below `root` whose `data-task-id` is `id`. The attribute is compared and not
/// put into a selector, because an id may hold a quote or a backslash.
fn first_with_task_id(root: &Element, id: &str) -> Option<Element> {
    dom::query_all_in(root, "[data-task-id]")
        .into_iter()
        .find(|element| dom::attr(element, "data-task-id").as_deref() == Some(id))
}

/// `element.scrollLeft || 0` as a double. The binding of `web_sys` truncates it to an integer.
fn scroll_left(element: &Element) -> f64 {
    js_sys::Reflect::get(element, &JsValue::from_str("scrollLeft"))
        .ok()
        .and_then(|value| value.as_f64())
        .unwrap_or(0.0)
}

struct Overflow {
    // Held for their drop, which removes the listeners.
    _scroll: Listener,
    _resize: Listener,
}

/// The tab bar in the page.
pub struct WebTabsView {
    me: Weak<WebTabsView>,
    els: Rc<Els>,
    leaving: RefCell<Vec<(ExitHandle, Element)>>,
    next_exit: Cell<ExitHandle>,
    overflow: RefCell<Option<Overflow>>,
}

impl WebTabsView {
    pub fn new(els: Rc<Els>) -> Rc<Self> {
        Rc::new_cyclic(|me| Self {
            me: me.clone(),
            els,
            leaving: RefCell::new(Vec::new()),
            next_exit: Cell::new(0),
            overflow: RefCell::new(None),
        })
    }

    /// The animation of a tab ended. A tab that leaves goes now, and a tab that came in loses the
    /// class and the delay of its animation. The old page put one listener on each tab for this.
    /// A listener on the bar sees the same events, because they bubble.
    pub fn animation_ended(&self, target: &Element) {
        let Ok(Some(tab)) = target.closest(".task-tab") else {
            return;
        };
        if dom::has_class(&tab, "task-tab-enter") {
            dom::remove_class(&tab, "task-tab-enter");
            if let Some(html) = tab.dyn_ref::<HtmlElement>()
                && !html
                    .style()
                    .get_property_value("animation-delay")
                    .unwrap_or_default()
                    .is_empty()
            {
                dom::remove_style(html, "animation-delay");
            }
        }
        if dom::has_class(&tab, "task-tab-exit") {
            tab.remove();
        }
    }

    /// The tab that a click or a double click reached, with the id it stands for.
    pub fn tab_of(target: &Element) -> Option<(Element, String)> {
        let tab = target.closest(".task-tab").ok().flatten()?;
        let id = dom::attr(&tab, "data-task-id")?;
        Some((tab, id))
    }

    /// The label of a tab that a double click reached, with the id it copies.
    pub fn label_of(target: &Element) -> Option<String> {
        let label = target
            .closest(".task-tab-text[data-copyable-task-id]")
            .ok()
            .flatten()?;
        dom::attr(&label, "data-copyable-task-id")
    }

    fn install_overflow_listeners(&self) {
        if self.overflow.borrow().is_some() {
            return;
        }
        let bar: &web_sys::EventTarget = &self.els.task_tabs;
        let window = match dom::window() {
            Ok(window) => window,
            Err(error) => {
                console::warn_1(&JsValue::from_str(&error.to_string()));
                return;
            }
        };
        let (scroll, resize) = (
            Listener::add::<Event>(bar, "scroll", self.refresher()),
            Listener::add::<Event>(&window, "resize", self.refresher()),
        );
        match (scroll, resize) {
            (Ok(scroll), Ok(resize)) => {
                *self.overflow.borrow_mut() = Some(Overflow {
                    _scroll: scroll,
                    _resize: resize,
                });
            }
            (scroll, resize) => {
                for error in [scroll.err(), resize.err()].into_iter().flatten() {
                    console::warn_1(&JsValue::from_str(&error.to_string()));
                }
            }
        }
    }

    fn refresher(&self) -> impl FnMut(Event) + 'static {
        let me = self.me.clone();
        move |_| {
            if let Some(view) = me.upgrade() {
                view.write_overflow();
            }
        }
    }

    fn write_overflow(&self) {
        let bar = &self.els.task_tabs;
        let flags = overflow(
            scroll_left(bar),
            f64::from(bar.client_width()),
            f64::from(bar.scroll_width()),
        );
        let text = |on: bool| if on { "true" } else { "false" };
        dom::set_attr(
            &self.els.task_tabs_container,
            "data-overflow-right",
            text(flags.right),
        );
        dom::set_attr(
            &self.els.task_tabs_container,
            "data-overflow-left",
            text(flags.left),
        );
    }

    fn build(tab: &TabView, look: &TabLook) -> Option<HtmlElement> {
        let element = dom::create_html("div").ok()?;
        element.set_class_name("task-tab");
        dom::set_attr(&element, "role", "tab");
        dom::set_attr(
            &element,
            "aria-selected",
            if look.server_active { "true" } else { "false" },
        );
        dom::set_attr(
            &element,
            "tabindex",
            if look.server_active { "0" } else { "-1" },
        );
        if look.server_active {
            dom::add_class(&element, "active");
        }
        dom::set_attr(&element, "data-task-id", &tab.task_id);

        let label = dom::create_html("span").ok()?;
        label.set_class_name("task-tab-text");
        dom::set_text(&label, &tab.label);
        label.set_title(&format!("{}\n{}", tab.task_id, look.hint_suffix));
        dom::set_attr(&label, "data-copy-hint-suffix", &look.hint_suffix);
        dom::set_style(&label, "cursor", "pointer");
        dom::set_attr(&label, "data-copyable-task-id", &tab.task_id);
        push_child(&element, &label);

        if let Some(badge) = &tab.iteration {
            let iteration = dom::create_html("span").ok()?;
            iteration.set_class_name("task-tab-iter");
            dom::set_text(&iteration, badge);
            dom::set_attr(&iteration, "aria-hidden", "true");
            push_child(&element, &iteration);
        }

        if let Some(ring) = &tab.ring {
            let holder = dom::create_html("div").ok()?;
            holder.set_class_name("countdown-ring");
            holder.set_id(&format!("countdown-{}", tab.task_id));

            let picture = svg("svg")?;
            dom::set_attr(&picture, "width", "22");
            dom::set_attr(&picture, "height", "22");
            dom::set_attr(&picture, "viewBox", "0 0 22 22");
            let circle = svg("circle")?;
            dom::set_attr(&circle, "cx", "11");
            dom::set_attr(&circle, "cy", "11");
            dom::set_attr(&circle, "r", &number_to_string(RING_RADIUS));
            dom::set_attr(&circle, "stroke", ring.stroke);
            dom::set_attr(&circle, "stroke-width", "3");
            dom::set_attr(&circle, "fill", "none");
            dom::set_attr(
                &circle,
                "stroke-dasharray",
                &number_to_string(ring.circumference),
            );
            dom::set_attr(&circle, "stroke-dashoffset", &number_to_string(ring.offset));
            dom::set_attr(&circle, "stroke-linecap", "round");
            push_child(&picture, &circle);
            push_child(&holder, &picture);

            let number = dom::create_html("span").ok()?;
            number.set_class_name("countdown-number");
            dom::set_text(&number, &number_to_string(ring.remaining));
            push_child(&holder, &number);

            holder.set_title(&look.ring_title);
            push_child(&element, &holder);
        }

        dom::add_class(&element, "task-tab-enter");
        if let Enter::After(delay) = look.enter {
            dom::set_style(&element, "animation-delay", &format!("{delay}ms"));
        }
        Some(element)
    }
}

fn push_child(parent: &Element, child: &Element) {
    if let Err(error) = parent.append_child(child) {
        warn("appendChild", &error);
    }
}

impl TabsView for WebTabsView {
    fn shown(&self) -> Vec<String> {
        dom::query_all_in(&self.els.task_tabs, ".task-tab:not(.task-tab-exit)")
            .iter()
            .filter_map(|tab| dom::attr(tab, "data-task-id"))
            .collect()
    }

    fn set_hidden(&self, hidden: bool) {
        dom::toggle_class(&self.els.task_tabs_container, "hidden", hidden);
    }

    fn begin_exit(&self, id: &str) -> Option<ExitHandle> {
        let tab = first_with_task_id(&self.els.task_tabs, id)?;
        dom::add_class(&tab, "task-tab-exit");
        let handle = self.next_exit.get();
        self.next_exit.set(handle + 1);
        let mut leaving = self.leaving.borrow_mut();
        leaving.retain(|(_, element)| element.parent_node().is_some());
        leaving.push((handle, tab));
        Some(handle)
    }

    fn finish_exit(&self, handle: ExitHandle) {
        let tab = {
            let mut leaving = self.leaving.borrow_mut();
            let at = leaving.iter().position(|(have, _)| *have == handle);
            at.map(|at| leaving.remove(at).1)
        };
        if let Some(tab) = tab
            && tab.parent_node().is_some()
        {
            tab.remove();
        }
    }

    fn append(&self, tab: &TabView, look: &TabLook) {
        if let Some(element) = Self::build(tab, look) {
            push_child(&self.els.task_tabs, &element);
        }
    }

    fn empty(&self) {
        dom::clear(&self.els.task_tabs);
    }

    fn mark_active(&self, active: Option<&str>) {
        for tab in dom::query_all_in(&self.els.task_tabs, ".task-tab:not(.task-tab-exit)") {
            let is_active =
                dom::attr(&tab, "data-task-id").as_deref() == active && active.is_some();
            dom::toggle_class(&tab, "active", is_active);
            dom::set_attr(
                &tab,
                "aria-selected",
                if is_active { "true" } else { "false" },
            );
            dom::set_attr(&tab, "tabindex", if is_active { "0" } else { "-1" });
        }
    }

    fn update_overflow(&self) {
        self.install_overflow_listeners();
        self.write_overflow();
    }

    fn set_ring_stroke(&self, id: &str, stroke: &str) {
        let Some(ring) = dom::by_id::<Element>(&format!("countdown-{id}")) else {
            return;
        };
        if let Some(circle) = dom::query_in::<Element>(&ring, "circle") {
            dom::set_attr(&circle, "stroke", stroke);
        }
    }

    fn set_tooltips(&self, suffix: &str) {
        for label in dom::query_all(".task-tab-text[data-copyable-task-id]") {
            let id = dom::attr(&label, "data-copyable-task-id").unwrap_or_default();
            if let Some(html) = label.dyn_ref::<HtmlElement>() {
                html.set_title(&format!("{id}\n{suffix}"));
            }
            dom::set_attr(&label, "data-copy-hint-suffix", suffix);
        }
    }

    fn flash(&self, id: &str, ok: bool) -> Option<Box<dyn FnOnce()>> {
        let class = if ok {
            "copy-flash-ok"
        } else {
            "copy-flash-err"
        };
        let flashed: Vec<Element> = dom::query_all("[data-copyable-task-id]")
            .into_iter()
            .filter(|element| dom::attr(element, "data-copyable-task-id").as_deref() == Some(id))
            .collect();
        if flashed.is_empty() {
            return None;
        }
        for element in &flashed {
            dom::remove_class(element, "copy-flash-ok");
            dom::remove_class(element, "copy-flash-err");
            // Reading the width makes the browser apply the removal, so that the animation of
            // the class that follows starts again, also when the same flash comes twice.
            if let Some(html) = element.dyn_ref::<HtmlElement>() {
                let _ = html.offset_width();
            }
            dom::add_class(element, class);
        }
        Some(Box::new(move || {
            for element in &flashed {
                dom::remove_class(element, class);
            }
        }))
    }
}

/// A tab bar for tests: the tabs, with the marks that the old page puts on them, as plain data.
pub mod doubles {
    use super::*;

    #[derive(Debug, Clone, PartialEq)]
    pub struct FakeTab {
        pub id: String,
        pub classes: Vec<String>,
        pub selected: bool,
        pub tabindex: i32,
        pub label: String,
        pub title: String,
        pub iteration: Option<String>,
        pub ring: Option<FakeRing>,
        pub delay_ms: Option<u32>,
    }

    #[derive(Debug, Clone, PartialEq)]
    pub struct FakeRing {
        pub title: String,
        pub number: String,
        pub stroke: String,
        pub offset: String,
    }

    impl FakeTab {
        pub fn has(&self, class: &str) -> bool {
            self.classes.iter().any(|have| have == class)
        }

        fn toggle(&mut self, class: &str, on: bool) {
            self.classes.retain(|have| have != class);
            if on {
                self.classes.push(class.to_owned());
            }
        }
    }

    #[derive(Default)]
    pub struct FakeTabsView {
        pub tabs: RefCell<Vec<FakeTab>>,
        pub hidden: Cell<bool>,
        pub overflow_updates: Cell<u32>,
        pub flashes: RefCell<Vec<(String, bool)>>,
        /// The ids whose flash has begun and not ended.
        pub flashing: Rc<RefCell<Vec<String>>>,
        pub tooltips: RefCell<Vec<String>>,
        /// Ids of elements outside the bar that show an id, which a flash also reaches.
        pub elsewhere: RefCell<Vec<String>>,
        next_exit: Cell<ExitHandle>,
        handles: RefCell<Vec<(ExitHandle, String)>>,
    }

    impl FakeTabsView {
        /// The ids of the tabs, including those that leave.
        pub fn ids(&self) -> Vec<String> {
            self.tabs
                .borrow()
                .iter()
                .map(|tab| tab.id.clone())
                .collect()
        }

        /// The animation of the tab of this id ended, as the bar sees it.
        pub fn animation_end(&self, id: &str) {
            let mut tabs = self.tabs.borrow_mut();
            let Some(at) = tabs.iter().position(|tab| tab.id == id) else {
                return;
            };
            if tabs[at].has("task-tab-enter") {
                tabs[at].toggle("task-tab-enter", false);
                tabs[at].delay_ms = None;
            }
            if tabs[at].has("task-tab-exit") {
                tabs.remove(at);
            }
        }
    }

    impl TabsView for FakeTabsView {
        fn shown(&self) -> Vec<String> {
            self.tabs
                .borrow()
                .iter()
                .filter(|tab| !tab.has("task-tab-exit"))
                .map(|tab| tab.id.clone())
                .collect()
        }

        fn set_hidden(&self, hidden: bool) {
            self.hidden.set(hidden);
        }

        fn begin_exit(&self, id: &str) -> Option<ExitHandle> {
            let mut tabs = self.tabs.borrow_mut();
            let tab = tabs.iter_mut().find(|tab| tab.id == id)?;
            tab.toggle("task-tab-exit", true);
            let handle = self.next_exit.get();
            self.next_exit.set(handle + 1);
            self.handles.borrow_mut().push((handle, id.to_owned()));
            Some(handle)
        }

        fn finish_exit(&self, handle: ExitHandle) {
            let mut handles = self.handles.borrow_mut();
            let Some(at) = handles.iter().position(|(have, _)| *have == handle) else {
                return;
            };
            let (_, id) = handles.remove(at);
            let mut tabs = self.tabs.borrow_mut();
            if let Some(at) = tabs
                .iter()
                .position(|tab| tab.id == id && tab.has("task-tab-exit"))
            {
                tabs.remove(at);
            }
        }

        fn append(&self, tab: &TabView, look: &TabLook) {
            let mut classes = vec!["task-tab".to_owned()];
            if look.server_active {
                classes.push("active".to_owned());
            }
            classes.push("task-tab-enter".to_owned());
            self.tabs.borrow_mut().push(FakeTab {
                id: tab.task_id.clone(),
                classes,
                selected: look.server_active,
                tabindex: if look.server_active { 0 } else { -1 },
                label: tab.label.clone(),
                title: format!("{}\n{}", tab.task_id, look.hint_suffix),
                iteration: tab.iteration.clone(),
                ring: tab.ring.as_ref().map(|ring| FakeRing {
                    title: look.ring_title.clone(),
                    number: number_to_string(ring.remaining),
                    stroke: ring.stroke.to_owned(),
                    offset: number_to_string(ring.offset),
                }),
                delay_ms: match look.enter {
                    Enter::Plain => None,
                    Enter::After(delay) => Some(delay),
                },
            });
        }

        fn empty(&self) {
            self.tabs.borrow_mut().clear();
        }

        fn mark_active(&self, active: Option<&str>) {
            for tab in self.tabs.borrow_mut().iter_mut() {
                if tab.has("task-tab-exit") {
                    continue;
                }
                let on = active == Some(tab.id.as_str());
                tab.toggle("active", on);
                tab.selected = on;
                tab.tabindex = if on { 0 } else { -1 };
            }
        }

        fn update_overflow(&self) {
            self.overflow_updates.set(self.overflow_updates.get() + 1);
        }

        fn set_ring_stroke(&self, id: &str, stroke: &str) {
            if let Some(ring) = self
                .tabs
                .borrow_mut()
                .iter_mut()
                .find(|tab| tab.id == id)
                .and_then(|tab| tab.ring.as_mut())
            {
                ring.stroke = stroke.to_owned();
            }
        }

        fn set_tooltips(&self, suffix: &str) {
            self.tooltips.borrow_mut().push(suffix.to_owned());
            for tab in self.tabs.borrow_mut().iter_mut() {
                tab.title = format!("{}\n{suffix}", tab.id);
            }
        }

        fn flash(&self, id: &str, ok: bool) -> Option<Box<dyn FnOnce()>> {
            let shown = self.tabs.borrow().iter().any(|tab| tab.id == id)
                || self.elsewhere.borrow().iter().any(|have| have == id);
            if !shown {
                return None;
            }
            self.flashes.borrow_mut().push((id.to_owned(), ok));
            self.flashing.borrow_mut().push(id.to_owned());
            let (flashing, id) = (Rc::clone(&self.flashing), id.to_owned());
            Some(Box::new(move || {
                let mut list = flashing.borrow_mut();
                if let Some(at) = list.iter().position(|have| *have == id) {
                    list.remove(at);
                }
            }))
        }
    }
}

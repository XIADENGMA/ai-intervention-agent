//! The notice that the page shows when a system notification cannot be shown: a small card at
//! the top right that slides in and goes after a time.
//!
//! [`NoticeView`] builds the card, as `DOMSecurity.createNotification` and
//! `showInPageNotification` do in the old page, and [`Notice`] is the card on screen. The manager
//! decides when the card moves and goes. [`WebNoticeView`] writes to the page and
//! [`doubles::FakeNoticeView`] is a stand-in for tests.

use std::cell::RefCell;
use std::rc::Rc;

use aiia_ui_web::dom;
use aiia_ui_web::events::Listener;
use web_sys::HtmlElement;

/// The card as the page's script styles it, in the order of its declarations.
const ROOT_STYLE: &str = "position: fixed; top: 20px; right: 20px; background: rgba(30, 30, 40, 0.95); border: 1px solid rgba(255, 255, 255, 0.2); border-radius: 12px; padding: 1rem; max-width: 300px; z-index: 10000; box-shadow: 0 10px 30px rgba(0, 0, 0, 0.3); backdrop-filter: blur(10px); color: #f5f5f7; font-family: inherit;";
const TITLE_STYLE: &str = "font-weight: 600; margin-bottom: 0.5rem; font-size: 1rem;";
const MESSAGE_STYLE: &str = "font-size: 0.9rem; line-height: 1.4; color: rgba(245, 245, 247, 0.8);";
const CLOSE_STYLE: &str = "position: absolute; top: 0.5rem; right: 0.5rem; background: none; border: none; color: rgba(245, 245, 247, 0.6); cursor: pointer; font-size: 1.2rem; padding: 0.25rem; border-radius: 4px; transition: all 0.2s ease;";

/// The close button when the pointer is over it, and when it leaves.
const CLOSE_HOVER: (&str, &str) = ("rgba(255, 255, 255, 0.1)", "#f5f5f7");
const CLOSE_IDLE: (&str, &str) = ("none", "rgba(245, 245, 247, 0.6)");

/// A card on screen.
pub trait Notice {
    /// Set a style of the card itself, by its CSS name.
    fn set_style(&self, property: &str, value: &str);
    /// Take the card out of the page and let go of its listeners.
    fn detach(&self);
}

pub trait NoticeView {
    /// Build a card and add it to the page. `on_close` runs when the person clicks its close
    /// button. `None` when the page cannot take the card.
    fn open(
        &self,
        title: &str,
        message: &str,
        close_label: &str,
        on_close: Rc<dyn Fn()>,
    ) -> Option<Rc<dyn Notice>>;
}

/// The cards of the page.
#[derive(Debug, Clone, Copy, Default)]
pub struct WebNoticeView;

struct WebNotice {
    root: HtmlElement,
    listeners: RefCell<Vec<Listener>>,
}

fn div(class: &str) -> Option<HtmlElement> {
    let element = dom::create_html("div").ok()?;
    element.set_class_name(class);
    Some(element)
}

fn set_css(element: &HtmlElement, css: &str) {
    element.style().set_css_text(css);
}

impl NoticeView for WebNoticeView {
    fn open(
        &self,
        title: &str,
        message: &str,
        close_label: &str,
        on_close: Rc<dyn Fn()>,
    ) -> Option<Rc<dyn Notice>> {
        let root = div("in-page-notification")?;
        let content = div("in-page-notification-content")?;
        let title_element = div("in-page-notification-title")?;
        dom::set_text(&title_element, title);
        let message_element = div("in-page-notification-message")?;
        dom::set_text(&message_element, message);
        let close = dom::create_html("button").ok()?;
        close.set_class_name("in-page-notification-close");
        dom::set_text(&close, "×");
        dom::set_attr(&close, "aria-label", close_label);

        for child in [&title_element, &message_element, &close] {
            content.append_child(child).ok()?;
        }
        root.append_child(&content).ok()?;

        set_css(&root, ROOT_STYLE);
        set_css(&title_element, TITLE_STYLE);
        set_css(&message_element, MESSAGE_STYLE);
        set_css(&close, CLOSE_STYLE);
        dom::body()?.append_child(&root).ok()?;

        let mut listeners = Vec::new();
        listeners.push(
            Listener::add(close.as_ref(), "click", move |_: web_sys::Event| on_close()).ok()?,
        );
        for (kind, (background, color)) in [("mouseenter", CLOSE_HOVER), ("mouseleave", CLOSE_IDLE)]
        {
            let button = close.clone();
            listeners.push(
                Listener::add(close.as_ref(), kind, move |_: web_sys::Event| {
                    dom::set_style(&button, "background", background);
                    dom::set_style(&button, "color", color);
                })
                .ok()?,
            );
        }
        Some(Rc::new(WebNotice {
            root,
            listeners: RefCell::new(listeners),
        }))
    }
}

impl Notice for WebNotice {
    fn set_style(&self, property: &str, value: &str) {
        dom::set_style(&self.root, property, value);
    }

    fn detach(&self) {
        self.root.remove();
        // The listeners go in a later turn if the click that closed the card is still running, so
        // the closure of a click is never freed while it runs. A `Listener` frees its closure on
        // drop, and `detach` runs from a timer, never from the click.
        self.listeners.borrow_mut().clear();
    }
}

pub mod doubles {
    //! A card that writes to the trace, for tests on the host.

    use std::cell::{Cell, RefCell};

    use aiia_ui_web::notify::doubles::Trace;
    use serde_json::json;

    use super::*;

    struct FakeNotice {
        trace: Trace,
        /// The close handler stays until the card is taken out, as the listener does.
        on_close: RefCell<Option<Rc<dyn Fn()>>>,
    }

    impl Notice for FakeNotice {
        fn set_style(&self, property: &str, value: &str) {
            self.trace
                .push(json!({"e": "inpage", "op": "style", "prop": property, "value": value}));
        }

        fn detach(&self) {
            self.trace.push(json!({"e": "inpage", "op": "remove"}));
            self.on_close.borrow_mut().take();
        }
    }

    pub struct FakeNoticeView {
        trace: Trace,
        /// The page cannot take a card.
        pub refuse: Cell<bool>,
        last: RefCell<Option<Rc<FakeNotice>>>,
    }

    impl FakeNoticeView {
        pub fn new(trace: Trace) -> Self {
            Self {
                trace,
                refuse: Cell::new(false),
                last: RefCell::new(None),
            }
        }

        /// The person clicks the close button of the card that opened last.
        pub fn click_close(&self) {
            let handler = self
                .last
                .borrow()
                .as_ref()
                .and_then(|notice| notice.on_close.borrow().clone());
            if let Some(handler) = handler {
                handler();
            }
        }
    }

    impl NoticeView for FakeNoticeView {
        fn open(
            &self,
            title: &str,
            message: &str,
            close_label: &str,
            on_close: Rc<dyn Fn()>,
        ) -> Option<Rc<dyn Notice>> {
            if self.refuse.get() {
                return None;
            }
            self.trace.push(json!({
                "e": "inpage",
                "op": "create",
                "title": title,
                "message": message,
                "label": close_label,
            }));
            let notice = Rc::new(FakeNotice {
                trace: self.trace.clone(),
                on_close: RefCell::new(Some(on_close)),
            });
            *self.last.borrow_mut() = Some(Rc::clone(&notice));
            Some(notice)
        }
    }
}

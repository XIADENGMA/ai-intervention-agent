//! The Close button and the "service stopped" card (F-004).
//!
//! `closeInterface` asks the server to stop. When it did, the waiting page turns into a card with a
//! check mark. The card is a state of the page and not its end: the next question shows the page
//! again (`leave`), and so does a task list from a live service once the 5 s grace is over
//! (`note_service_answered`). [`ClosedCard`] holds what the card replaced, so that leaving puts it
//! back. The rules for the text and the grace are in [`aiia_ui_core::submit`] and
//! [`aiia_ui_core::board`].

use std::cell::{Cell, RefCell};
use std::rc::Rc;

use aiia_ui_core::board::closed_card_may_leave;
use aiia_ui_core::jscompat;
use aiia_ui_core::status::StatusKind;
use aiia_ui_core::submit::{
    CLOSE_RELOAD_DELAY_MS, CLOSE_TIMEOUT_MS, CLOSED_ICON_HTML, keys, restored_card_text,
};
use aiia_ui_web::dom::{self, TrustedHtml};
use aiia_ui_web::els::Els;
use aiia_ui_web::events::Listener;
use aiia_ui_web::http::HttpRequest;
use web_sys::{Element, Event, HtmlElement};

use crate::app_ctx::AppCtx;
use crate::seams::BoardHooks;
use crate::submit::{EndGuard, Lifetime, OneShots, start_now};

/// The title and the description of the waiting page.
const TITLE: &str = "#no-content-container .no-content-title";
const DESCRIPTION: &str = "#no-content-container .no-content-description";

/// The spinner line of the waiting page, which the card hides.
const PROGRESS: &str = "#no-content-container .no-content-progress";

/// The elements that carry a message of the status line. Hidden while the card is up, and left
/// hidden when it goes: the next message shows the one that it needs.
const STATUS_IDS: [&str; 2] = ["no-content-status-message", "status-message"];

/// A line of the card as it was before the card: the key that translates it and its text.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Line {
    pub key: Option<String>,
    pub text: String,
}

/// A part of the waiting page that the card hides.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Part {
    Progress,
    Buttons,
    Badge,
}

/// What the card replaced.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct Memory {
    pub title: Option<Line>,
    pub description: Option<Line>,
    /// The parts that were there, each with its inline `display` value from before.
    pub hidden: Vec<(Part, String)>,
}

/// Where the page goes when a stop did not stop the service.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Destination {
    Origin,
    Blank,
}

/// What the card reads from the page and writes to it.
pub trait CardView {
    /// `_captureClosedCard` without the time: the lines and the parts that the card will change.
    fn capture(&self) -> Memory;
    /// Draw the card: the check mark, the two texts, and the hidden parts.
    fn show(&self, title: &str, description: &str);
    /// Put back what `memory` holds. A line goes back as [`restored_card_text`] says.
    fn restore(&self, memory: &Memory, translate: &dyn Fn(&str) -> String);
    /// `window.location.reload()`. Gives `false` when the browser refused.
    fn reload(&self) -> bool;
    /// `window.location.href = ...`. Gives `false` when the browser refused.
    fn go_to(&self, destination: Destination) -> bool;
}

/// The card that is up: when it came, and what it replaced.
struct Taken {
    at_ms: f64,
    memory: Memory,
}

/// The Close button and the card.
pub struct ClosedCard {
    ctx: AppCtx,
    view: Rc<dyn CardView>,
    card: RefCell<Option<Taken>>,
    /// One stop request at a time. A second one reaches a service that is going away, fails, and
    /// the failure path reloads the page that the card was written to spare.
    in_flight: Cell<bool>,
    life: Lifetime,
    later: OneShots,
}

impl ClosedCard {
    pub fn new(ctx: AppCtx, view: Rc<dyn CardView>) -> Rc<Self> {
        Rc::new(Self {
            ctx,
            view,
            card: RefCell::new(None),
            in_flight: Cell::new(false),
            life: Lifetime::default(),
            later: OneShots::default(),
        })
    }

    /// The guard that tells the stop request that is still on its way that the page is gone.
    pub fn lifetime_guard(&self) -> EndGuard {
        self.life.guard()
    }

    /// The click on Close, `closeInterface`.
    pub fn press(self: &Rc<Self>) {
        let me = Rc::clone(self);
        start_now(
            &*self.ctx.spawner(),
            Box::pin(async move { me.close_interface().await }),
        );
    }

    /// `closeInterface`. A stop that did not stop the service ends with a reload 2 s later.
    pub async fn close_interface(self: &Rc<Self>) {
        if self.in_flight.get() || self.is_up() {
            return;
        }
        self.in_flight.set(true);
        let seams = self.ctx.seams();
        seams
            .status
            .status(&seams.translate.t(keys::CLOSING, None), StatusKind::Info);
        let request = HttpRequest::post("/api/close")
            .with_header("Content-Type", "application/json")
            .with_timeout(CLOSE_TIMEOUT_MS);
        let response = self.ctx.http().send(request).await;
        if self.life.ended() {
            return;
        }
        let stopped = match response {
            // `await response.json()` throws for a body that is not JSON, and the catch says so.
            Ok(response) => match jscompat::parse_json(&response.body) {
                Ok(_) if response.ok() => true,
                Ok(_) => {
                    seams.status.status(
                        &seams.translate.t(keys::CLOSE_FAILED, None),
                        StatusKind::Error,
                    );
                    false
                }
                Err(_) => {
                    self.close_failed();
                    false
                }
            },
            Err(_) => {
                self.close_failed();
                false
            }
        };
        self.in_flight.set(false);
        if stopped {
            self.render();
            return;
        }
        let me = Rc::clone(self);
        self.later
            .after(&*self.ctx.scheduler(), CLOSE_RELOAD_DELAY_MS, move || {
                me.refresh_page_safely()
            });
    }

    fn close_failed(&self) {
        let seams = self.ctx.seams();
        seams.status.status(
            &seams.translate.t(keys::CLOSE_UI_FAILED, None),
            StatusKind::Error,
        );
    }

    /// `refreshPageSafely`: reload, or go to the origin, or to a blank page.
    fn refresh_page_safely(&self) {
        let _ = self.view.reload()
            || self.view.go_to(Destination::Origin)
            || self.view.go_to(Destination::Blank);
    }

    /// `renderClosedTerminalState`.
    pub fn render(&self) {
        let seams = self.ctx.seams();
        seams.animations.retire();
        seams.live.show_no_content_page();
        // Taken once the page is in the waiting state and before anything changes, and not again by
        // a second call: that one would take the card for what it replaced.
        if self.card.borrow().is_none() {
            let taken = Taken {
                at_ms: self.ctx.clock().now_ms(),
                memory: self.view.capture(),
            };
            *self.card.borrow_mut() = Some(taken);
        }
        self.view.show(
            &seams.translate.t(keys::CLOSED_TITLE, None),
            &seams.translate.t(keys::CLOSED_HINT, None),
        );
    }

    /// `leaveClosedTerminalState`: put back what the card changed. The page is a waiting page
    /// again, and the caller decides what is shown. Gives `false` when no card was up.
    pub fn leave_card(&self) -> bool {
        let Some(taken) = self.card.borrow_mut().take() else {
            return false;
        };
        let seams = self.ctx.seams();
        self.view
            .restore(&taken.memory, &|key| seams.translate.t(key, None));
        seams.animations.reactivate();
        true
    }

    /// The card is up.
    pub fn is_up(&self) -> bool {
        self.card.borrow().is_some()
    }

    /// `noteServiceAnswered`: a task list has come from a live service. After the grace, the page
    /// that shows the card knows that the service is back.
    pub fn note_service_answered(&self) -> bool {
        let Some(at_ms) = self.card.borrow().as_ref().map(|taken| taken.at_ms) else {
            return false;
        };
        // The clock is read as whole milliseconds, as `Date.now()` gives them.
        if !closed_card_may_leave(at_ms as i64, self.ctx.clock().now_ms() as i64) {
            return false;
        }
        self.leave_card()
    }
}

/// The three hooks of the board that concern the card. The driver of S2 asks `closed_card_up` when
/// it shows the waiting page, calls `leave_closed_card` when it shows a task, and tells
/// `service_answered` for each task list that a live service sent.
impl BoardHooks for ClosedCard {
    fn service_answered(&self) {
        self.note_service_answered();
    }

    fn closed_card_up(&self) -> bool {
        self.is_up()
    }

    fn leave_closed_card(&self) {
        self.leave_card();
    }
}

/// The page: the waiting card and its parts.
pub struct WebCardView {
    els: Rc<Els>,
}

impl WebCardView {
    pub fn new(ctx: &AppCtx) -> Self {
        Self { els: ctx.els() }
    }

    fn part(&self, part: Part) -> Option<HtmlElement> {
        match part {
            Part::Progress => dom::query::<HtmlElement>(PROGRESS),
            Part::Buttons => Some(self.els.no_content_buttons.clone()),
            Part::Badge => Some(self.els.sse_status_indicator.clone()),
        }
    }
}

fn line_of(selector: &str) -> Option<Line> {
    let element = dom::query::<Element>(selector)?;
    Some(Line {
        key: dom::attr(&element, "data-i18n"),
        text: element.text_content().unwrap_or_default(),
    })
}

/// `_setCardText`: `data-i18n` is pointed at the closed copy and not removed. A language switch
/// then writes the closed text, where an element without a key would stay in the old language.
fn set_card_text(selector: &str, key: &str, text: &str) {
    let Some(element) = dom::query::<Element>(selector) else {
        return;
    };
    dom::set_attr(&element, "data-i18n", key);
    dom::set_text(&element, text);
}

impl CardView for WebCardView {
    fn capture(&self) -> Memory {
        let hidden = [Part::Progress, Part::Buttons, Part::Badge]
            .into_iter()
            .filter_map(|part| {
                let element = self.part(part)?;
                let display = element.style().get_property_value("display").ok()?;
                Some((part, display))
            })
            .collect();
        Memory {
            title: line_of(TITLE),
            description: line_of(DESCRIPTION),
            hidden,
        }
    }

    fn show(&self, title: &str, description: &str) {
        dom::set_html(
            &self.els.hourglass_lottie,
            &TrustedHtml::new(CLOSED_ICON_HTML),
        );
        set_card_text(TITLE, keys::CLOSED_TITLE, title);
        set_card_text(DESCRIPTION, keys::CLOSED_HINT, description);
        for part in [Part::Progress, Part::Buttons, Part::Badge] {
            if let Some(element) = self.part(part) {
                dom::set_style(&element, "display", "none");
            }
        }
        for id in STATUS_IDS {
            if let Some(element) = dom::by_id::<HtmlElement>(id) {
                dom::set_style(&element, "display", "none");
            }
        }
    }

    fn restore(&self, memory: &Memory, translate: &dyn Fn(&str) -> String) {
        for (selector, line) in [(TITLE, &memory.title), (DESCRIPTION, &memory.description)] {
            let (Some(line), Some(element)) = (line, dom::query::<Element>(selector)) else {
                continue;
            };
            let restored = restored_card_text(line.key.as_deref(), &line.text, translate);
            match &restored.attribute {
                Some(key) => dom::set_attr(&element, "data-i18n", key),
                None => dom::remove_attr(&element, "data-i18n"),
            }
            dom::set_text(&element, &restored.text);
        }
        for (part, display) in &memory.hidden {
            if let Some(element) = self.part(*part) {
                dom::set_style(&element, "display", display);
            }
        }
    }

    fn reload(&self) -> bool {
        dom::window().is_ok_and(|window| window.location().reload().is_ok())
    }

    fn go_to(&self, destination: Destination) -> bool {
        let Ok(window) = dom::window() else {
            return false;
        };
        let location = window.location();
        match destination {
            Destination::Origin => location
                .origin()
                .is_ok_and(|origin| location.set_href(&origin).is_ok()),
            Destination::Blank => location.set_href("about:blank").is_ok(),
        }
    }
}

/// Bind the click of the Close button. The old page wired it once, with a flag on the element.
pub(crate) fn bind_button(ctx: &AppCtx, card: &Rc<ClosedCard>) {
    let card = Rc::clone(card);
    let button = ctx.els().close_btn.clone();
    match Listener::add(&button, "click", move |_: Event| card.press()) {
        Ok(listener) => ctx.keep(listener),
        Err(error) => web_sys::console::warn_1(&wasm_bindgen::JsValue::from_str(&format!(
            "Cannot bind the Close button: {error}"
        ))),
    }
}

pub mod doubles {
    //! A record of what the card did, for host tests.

    use std::cell::{Cell, RefCell};

    use super::{CardView, Destination, Memory};

    #[derive(Debug, Default)]
    pub struct FakeCardView {
        /// What `capture` hands back.
        pub memory: RefCell<Memory>,
        /// The texts of the last `show`.
        pub shown: RefCell<Option<(String, String)>>,
        /// What `restore` was given, with the text that it asked the translator for each line.
        pub restored: RefCell<Vec<Memory>>,
        pub captures: Cell<u32>,
        pub reloads: Cell<u32>,
        /// Whether `reload` fails.
        pub reload_fails: Cell<bool>,
        pub went_to: RefCell<Vec<Destination>>,
        /// The destinations that the browser refuses.
        pub refused: RefCell<Vec<Destination>>,
    }

    impl CardView for FakeCardView {
        fn capture(&self) -> Memory {
            self.captures.set(self.captures.get() + 1);
            self.memory.borrow().clone()
        }

        fn show(&self, title: &str, description: &str) {
            *self.shown.borrow_mut() = Some((title.to_owned(), description.to_owned()));
        }

        fn restore(&self, memory: &Memory, _translate: &dyn Fn(&str) -> String) {
            self.restored.borrow_mut().push(memory.clone());
        }

        fn reload(&self) -> bool {
            self.reloads.set(self.reloads.get() + 1);
            !self.reload_fails.get()
        }

        fn go_to(&self, destination: Destination) -> bool {
            self.went_to.borrow_mut().push(destination);
            !self.refused.borrow().contains(&destination)
        }
    }
}

#[cfg(test)]
mod tests {
    use super::doubles::FakeCardView;
    use super::*;
    use crate::submit::doubles::{Page, in_owner};
    use aiia_ui_web::http::{HttpError, Method};

    fn card_of(page: &Page) -> (Rc<ClosedCard>, Rc<FakeCardView>) {
        let view = Rc::new(FakeCardView::default());
        let card = ClosedCard::new(page.ctx, view.clone());
        (card, view)
    }

    fn line(key: &str, text: &str) -> Line {
        Line {
            key: Some(key.to_owned()),
            text: text.to_owned(),
        }
    }

    fn waiting_page() -> Memory {
        Memory {
            title: Some(line("page.noContent.title", "Waiting")),
            description: Some(line("page.noContent.description", "Nothing yet")),
            hidden: vec![
                (Part::Progress, String::new()),
                (Part::Buttons, "flex".to_owned()),
            ],
        }
    }

    #[test]
    fn closing_stops_the_service_and_shows_the_card() {
        in_owner(|| {
            let page = Page::new();
            let (card, view) = card_of(&page);
            page.handles.http.answer("/api/close", 200, "{}");
            card.press();
            page.handles.settle();

            let requests = page.handles.http.requests();
            assert_eq!(requests.len(), 1);
            assert_eq!(requests[0].method, Method::Post);
            assert_eq!(requests[0].timeout_ms, Some(10_000));
            assert_eq!(requests[0].header("content-type"), Some("application/json"));
            assert!(matches!(requests[0].body, aiia_ui_web::http::Body::None));
            assert_eq!(page.said(), ["status.closingWebUI (info)"]);
            assert!(card.is_up());
            assert_eq!(
                *view.shown.borrow(),
                Some((
                    "status.closedTitle".to_owned(),
                    "status.closedHint".to_owned()
                ))
            );
            assert_eq!(page.animations.calls.all(), ["retire"]);
            assert_eq!(page.live.calls.all(), ["show_no_content_page"]);
            assert_eq!(view.reloads.get(), 0);
            assert_eq!(page.handles.scheduler.pending(), 0, "no reload is waiting");
        });
    }

    #[test]
    fn a_second_render_does_not_take_the_card_for_the_page() {
        in_owner(|| {
            let page = Page::new();
            let (card, view) = card_of(&page);
            *view.memory.borrow_mut() = waiting_page();
            card.render();
            *view.memory.borrow_mut() = Memory::default();
            card.render();
            assert_eq!(view.captures.get(), 1);
            assert!(card.leave_card());
            assert_eq!(*view.restored.borrow(), [waiting_page()]);
        });
    }

    #[test]
    fn leaving_puts_back_what_the_card_replaced_and_starts_the_animation_again() {
        in_owner(|| {
            let page = Page::new();
            let (card, view) = card_of(&page);
            *view.memory.borrow_mut() = waiting_page();
            card.render();
            assert!(card.is_up());
            assert!(card.leave_card());
            assert!(!card.is_up());
            assert_eq!(*view.restored.borrow(), [waiting_page()]);
            assert_eq!(page.animations.calls.all(), ["retire", "reactivate"]);
            assert!(!card.leave_card(), "there is no card to leave twice");
            assert_eq!(view.restored.borrow().len(), 1);
        });
    }

    #[test]
    fn a_refusal_says_so_and_the_page_reloads_two_seconds_later() {
        in_owner(|| {
            let page = Page::new();
            let (card, view) = card_of(&page);
            page.handles.http.answer("/api/close", 500, "{}");
            card.press();
            page.handles.settle();
            assert_eq!(
                page.said(),
                ["status.closingWebUI (info)", "status.closeFailed (error)"]
            );
            assert!(!card.is_up());
            page.handles.advance(1999);
            assert_eq!(view.reloads.get(), 0);
            page.handles.advance(1);
            assert_eq!(view.reloads.get(), 1);
        });
    }

    #[test]
    fn a_network_error_says_so_and_the_page_reloads() {
        in_owner(|| {
            let page = Page::new();
            let (card, view) = card_of(&page);
            page.handles.http.fail(
                "/api/close",
                HttpError::Network {
                    url: "/api/close".to_owned(),
                    reason: "Failed to fetch".to_owned(),
                },
            );
            card.press();
            page.handles.settle();
            assert_eq!(
                page.said(),
                ["status.closingWebUI (info)", "status.closeUIFailed (error)"]
            );
            page.handles.advance(2000);
            assert_eq!(view.reloads.get(), 1);
        });
    }

    #[test]
    fn a_stop_that_worked_but_did_not_answer_with_json_counts_as_failed() {
        in_owner(|| {
            let page = Page::new();
            let (card, view) = card_of(&page);
            page.handles.http.answer("/api/close", 200, "stopped");
            card.press();
            page.handles.settle();
            assert!(!card.is_up(), "the old page shows no card for it");
            assert_eq!(
                page.said(),
                ["status.closingWebUI (info)", "status.closeUIFailed (error)"]
            );
            page.handles.advance(2000);
            assert_eq!(view.reloads.get(), 1);
        });
    }

    #[test]
    fn a_reload_that_the_browser_refuses_goes_to_the_origin_and_then_to_a_blank_page() {
        in_owner(|| {
            let page = Page::new();
            let (card, view) = card_of(&page);
            view.reload_fails.set(true);
            view.refused.borrow_mut().push(Destination::Origin);
            page.handles.http.answer("/api/close", 500, "{}");
            card.press();
            page.handles.settle();
            page.handles.advance(2000);
            assert_eq!(view.reloads.get(), 1);
            assert_eq!(
                *view.went_to.borrow(),
                [Destination::Origin, Destination::Blank]
            );
        });
        in_owner(|| {
            let page = Page::new();
            let (card, view) = card_of(&page);
            view.reload_fails.set(true);
            page.handles.http.answer("/api/close", 500, "{}");
            card.press();
            page.handles.settle();
            page.handles.advance(2000);
            assert_eq!(*view.went_to.borrow(), [Destination::Origin]);
        });
    }

    #[test]
    fn one_stop_request_at_a_time_and_none_while_the_card_is_up() {
        in_owner(|| {
            let page = Page::new();
            let (card, _) = card_of(&page);
            page.handles.http.answer("/api/close", 200, "{}");
            page.handles.http.hold("/api/close");
            card.press();
            card.press();
            page.handles.settle();
            assert_eq!(page.handles.http.count("/api/close"), 1);

            page.handles.http.release("/api/close");
            page.handles.settle();
            assert!(card.is_up());
            card.press();
            page.handles.settle();
            assert_eq!(page.handles.http.count("/api/close"), 1);
        });
    }

    #[test]
    fn a_task_list_from_a_live_service_ends_the_card_only_after_the_grace() {
        in_owner(|| {
            let page = Page::new();
            let (card, view) = card_of(&page);
            card.render();
            assert!(!card.note_service_answered());
            page.handles.clock.advance(4999.0);
            assert!(!card.note_service_answered());
            assert!(card.is_up());
            page.handles.clock.advance(1.0);
            assert!(card.note_service_answered());
            assert!(!card.is_up());
            assert_eq!(view.restored.borrow().len(), 1);
            assert!(!card.note_service_answered(), "no card, nothing to end");
        });
    }

    #[test]
    fn the_driver_reaches_the_card_through_the_three_hooks() {
        in_owner(|| {
            let page = Page::new();
            let (card, view) = card_of(&page);
            let hooks: &dyn BoardHooks = &*card;
            assert!(!hooks.closed_card_up());
            card.render();
            assert!(hooks.closed_card_up());

            hooks.service_answered();
            assert!(hooks.closed_card_up(), "the grace is not over");
            page.handles.clock.advance(5000.0);
            hooks.service_answered();
            assert!(!hooks.closed_card_up());
            assert_eq!(view.restored.borrow().len(), 1);

            card.render();
            hooks.leave_closed_card();
            assert!(
                !hooks.closed_card_up(),
                "a task on screen takes the card away"
            );
            assert_eq!(view.restored.borrow().len(), 2);
            hooks.leave_closed_card();
            assert_eq!(
                view.restored.borrow().len(),
                2,
                "no card, nothing to put back"
            );
        });
    }

    #[test]
    fn a_clock_that_went_backwards_does_not_hold_the_card_up() {
        in_owner(|| {
            let page = Page::new();
            let (card, _) = card_of(&page);
            card.render();
            page.handles.clock.jump_wall(1_000.0);
            assert!(card.note_service_answered());
        });
    }

    #[test]
    fn a_page_that_is_gone_is_not_touched_by_an_answer_that_comes_late() {
        in_owner(|| {
            let page = Page::new();
            let (card, view) = card_of(&page);
            page.handles.http.answer("/api/close", 200, "{}");
            page.handles.http.hold("/api/close");
            let guard = card.lifetime_guard();
            card.press();
            page.handles.settle();
            drop(guard);
            page.handles.http.release("/api/close");
            page.handles.settle();
            assert!(!card.is_up());
            assert!(view.shown.borrow().is_none());
        });
    }
}

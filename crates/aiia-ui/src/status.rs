//! The status line: short messages as a toast or as text in the page.
//!
//! Replaces `showStatus`, `hideInlineStatus` and `_showToast` of `app.js:1155-1340`. The rule that
//! picks the place is `aiia_ui_core::status::plan`. This module runs the plan: it writes through a
//! [`StatusView`] and owns the timers.
//!
//! The toast is one pill, `#_aiia-toast`, that the first message creates and later messages
//! reuse. A new message while the pill shows cancels the pending hide, so the pill stays for the
//! new time. That is what the old page does, and `tools/golden/js/ui_status.mjs` records it.

use std::cell::RefCell;
use std::rc::{Rc, Weak};

use aiia_ui_core::status::{PageState, Plan, Slot, StatusKind, plan};
use aiia_ui_web::dom;
use aiia_ui_web::els::Els;
use aiia_ui_web::timers::{Scheduler, TimerToken};
use web_sys::HtmlElement;

use crate::app_ctx::AppCtx;
use crate::seams::Status;

/// The id of the toast pill.
pub const TOAST_ID: &str = "_aiia-toast";

/// The transform of a pill that is out of sight, above the page.
pub const TOAST_HIDDEN_TRANSFORM: &str = "translateX(-50%) translateY(-120%)";

/// The transform of a pill that is on screen.
pub const TOAST_SHOWN_TRANSFORM: &str = "translateX(-50%) translateY(0)";

/// The style that the pill gets when it is made, in the order that the old script writes it.
/// The names are CSS names. The script writes the same properties under their camel case names.
pub const TOAST_STYLE: &[(&str, &str)] = &[
    ("position", "fixed"),
    ("top", "1rem"),
    ("left", "50%"),
    ("transform", TOAST_HIDDEN_TRANSFORM),
    ("padding", "0.6rem 1.2rem"),
    ("border-radius", "10px"),
    ("font-size", "0.9rem"),
    ("font-weight", "500"),
    ("color", "var(--text-primary)"),
    ("background", "var(--bg-tertiary)"),
    ("box-shadow", "var(--shadow-lg)"),
    ("border", "1px solid var(--border-primary)"),
    ("z-index", "9999"),
    ("transition", "transform 0.3s ease, opacity 0.3s ease"),
    ("opacity", "0"),
    ("pointer-events", "none"),
    ("white-space", "normal"),
    ("overflow-wrap", "anywhere"),
    ("text-align", "center"),
    ("width", "max-content"),
    ("max-width", "min(90vw, 36rem)"),
];

/// Where the status line writes. [`WebStatusView`] is the page and
/// [`doubles::FakeStatusView`] is a stand-in for tests.
pub trait StatusView {
    /// Read the page: the waiting card on screen, a dialog open.
    fn page_state(&self) -> PageState;
    /// Write the message into the inline box and show it.
    fn show_inline(&self, slot: Slot, message: &str, kind: StatusKind);
    fn hide_inline(&self, slot: Slot);
    /// Set the text of the pill. The first call makes the pill.
    fn toast_text(&self, message: &str);
    /// Slide the pill into view, or out of it.
    fn toast_shown(&self, shown: bool);
}

#[derive(Default)]
struct Timers {
    /// The dismiss timer of each inline box, in the order of [`slot_index`].
    inline: [Option<TimerToken>; 2],
    toast_hide: Option<TimerToken>,
    toast_frame: Option<TimerToken>,
}

const fn slot_index(slot: Slot) -> usize {
    match slot {
        Slot::Task => 0,
        Slot::NoContent => 1,
    }
}

struct Inner {
    view: Rc<dyn StatusView>,
    scheduler: Rc<dyn Scheduler>,
    timers: RefCell<Timers>,
}

/// Shows messages. Dropping the line cancels its timers.
#[derive(Clone)]
pub struct StatusLine {
    inner: Rc<Inner>,
}

impl StatusLine {
    pub fn new(view: Rc<dyn StatusView>, scheduler: Rc<dyn Scheduler>) -> Self {
        Self {
            inner: Rc::new(Inner {
                view,
                scheduler,
                timers: RefCell::new(Timers::default()),
            }),
        }
    }

    /// The status line of the page, writing to the shell that `ctx` holds.
    pub fn for_page(ctx: &AppCtx) -> Self {
        Self::new(Rc::new(WebStatusView::new(ctx.els())), ctx.scheduler())
    }

    /// `showStatus(message, kind)`.
    pub fn show(&self, message: &str, kind: StatusKind) {
        match plan(kind, self.inner.view.page_state()) {
            Plan::Nothing => {}
            Plan::Toast { duration_ms } => self.toast(message, duration_ms),
            Plan::Inline {
                slot,
                dismiss_after_ms,
            } => self.inline(slot, message, kind, dismiss_after_ms),
        }
    }

    /// `hideInlineStatus()`: hide the box of the task page and stop its timer. The box of the
    /// waiting page is left as it is.
    pub fn hide_inline(&self) {
        let inner = &self.inner;
        inner.timers.borrow_mut().inline[slot_index(Slot::Task)] = None;
        inner.view.hide_inline(Slot::Task);
    }

    fn inline(&self, slot: Slot, message: &str, kind: StatusKind, dismiss_after_ms: Option<u32>) {
        let inner = &self.inner;
        // A newer message cancels the older hide.
        inner.timers.borrow_mut().inline[slot_index(slot)] = None;
        inner.view.show_inline(slot, message, kind);
        if let Some(ms) = dismiss_after_ms {
            let view = Rc::clone(&inner.view);
            let token = inner
                .scheduler
                .after(ms, Box::new(move || view.hide_inline(slot)));
            inner.timers.borrow_mut().inline[slot_index(slot)] = Some(token);
        }
    }

    /// `_showToast(message, durationMs)`: the pill, for `duration_ms`, whatever page is on screen.
    pub fn toast(&self, message: &str, duration_ms: u32) {
        let inner = &self.inner;
        inner.view.toast_text(message);

        let view = Rc::clone(&inner.view);
        let frame = inner
            .scheduler
            .next_frame(Box::new(move || view.toast_shown(true)));

        let view = Rc::clone(&inner.view);
        let weak: Weak<Inner> = Rc::downgrade(inner);
        let hide = inner.scheduler.after(
            duration_ms,
            Box::new(move || {
                view.toast_shown(false);
                // A frame that is still waiting would show a pill that has just gone.
                if let Some(inner) = weak.upgrade() {
                    inner.timers.borrow_mut().toast_frame = None;
                }
            }),
        );

        // Keeping the new tokens drops the old ones, and a dropped token cancels its timer. So a
        // newer message cancels the hide of the older one, and its frame if that has not run.
        let mut timers = inner.timers.borrow_mut();
        timers.toast_frame = Some(frame);
        timers.toast_hide = Some(hide);
    }
}

impl Status for StatusLine {
    fn status(&self, message: &str, kind: StatusKind) {
        self.show(message, kind);
    }

    fn hide_inline(&self) {
        StatusLine::hide_inline(self);
    }

    fn toast(&self, message: &str, duration_ms: u32) {
        StatusLine::toast(self, message, duration_ms);
    }
}

/// The status line in the page: the two inline boxes and the pill.
pub struct WebStatusView {
    els: Rc<Els>,
}

impl WebStatusView {
    pub fn new(els: Rc<Els>) -> Self {
        Self { els }
    }

    fn box_of(&self, slot: Slot) -> &HtmlElement {
        match slot {
            Slot::Task => &self.els.status_message,
            Slot::NoContent => &self.els.no_content_status_message,
        }
    }

    /// The pill, made and put at the end of `<body>` the first time.
    fn pill(&self) -> Option<HtmlElement> {
        if let Some(pill) = dom::by_id::<HtmlElement>(TOAST_ID) {
            return Some(pill);
        }
        let pill = dom::create_html("div").ok()?;
        pill.set_id(TOAST_ID);
        dom::set_attr(&pill, "role", "status");
        dom::set_attr(&pill, "aria-live", "polite");
        for (property, value) in TOAST_STYLE {
            dom::set_style(&pill, property, value);
        }
        dom::body()?.append_child(&pill).ok()?;
        Some(pill)
    }
}

impl StatusView for WebStatusView {
    fn page_state(&self) -> PageState {
        let display = self
            .els
            .no_content_container
            .style()
            .get_property_value("display")
            .unwrap_or_default();
        let hidden = [
            dom::has_class(&self.els.settings_panel, "hidden"),
            dom::has_class(&self.els.code_paste_panel, "hidden"),
        ];
        PageState::read(&display, &hidden)
    }

    fn show_inline(&self, slot: Slot, message: &str, kind: StatusKind) {
        let element = self.box_of(slot);
        dom::set_text(element, message);
        element.set_class_name(&format!("status-message status-{}", kind.as_str()));
        dom::set_style(element, "display", "block");
    }

    fn hide_inline(&self, slot: Slot) {
        dom::set_style(self.box_of(slot), "display", "none");
    }

    fn toast_text(&self, message: &str) {
        if let Some(pill) = self.pill() {
            dom::set_text(&pill, message);
        }
    }

    fn toast_shown(&self, shown: bool) {
        if let Some(pill) = self.pill() {
            let (transform, opacity) = if shown {
                (TOAST_SHOWN_TRANSFORM, "1")
            } else {
                (TOAST_HIDDEN_TRANSFORM, "0")
            };
            dom::set_style(&pill, "transform", transform);
            dom::set_style(&pill, "opacity", opacity);
        }
    }
}

/// A status view for tests: plain data, and the same snapshot that the recorder writes.
pub mod doubles {
    use std::cell::RefCell;

    use serde_json::{Value, json};

    use super::*;

    #[derive(Debug, Clone, Default, PartialEq, Eq)]
    struct InlineBox {
        text: String,
        class: String,
        display: String,
    }

    #[derive(Debug, Clone, PartialEq, Eq)]
    struct Pill {
        text: String,
        opacity: String,
        transform: String,
    }

    #[derive(Debug, Default)]
    struct State {
        container_display: String,
        settings_hidden: bool,
        paste_hidden: bool,
        task: InlineBox,
        no_content: InlineBox,
        pill: Option<Pill>,
    }

    /// The page as plain data. Both dialogs start hidden and the waiting card has no inline
    /// `display`, as in the fixture of the recorder.
    #[derive(Debug)]
    pub struct FakeStatusView {
        state: RefCell<State>,
    }

    impl Default for FakeStatusView {
        fn default() -> Self {
            Self {
                state: RefCell::new(State {
                    settings_hidden: true,
                    paste_hidden: true,
                    ..State::default()
                }),
            }
        }
    }

    impl FakeStatusView {
        pub fn new() -> Self {
            Self::default()
        }

        /// Set what the next `page_state` reads.
        pub fn set_page(&self, no_content_display: &str, settings_open: bool, paste_open: bool) {
            let mut state = self.state.borrow_mut();
            state.container_display = no_content_display.to_owned();
            state.settings_hidden = !settings_open;
            state.paste_hidden = !paste_open;
        }

        /// The page as the recorder writes it after a step.
        pub fn snapshot(&self) -> Value {
            let state = self.state.borrow();
            let inline = |item: &InlineBox| json!({"text": item.text, "class": item.class, "display": item.display});
            json!({
                "task": inline(&state.task),
                "no_content": inline(&state.no_content),
                "toast": state.pill.as_ref().map(|pill| json!({
                    "text": pill.text, "opacity": pill.opacity, "transform": pill.transform,
                })),
            })
        }
    }

    impl StatusView for FakeStatusView {
        fn page_state(&self) -> PageState {
            let state = self.state.borrow();
            PageState::read(
                &state.container_display,
                &[state.settings_hidden, state.paste_hidden],
            )
        }

        fn show_inline(&self, slot: Slot, message: &str, kind: StatusKind) {
            let mut state = self.state.borrow_mut();
            let item = match slot {
                Slot::Task => &mut state.task,
                Slot::NoContent => &mut state.no_content,
            };
            item.text = message.to_owned();
            item.class = format!("status-message status-{}", kind.as_str());
            item.display = "block".to_owned();
        }

        fn hide_inline(&self, slot: Slot) {
            let mut state = self.state.borrow_mut();
            let item = match slot {
                Slot::Task => &mut state.task,
                Slot::NoContent => &mut state.no_content,
            };
            item.display = "none".to_owned();
        }

        fn toast_text(&self, message: &str) {
            let mut state = self.state.borrow_mut();
            let pill = state.pill.get_or_insert_with(|| Pill {
                text: String::new(),
                opacity: "0".to_owned(),
                transform: TOAST_HIDDEN_TRANSFORM.to_owned(),
            });
            pill.text = message.to_owned();
        }

        fn toast_shown(&self, shown: bool) {
            let mut state = self.state.borrow_mut();
            if let Some(pill) = state.pill.as_mut() {
                let (transform, opacity) = if shown {
                    (TOAST_SHOWN_TRANSFORM, "1")
                } else {
                    (TOAST_HIDDEN_TRANSFORM, "0")
                };
                pill.transform = transform.to_owned();
                pill.opacity = opacity.to_owned();
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use aiia_ui_web::timers::ManualScheduler;

    use super::doubles::FakeStatusView;
    use super::*;

    fn line() -> (StatusLine, Rc<FakeStatusView>, ManualScheduler) {
        let view = Rc::new(FakeStatusView::new());
        let scheduler = ManualScheduler::new();
        let line = StatusLine::new(view.clone(), Rc::new(scheduler.clone()));
        (line, view, scheduler)
    }

    fn toast_of(view: &FakeStatusView) -> serde_json::Value {
        view.snapshot()["toast"].clone()
    }

    #[test]
    fn a_success_on_the_task_page_is_a_toast_that_slides_in_and_out() {
        let (line, view, scheduler) = line();
        line.show("Saved", StatusKind::Success);
        assert_eq!(toast_of(&view)["text"], "Saved");
        assert_eq!(toast_of(&view)["opacity"], "0");
        scheduler.advance(16);
        assert_eq!(toast_of(&view)["opacity"], "1");
        assert_eq!(toast_of(&view)["transform"], TOAST_SHOWN_TRANSFORM);
        scheduler.advance(1783);
        assert_eq!(toast_of(&view)["opacity"], "1", "1799 ms: still there");
        scheduler.advance(1);
        assert_eq!(toast_of(&view)["opacity"], "0");
        assert_eq!(toast_of(&view)["transform"], TOAST_HIDDEN_TRANSFORM);
    }

    #[test]
    fn a_direct_toast_shows_the_pill_on_the_waiting_page_for_the_time_asked() {
        let (line, view, scheduler) = line();
        view.set_page("flex", false, false);
        Status::toast(&line, "Config changed", 4000);
        assert_eq!(toast_of(&view)["text"], "Config changed");
        scheduler.advance(16);
        assert_eq!(toast_of(&view)["opacity"], "1");
        scheduler.advance(3983);
        assert_eq!(toast_of(&view)["opacity"], "1", "3999 ms: still there");
        scheduler.advance(1);
        assert_eq!(toast_of(&view)["opacity"], "0");
        assert_eq!(
            view.snapshot()["no_content"]["display"],
            "",
            "no inline message: the rule of `show` is not asked"
        );
    }

    #[test]
    fn an_error_over_a_dialog_stays_6000_ms() {
        let (line, view, scheduler) = line();
        view.set_page("none", true, false);
        line.show("Failed", StatusKind::Error);
        scheduler.advance(5999);
        assert_eq!(toast_of(&view)["opacity"], "1");
        scheduler.advance(1);
        assert_eq!(toast_of(&view)["opacity"], "0");
    }

    #[test]
    fn a_second_toast_replaces_the_text_and_restarts_the_time() {
        let (line, view, scheduler) = line();
        line.show("one", StatusKind::Success);
        scheduler.advance(1000);
        line.show("two", StatusKind::Warning);
        assert_eq!(toast_of(&view)["text"], "two");
        scheduler.advance(1799);
        assert_eq!(
            toast_of(&view)["opacity"],
            "1",
            "the first hide was cancelled"
        );
        scheduler.advance(1);
        assert_eq!(toast_of(&view)["opacity"], "0");
        assert_eq!(scheduler.pending(), 0);
    }

    #[test]
    fn a_newer_message_before_the_frame_cancels_the_frame_of_the_older_one() {
        let (line, view, scheduler) = line();
        line.show("one", StatusKind::Success);
        scheduler.advance(10);
        line.show("two", StatusKind::Success);
        scheduler.advance(10);
        assert_eq!(
            toast_of(&view)["opacity"],
            "0",
            "the frame of `one` was due at 16 ms and is gone"
        );
        scheduler.advance(6);
        assert_eq!(toast_of(&view)["opacity"], "1", "the frame of `two`, 26 ms");
        assert_eq!(toast_of(&view)["text"], "two");
    }

    /// A scheduler whose animation frames wait for a long time, as they do in a tab that is not
    /// on screen. Timeouts run as usual.
    struct SlowFrames(ManualScheduler);

    impl Scheduler for SlowFrames {
        fn after(&self, ms: u32, task: Box<dyn FnOnce()>) -> TimerToken {
            self.0.after(ms, task)
        }

        fn every(&self, ms: u32, task: Box<dyn FnMut()>) -> TimerToken {
            self.0.every(ms, task)
        }

        fn next_frame(&self, task: Box<dyn FnOnce()>) -> TimerToken {
            self.0.after(100_000, task)
        }
    }

    #[test]
    fn a_frame_that_waits_when_the_toast_hides_never_shows_the_pill() {
        let view = Rc::new(FakeStatusView::new());
        let scheduler = ManualScheduler::new();
        let line = StatusLine::new(view.clone(), Rc::new(SlowFrames(scheduler.clone())));
        line.show("Saved", StatusKind::Success);
        scheduler.advance(1800);
        assert_eq!(toast_of(&view)["opacity"], "0");
        assert_eq!(
            scheduler.pending(),
            0,
            "the waiting frame went with the hide"
        );
        scheduler.advance(200_000);
        assert_eq!(toast_of(&view)["opacity"], "0");
        assert_eq!(toast_of(&view)["transform"], TOAST_HIDDEN_TRANSFORM);
    }

    #[test]
    fn a_newer_message_keeps_one_frame_and_one_hide_whatever_the_frames_do() {
        let view = Rc::new(FakeStatusView::new());
        let scheduler = ManualScheduler::new();
        let line = StatusLine::new(view.clone(), Rc::new(SlowFrames(scheduler.clone())));
        line.show("one", StatusKind::Success);
        line.show("two", StatusKind::Success);
        assert_eq!(scheduler.pending(), 2, "one frame and one hide");
    }

    #[test]
    fn an_inline_message_is_replaced_by_a_newer_one_and_hides_3_s_after_the_newer() {
        let (line, view, scheduler) = line();
        view.set_page("flex", false, false);
        line.show("first", StatusKind::Success);
        scheduler.advance(2000);
        line.show("second", StatusKind::Success);
        scheduler.advance(2999);
        assert_eq!(view.snapshot()["no_content"]["display"], "block");
        scheduler.advance(1);
        assert_eq!(view.snapshot()["no_content"]["display"], "none");
        assert_eq!(view.snapshot()["no_content"]["text"], "second");
    }

    #[test]
    fn info_on_the_waiting_page_stays_until_something_replaces_it() {
        let (line, view, scheduler) = line();
        view.set_page("flex", false, false);
        line.show("note", StatusKind::Info);
        assert_eq!(scheduler.pending(), 0, "no dismiss timer for info");
        scheduler.advance(60_000);
        assert_eq!(view.snapshot()["no_content"]["display"], "block");
        assert_eq!(
            view.snapshot()["no_content"]["class"],
            "status-message status-info"
        );
    }

    #[test]
    fn info_on_the_task_page_shows_nowhere() {
        let (line, view, scheduler) = line();
        line.show("note", StatusKind::Info);
        assert_eq!(scheduler.pending(), 0);
        assert!(toast_of(&view).is_null());
        assert_eq!(view.snapshot()["task"]["text"], "");
    }

    #[test]
    fn hide_inline_hides_the_task_box_and_leaves_the_waiting_box() {
        let (line, view, scheduler) = line();
        line.show("bad", StatusKind::Error);
        assert_eq!(view.snapshot()["task"]["display"], "block");
        line.hide_inline();
        assert_eq!(view.snapshot()["task"]["display"], "none");
        assert_eq!(scheduler.pending(), 0, "its timer was stopped");

        view.set_page("flex", false, false);
        line.show("waiting", StatusKind::Error);
        line.hide_inline();
        assert_eq!(view.snapshot()["no_content"]["display"], "block");
        assert_eq!(scheduler.pending(), 1);
    }

    #[test]
    fn dropping_the_line_cancels_every_timer() {
        let (line, view, scheduler) = line();
        line.show("a", StatusKind::Success);
        view.set_page("flex", false, false);
        line.show("b", StatusKind::Warning);
        assert_eq!(scheduler.pending(), 3, "frame, hide and one dismiss");
        drop(line);
        assert_eq!(scheduler.pending(), 0);
        scheduler.advance(60_000);
        assert_eq!(view.snapshot()["no_content"]["display"], "block");
    }

    #[test]
    fn the_style_table_has_the_hidden_pose_first_and_no_duplicates() {
        let names: Vec<&str> = TOAST_STYLE.iter().map(|(name, _)| *name).collect();
        let mut sorted = names.clone();
        sorted.sort_unstable();
        sorted.dedup();
        assert_eq!(sorted.len(), names.len());
        assert!(TOAST_STYLE.contains(&("transform", TOAST_HIDDEN_TRANSFORM)));
        assert!(TOAST_STYLE.contains(&("opacity", "0")));
    }
}

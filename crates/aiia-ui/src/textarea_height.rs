//! The height memory of the answer box on the page (F-016).
//!
//! The rules are in [`aiia_ui_core::textarea_height`], which replays a recording of
//! `feedback_textarea_height.js`. This file is the browser side: [`WebHeightPage`] reads and
//! writes the box and the storage, [`Settle`] is the debounce of the old handler, and [`init`]
//! binds the size observer. Where the browser has no size observer, the box listens for
//! `mouseup` and `touchend`, as the old file does.
//!
//! The old file keeps a generation of its own when the timer and the binding are replaced. Here
//! a guard cancels the timer when it drops, so no counter is needed.

use std::cell::RefCell;
use std::rc::Rc;

use aiia_ui_core::textarea_height::{DEBOUNCE_MS, HeightBinding, HeightPage};
use aiia_ui_web::clock::Clock;
use aiia_ui_web::dom;
use aiia_ui_web::resize_watch::ResizeWatch;
use aiia_ui_web::storage::Store;
use aiia_ui_web::timers::{Scheduler, TimerToken};
use wasm_bindgen::JsValue;
use web_sys::{Event, EventTarget, HtmlTextAreaElement, console};

use crate::app_ctx::AppCtx;
use crate::listen;

/// The answer box and the services under it.
pub struct WebHeightPage {
    textarea: HtmlTextAreaElement,
    local: Rc<dyn Store>,
    clock: Rc<dyn Clock>,
}

impl WebHeightPage {
    pub fn new(ctx: &AppCtx) -> Self {
        Self {
            textarea: ctx.els().feedback_text.clone(),
            local: ctx.local(),
            clock: ctx.clock(),
        }
    }
}

impl HeightPage for WebHeightPage {
    fn inline_height(&self) -> String {
        self.textarea
            .style()
            .get_property_value("height")
            .unwrap_or_default()
    }

    fn set_inline_height(&self, text: &str) {
        dom::set_style(&self.textarea, "height", text);
    }

    fn offset_height(&self) -> f64 {
        f64::from(self.textarea.offset_height())
    }

    fn stored(&self, key: &str) -> Option<String> {
        self.local.get(key)
    }

    fn store(&self, key: &str, value: &str) -> bool {
        self.local.set(key, value)
    }

    fn now_ms(&self) -> f64 {
        self.clock.now_ms()
    }
}

/// The debounce of the old handler. Every report of a size change restarts a timer of
/// [`DEBOUNCE_MS`]. When the timer runs out, the binding looks at the box.
pub struct Settle<P: HeightPage> {
    binding: Rc<HeightBinding<P>>,
    scheduler: Rc<dyn Scheduler>,
    /// The timer that is waiting. A new report replaces it, which cancels the old one. A timer
    /// that has run stays here until the next report, and a drop of a spent timer does nothing.
    pending: RefCell<Option<TimerToken>>,
}

impl<P: HeightPage + 'static> Settle<P> {
    pub fn new(binding: Rc<HeightBinding<P>>, scheduler: Rc<dyn Scheduler>) -> Rc<Self> {
        Rc::new(Self {
            binding,
            scheduler,
            pending: RefCell::new(None),
        })
    }

    /// The box may have changed its size.
    pub fn report(&self) {
        let binding = self.binding.clone();
        let token = self
            .scheduler
            .after(DEBOUNCE_MS, Box::new(move || binding.on_settled()));
        *self.pending.borrow_mut() = Some(token);
    }
}

/// `init()` of the old file, run once at the start of the page.
pub fn init(ctx: &AppCtx) {
    let textarea = ctx.els().feedback_text.clone();
    let binding = Rc::new(HeightBinding::new(WebHeightPage::new(ctx)));
    let settle = Settle::new(binding, ctx.scheduler());
    let what = "the answer box height";

    if ResizeWatch::is_supported() {
        let settle = settle.clone();
        match ResizeWatch::observe(&textarea, move || settle.report()) {
            Ok(watch) => ctx.keep(watch),
            Err(error) => console::warn_1(&JsValue::from_str(&format!(
                "{what} does not watch its size: {error}"
            ))),
        }
    } else {
        let target: EventTarget = textarea.into();
        for kind in ["mouseup", "touchend"] {
            let settle = settle.clone();
            listen::keep(ctx, what, &target, kind, move |_: Event| settle.report());
        }
    }
    // The pending timer is cancelled when the context drops this guard.
    ctx.keep(settle);
}

#[cfg(test)]
mod tests {
    use std::cell::{Cell, RefCell};
    use std::collections::HashMap;

    use aiia_ui_core::textarea_height::STORAGE_KEY;
    use aiia_ui_web::timers::ManualScheduler;

    use super::*;

    /// A box that a test moves by hand, and a store that counts its writes.
    #[derive(Default)]
    struct Model {
        inline: RefCell<String>,
        height: Cell<f64>,
        store: RefCell<HashMap<String, String>>,
        writes: Cell<u32>,
    }

    /// The page of the binding: the model, shared with the test.
    struct Page(Rc<Model>);

    impl HeightPage for Page {
        fn inline_height(&self) -> String {
            self.0.inline.borrow().clone()
        }
        fn set_inline_height(&self, text: &str) {
            *self.0.inline.borrow_mut() = text.to_owned();
        }
        fn offset_height(&self) -> f64 {
            self.0.height.get()
        }
        fn stored(&self, key: &str) -> Option<String> {
            self.0.store.borrow().get(key).cloned()
        }
        fn store(&self, key: &str, value: &str) -> bool {
            self.0.writes.set(self.0.writes.get() + 1);
            self.0
                .store
                .borrow_mut()
                .insert(key.to_owned(), value.to_owned());
            true
        }
        fn now_ms(&self) -> f64 {
            1_700_000_000_000.0
        }
    }

    fn settle_over(model: &Rc<Model>) -> (Rc<Settle<Page>>, ManualScheduler) {
        let scheduler = ManualScheduler::new();
        let binding = Rc::new(HeightBinding::new(Page(model.clone())));
        let settle = Settle::new(binding, Rc::new(scheduler.clone()));
        (settle, scheduler)
    }

    #[test]
    fn reports_inside_the_delay_make_one_look_at_the_end() {
        let model = Rc::new(Model::default());
        let (settle, scheduler) = settle_over(&model);
        *model.inline.borrow_mut() = "300px".to_owned();
        model.height.set(300.0);
        settle.report();
        scheduler.advance(100);
        settle.report();
        scheduler.advance(100);
        assert_eq!(
            model.writes.get(),
            0,
            "the second report restarted the wait"
        );
        scheduler.advance(50);
        assert_eq!(model.writes.get(), 1);
        assert!(model.store.borrow()[STORAGE_KEY].contains("\"height_px\":300"));
    }

    #[test]
    fn a_size_that_the_box_took_by_itself_is_not_saved() {
        let model = Rc::new(Model::default());
        let (settle, scheduler) = settle_over(&model);
        model.height.set(240.0);
        settle.report();
        scheduler.advance(150);
        assert_eq!(model.writes.get(), 0);
    }

    #[test]
    fn dropping_the_debounce_cancels_the_wait() {
        let model = Rc::new(Model::default());
        let (settle, scheduler) = settle_over(&model);
        *model.inline.borrow_mut() = "310px".to_owned();
        model.height.set(310.0);
        settle.report();
        drop(settle);
        scheduler.advance(500);
        assert_eq!(model.writes.get(), 0);
    }

    #[test]
    fn a_stored_height_is_applied_at_the_start_and_not_saved_back() {
        let model = Rc::new(Model::default());
        model.store.borrow_mut().insert(
            STORAGE_KEY.to_owned(),
            r#"{"schema_version":1,"height_px":420,"saved_at":1}"#.to_owned(),
        );
        let (settle, scheduler) = settle_over(&model);
        assert_eq!(*model.inline.borrow(), "420px");
        model.height.set(420.0);
        settle.report();
        scheduler.advance(150);
        assert_eq!(model.writes.get(), 0);
    }
}

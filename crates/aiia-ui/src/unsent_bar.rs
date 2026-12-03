//! The bar above the answer box that offers back what was typed for a task that closed.
//!
//! A task can close while somebody is typing for it: it times out, another window answers it, the
//! server restarts. The page keeps the text and shows a preview with two buttons. "Restore" puts
//! the text behind whatever the box holds now. "Dismiss" forgets it. The rules that pick the text
//! and write the preview are in `aiia_ui_core::unsent`. This module reads the page for them.

use std::rc::Rc;

use aiia_ui_core::unsent::{self, Closed};
use aiia_ui_web::els::Els;
use leptos::prelude::*;

use crate::app_ctx::AppCtx;
use crate::composer_port::ComposerView;
use crate::state::{TaskId, Unsent};

/// The bar itself. [`WebUnsentView`] is the page and [`doubles::FakeUnsentView`] is for tests.
pub trait UnsentView {
    /// `renderUnsentTextBar`: show this preview, or hide the bar when there is nothing to offer.
    fn render(&self, preview: Option<&str>);
}

pub struct WebUnsentView {
    els: Rc<Els>,
}

impl WebUnsentView {
    pub fn new(els: Rc<Els>) -> Self {
        Self { els }
    }
}

impl UnsentView for WebUnsentView {
    fn render(&self, preview: Option<&str>) {
        aiia_ui_web::dom::set_text(&self.els.unsent_text_preview, preview.unwrap_or(""));
        self.els.unsent_text_bar.set_hidden(preview.is_none());
    }
}

/// What the bar offers and what its buttons do. The text lives in `ctx.unsent`.
pub struct UnsentBar {
    ctx: AppCtx,
    bar: Rc<dyn UnsentView>,
    field: Rc<dyn ComposerView>,
}

impl UnsentBar {
    pub fn new(ctx: &AppCtx, bar: Rc<dyn UnsentView>, field: Rc<dyn ComposerView>) -> Self {
        Self {
            ctx: *ctx,
            bar,
            field,
        }
    }

    /// `rememberUnsentText`: look at the tasks that closed and offer the text of one of them. The
    /// bar keeps what it offered before when none of them has a text.
    pub fn remember(&self, removed: &[TaskId], completed: &[TaskId]) {
        let ids = |list: &[TaskId]| {
            list.iter()
                .map(|id| id.as_str().to_owned())
                .collect::<Vec<_>>()
        };
        let (removed, completed) = (ids(removed), ids(completed));
        let active = self.ctx.active.get_untracked();
        let box_text = self.field.text();
        let parked = |id: &str| {
            self.ctx.per_task.with_value(|records| {
                records
                    .get(&TaskId::from(id))
                    .and_then(|local| local.text.clone())
            })
        };
        let closed = Closed {
            removed: &removed,
            completed: &completed,
            active: active.as_ref().map(TaskId::as_str),
            box_text: Some(&box_text),
            parked: &parked,
        };
        if let Some(text) = unsent::pick(&closed) {
            self.ctx.unsent.set(Some(Unsent { text }));
            self.render();
        }
    }

    /// `restoreUnsentText`: the offered text goes behind what the box holds. The box then has the
    /// focus, the caret at the end, and sees an `input` event, so the autosave and the draft run.
    pub fn restore(&self) {
        let Some(offered) = self.ctx.unsent.get_untracked() else {
            return;
        };
        let merged = unsent::restored(&self.field.text(), &offered.text);
        self.field.set_text(&merged);
        self.ctx.unsent.set(None);
        self.render();
        self.field.focus();
        self.field.caret_to_end();
        self.field.fire_input();
    }

    /// `dismissUnsentText`.
    pub fn dismiss(&self) {
        self.ctx.unsent.set(None);
        self.render();
        self.field.focus();
    }

    fn render(&self) {
        match self.ctx.unsent.get_untracked() {
            Some(offered) => self.bar.render(Some(&unsent::preview(&offered.text))),
            None => self.bar.render(None),
        }
    }
}

pub mod doubles {
    use std::cell::RefCell;

    use super::*;

    /// The bar as data: what it shows now, and how often it was drawn.
    #[derive(Default)]
    pub struct FakeUnsentView {
        pub preview: RefCell<Option<String>>,
        pub renders: std::cell::Cell<u32>,
    }

    impl UnsentView for FakeUnsentView {
        fn render(&self, preview: Option<&str>) {
            *self.preview.borrow_mut() = preview.map(str::to_owned);
            self.renders.set(self.renders.get() + 1);
        }
    }
}

#[cfg(test)]
mod tests {
    use leptos::reactive::owner::Owner;

    use super::doubles::FakeUnsentView;
    use super::*;
    use crate::composer_port::doubles::FakeComposerView;

    struct Rig {
        ctx: AppCtx,
        bar: Rc<FakeUnsentView>,
        field: Rc<FakeComposerView>,
        unsent: UnsentBar,
    }

    fn with_rig(work: impl FnOnce(Rig)) {
        let owner = Owner::new();
        owner.with(|| {
            let (ctx, _) = AppCtx::for_tests();
            let bar = Rc::new(FakeUnsentView::default());
            let field = Rc::new(FakeComposerView::default());
            let unsent = UnsentBar::new(&ctx, bar.clone(), field.clone());
            work(Rig {
                ctx,
                bar,
                field,
                unsent,
            });
        });
        owner.cleanup();
    }

    fn park(ctx: &AppCtx, id: &str, text: &str) {
        ctx.with_task_local(&TaskId::from(id), |local| {
            local.text = Some(text.to_owned())
        });
    }

    fn ids(list: &[&str]) -> Vec<TaskId> {
        list.iter().map(|id| TaskId::from(*id)).collect()
    }

    #[test]
    fn a_closed_task_in_the_background_offers_its_parked_text() {
        with_rig(|rig| {
            park(&rig.ctx, "a", "  half   an\nanswer ");
            rig.unsent.remember(&ids(&["a"]), &[]);
            assert_eq!(rig.bar.preview.borrow().as_deref(), Some("half an answer"));
            assert_eq!(
                rig.ctx.unsent.get_untracked().map(|u| u.text).as_deref(),
                Some("  half   an\nanswer ")
            );
        });
    }

    #[test]
    fn the_box_speaks_for_the_task_on_screen_and_wins_over_a_text_of_a_task_before_it() {
        with_rig(|rig| {
            park(&rig.ctx, "gone", "from the background");
            park(&rig.ctx, "shown", "stale parked text");
            rig.ctx.active.set(Some(TaskId::from("shown")));
            rig.field.set_text("typed right now");
            rig.unsent.remember(&ids(&["gone", "shown"]), &[]);
            assert_eq!(rig.bar.preview.borrow().as_deref(), Some("typed right now"));
        });
    }

    #[test]
    fn nothing_but_white_space_leaves_the_bar_as_it_was() {
        with_rig(|rig| {
            park(&rig.ctx, "a", "first");
            rig.unsent.remember(&ids(&["a"]), &[]);
            park(&rig.ctx, "b", " \n\t ");
            rig.unsent.remember(&[], &ids(&["b"]));
            assert_eq!(rig.bar.preview.borrow().as_deref(), Some("first"));
            assert_eq!(
                rig.bar.renders.get(),
                1,
                "a pass with nothing found draws nothing"
            );
        });
    }

    #[test]
    fn restore_puts_the_offer_behind_the_box_and_hands_the_box_back() {
        with_rig(|rig| {
            park(&rig.ctx, "a", "offered");
            rig.unsent.remember(&ids(&["a"]), &[]);
            rig.field.set_text("typed since  \n");
            rig.unsent.restore();
            assert_eq!(rig.field.text(), "typed since\n\noffered");
            assert_eq!(*rig.bar.preview.borrow(), None);
            assert_eq!(rig.ctx.unsent.get_untracked(), None);
            assert_eq!(rig.field.focused.get(), 1);
            assert_eq!(rig.field.caret.get(), Some("typed since\n\noffered".len()));
            assert_eq!(rig.field.inputs_fired.get(), 1);
        });
    }

    #[test]
    fn restore_into_an_empty_box_takes_the_text_alone_and_with_nothing_offered_does_nothing() {
        with_rig(|rig| {
            rig.unsent.restore();
            assert_eq!(rig.field.inputs_fired.get(), 0);
            park(&rig.ctx, "a", "offered");
            rig.unsent.remember(&ids(&["a"]), &[]);
            rig.field.set_text("   ");
            rig.unsent.restore();
            assert_eq!(rig.field.text(), "offered");
        });
    }

    #[test]
    fn dismiss_forgets_the_offer_and_focuses_the_box() {
        with_rig(|rig| {
            park(&rig.ctx, "a", "offered");
            rig.unsent.remember(&ids(&["a"]), &[]);
            rig.unsent.dismiss();
            assert_eq!(*rig.bar.preview.borrow(), None);
            assert_eq!(rig.ctx.unsent.get_untracked(), None);
            assert_eq!(rig.field.focused.get(), 1);
            assert_eq!(rig.field.text(), "", "the box keeps what it held");
        });
    }
}

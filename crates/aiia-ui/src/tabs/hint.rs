//! The hint that new tasks arrived: `showNewTaskNotification` and `showNewTaskVisualHint` of
//! `multi_task.js:3843-3955`.
//!
//! The notification manager of the page decides when the in-page hint shows, and asks for it by
//! [`NewTaskHint::visual`]. A hint is a card at the top right that stays 3 s. A second hint takes
//! the place of the first, and the timer of the first goes with it.

use std::cell::{Cell, RefCell};
use std::rc::Rc;

use aiia_ui_core::task_diff::hint_label;
use aiia_ui_web::dom::{self, TrustedHtml};
use serde_json::Value;
use web_sys::{Element, HtmlElement, Node};

use crate::app_ctx::AppCtx;
use crate::one_shots::{OneShots, Shot};
use crate::seams::{Args, NewTaskHint, NotifyEvent};
use crate::state::TaskId;

/// How long the card stays.
const HINT_MS: u32 = 3000;
const HINT_ID: &str = "new-task-hint";
const HINT_KEY: &str = "page.noContent.newTasks";

/// A hand-written icon without any data from the page, so it may be set as markup.
const ICON: &str = include_str!("new_task_icon.svg");

struct Look {
    background: &'static str,
    color: &'static str,
    border: &'static str,
    shadow: &'static str,
}

const LIGHT: Look = Look {
    background: "linear-gradient(135deg, #faf9f5 0%, #f2f1ec 100%)",
    color: "#131314",
    border: "1px solid rgba(217, 119, 87, 0.4)",
    shadow: "0 8px 24px rgba(0, 0, 0, 0.12), 0 0 0 1px rgba(217, 119, 87, 0.15)",
};

const DARK: Look = Look {
    background: "rgba(45, 45, 60, 0.95)",
    color: "rgba(245, 245, 247, 0.95)",
    border: "1px solid rgba(255, 255, 255, 0.08)",
    shadow: "0 8px 24px rgba(0, 0, 0, 0.35)",
};

pub trait HintView {
    /// Show the card with this text, in place of the card that shows.
    fn show(&self, label: &str);
    /// Take the card away.
    fn remove(&self);
}

/// The card in the page.
#[derive(Default)]
pub struct WebHintView {
    current: RefCell<Option<HtmlElement>>,
}

impl WebHintView {
    pub fn new() -> Self {
        Self::default()
    }

    fn take_out(card: &Element) {
        if let Some(parent) = card.parent_node() {
            let node: &Node = card;
            if let Err(error) = parent.remove_child(node) {
                web_sys::console::warn_2(&"the hint did not leave".into(), &error);
            }
        }
    }

    fn build(label: &str, light: bool) -> Option<HtmlElement> {
        let look = if light { &LIGHT } else { &DARK };
        let card = dom::create_html("div").ok()?;
        card.set_id(HINT_ID);
        dom::set_attr(&card, "role", "status");
        dom::set_attr(&card, "aria-atomic", "true");
        card.style().set_css_text(&format!(
            "position: fixed; top: 20px; right: 20px; display: flex; align-items: center; \
             background: {}; color: {}; padding: 14px 20px; border-radius: 12px; border: {}; \
             box-shadow: {}; font-size: 14px; font-weight: 500; letter-spacing: 0.02em; \
             z-index: 10000; animation: slideInRight 0.3s cubic-bezier(0.34, 1.56, 0.64, 1), \
             fadeOutUp 0.3s ease-in 2.7s forwards; pointer-events: none;",
            look.background, look.color, look.border, look.shadow
        ));
        let icon = dom::create_html("span").ok()?;
        dom::set_attr(&icon, "aria-hidden", "true");
        dom::set_html(&icon, &TrustedHtml::new(ICON.trim_end()));
        card.append_child(&icon).ok()?;
        let text = dom::create_html("span").ok()?;
        dom::set_text(&text, label);
        card.append_child(&text).ok()?;
        Some(card)
    }
}

impl HintView for WebHintView {
    fn show(&self, label: &str) {
        if let Some(old) = dom::by_id::<Element>(HINT_ID) {
            Self::take_out(&old);
        }
        let light = dom::document_element()
            .and_then(|root| dom::attr(&root, "data-theme"))
            .as_deref()
            == Some("light");
        let (Some(body), Some(card)) = (dom::body(), Self::build(label, light)) else {
            return;
        };
        if let Err(error) = body.append_child(&card) {
            web_sys::console::warn_2(&"the hint was not added".into(), &error);
            return;
        }
        *self.current.borrow_mut() = Some(card);
    }

    fn remove(&self) {
        if let Some(card) = self.current.borrow_mut().take() {
            Self::take_out(&card);
        }
    }
}

/// The `NewTaskHint` of the page.
pub struct WebNewTaskHint {
    ctx: AppCtx,
    view: Rc<dyn HintView>,
    shots: OneShots,
    removal: Cell<Option<Shot>>,
}

impl WebNewTaskHint {
    pub fn new(ctx: &AppCtx, view: Rc<dyn HintView>) -> Self {
        Self {
            ctx: *ctx,
            view,
            shots: OneShots::new(ctx),
            removal: Cell::new(None),
        }
    }
}

impl NewTaskHint for WebNewTaskHint {
    /// `showNewTaskNotification`. The notification manager exists on every page, so the in-page
    /// hint of the old code, which stood in when it was missing, has no case here.
    fn show(&self, count: usize, ids: &[TaskId], summary: &str) {
        self.ctx.seams().notifier.dispatch(&NotifyEvent::NewTasks {
            count: count as f64,
            task_ids: ids.to_vec(),
            summary: summary.to_owned(),
        });
    }

    fn visual(&self, count: usize) -> bool {
        if let Some(shot) = self.removal.take() {
            self.shots.cancel(shot);
        }
        let mut args = Args::new();
        args.insert("count".to_owned(), Value::from(count));
        let translated = self.ctx.seams().translate.t(HINT_KEY, Some(&args));
        let label = hint_label(&translated, u32::try_from(count).unwrap_or(u32::MAX));
        self.view.show(&label);
        let view = Rc::clone(&self.view);
        self.removal
            .set(Some(self.shots.after(HINT_MS, move || view.remove())));
        true
    }
}

pub mod doubles {
    use super::*;

    /// A card that is a list of what was shown, and whether it is up.
    #[derive(Default)]
    pub struct FakeHintView {
        pub shown: RefCell<Vec<String>>,
        pub up: Cell<bool>,
    }

    impl HintView for FakeHintView {
        fn show(&self, label: &str) {
            self.shown.borrow_mut().push(label.to_owned());
            self.up.set(true);
        }

        fn remove(&self) {
            self.up.set(false);
        }
    }
}

#[cfg(test)]
mod tests {
    use leptos::reactive::owner::Owner;

    use super::doubles::FakeHintView;
    use super::*;
    use crate::seams::doubles::{EchoTranslate, RecordingNotifier};

    fn with_hint(
        work: impl FnOnce(AppCtx, crate::app_ctx::Handles, Rc<FakeHintView>, WebNewTaskHint),
    ) {
        let owner = Owner::new();
        owner.with(|| {
            let (ctx, handles) = AppCtx::for_tests();
            let view = Rc::new(FakeHintView::default());
            let hint = WebNewTaskHint::new(&ctx, view.clone());
            work(ctx, handles, view, hint);
        });
        owner.cleanup();
    }

    #[test]
    fn the_card_says_what_the_language_table_says_and_leaves_after_3_seconds() {
        with_hint(|ctx, handles, view, hint| {
            let translate = Rc::new(EchoTranslate::default());
            translate
                .texts
                .borrow_mut()
                .insert(HINT_KEY.to_owned(), "Received 2 new questions".to_owned());
            ctx.update_seams(|seams| seams.translate = translate.clone());
            assert!(hint.visual(2));
            assert_eq!(*view.shown.borrow(), ["Received 2 new questions"]);
            handles.advance(2999);
            assert!(view.up.get());
            handles.advance(1);
            assert!(!view.up.get());
        });
    }

    #[test]
    fn a_missing_text_gives_the_english_words_and_never_the_key() {
        with_hint(|_, _, view, hint| {
            hint.visual(1);
            hint.visual(3);
            assert_eq!(
                *view.shown.borrow(),
                ["Received 1 new question", "Received 3 new questions"]
            );
        });
    }

    #[test]
    fn a_second_card_replaces_the_first_and_the_timer_of_the_first_goes() {
        with_hint(|_, handles, view, hint| {
            hint.visual(1);
            handles.advance(2000);
            hint.visual(2);
            handles.advance(2000);
            assert!(
                view.up.get(),
                "the first timer would have removed the second card"
            );
            handles.advance(1000);
            assert!(!view.up.get());
        });
    }

    #[test]
    fn show_hands_the_tasks_to_the_notifier_and_draws_nothing() {
        with_hint(|ctx, _, view, hint| {
            let notifier = Rc::new(RecordingNotifier::default());
            ctx.update_seams(|seams| seams.notifier = notifier.clone());
            hint.show(2, &[TaskId::from("a"), TaskId::from("b")], "the first");
            assert_eq!(
                *notifier.events.borrow(),
                [NotifyEvent::NewTasks {
                    count: 2.0,
                    task_ids: vec![TaskId::from("a"), TaskId::from("b")],
                    summary: "the first".to_owned(),
                }]
            );
            assert!(view.shown.borrow().is_empty());
        });
    }
}

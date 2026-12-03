//! The composer: the one answer box, option list and picture strip that serve every task.
//!
//! The old page has a single set of inputs and shows the task that is on screen in them. The text,
//! the ticked options and the pictures of every other task wait in `ctx.per_task`.
//! [`set_active_task`] is the one place that changes the active task: it parks what the task that
//! leaves has in the inputs, makes the new task the active one and loads what the new task parked.
//! That is `setActiveTaskId`, `saveComposerState`, `clearComposerInputs` and
//! `restoreComposerInputs` of `multi_task.js:388-526`.
//!
//! [`WebComposer`] is the `ComposerPort` of the page. It also holds the two autosave handlers
//! that keep the text and the ticked options in the record of the task as the user works, and the
//! request for the focus that a submit leaves for the next task.

mod bind;
pub mod drafts;
mod view;

use std::cell::{Cell, RefCell};
use std::rc::Rc;

use aiia_ui_core::focus_request::{self, Step};
use aiia_ui_core::task_diff::is_open;
use leptos::prelude::*;

use crate::app_ctx::AppCtx;
use crate::seams::ComposerPort;
use crate::state::{ComposerSnapshot, ImageItem, TaskId};
use crate::unsent_bar::UnsentBar;

pub use bind::init;
pub use view::{ComposerView, OPTIONS_OWNER_ATTR, WebComposerView, doubles};

/// `setActiveTaskId`: make `next` the active task. Gives the id that became active.
///
/// The inputs of the task that leaves are parked when that task is still open. A task that closed
/// or left the list has nothing to come back to. The inputs are emptied when there was an active
/// task before, so that the text of one task never shows in another, and then the new task's
/// parked state is loaded. A call with the task that is already active does nothing.
pub fn set_active_task(ctx: &AppCtx, next: Option<TaskId>) -> Option<TaskId> {
    let previous = ctx.active.get_untracked();
    let next = next.filter(|id| !id.as_str().is_empty());
    let changed = next != previous;
    if changed && let Some(left) = previous.as_ref().filter(|id| is_task_open(ctx, id)) {
        park(ctx, left);
    }
    ctx.active.set(next.clone());
    if changed {
        load(ctx, next.as_ref(), previous.as_ref());
    }
    next
}

/// `findOpenTaskById`.
fn is_task_open(ctx: &AppCtx, id: &TaskId) -> bool {
    ctx.tasks.with_untracked(|tasks| {
        tasks
            .iter()
            .any(|task| task.task_id == id.as_str() && is_open(task))
    })
}

/// `saveComposerState`.
fn park(ctx: &AppCtx, task: &TaskId) {
    let snapshot = ctx.seams().composer.snapshot(task);
    ctx.with_task_local(task, |local| {
        if let Some(text) = snapshot.text {
            local.text = Some(text);
        }
        if let Some(options) = snapshot.options {
            local.options_state = Some(options);
        }
        local.images = snapshot.images;
    });
}

/// `loadComposerOf`. The handlers of `on_loaded` run last, even when nothing was restored.
fn load(ctx: &AppCtx, next: Option<&TaskId>, previous: Option<&TaskId>) {
    let composer = ctx.seams().composer;
    if previous.is_some() {
        composer.clear();
    }
    if let Some(id) = next {
        let (text, images) = ctx.per_task.with_value(|records| {
            records
                .get(id)
                .map(|local| (local.text.clone(), local.images.clone()))
                .unwrap_or_default()
        });
        composer.restore(text.as_deref(), &images);
    }
    composer.loaded();
}

pub struct WebComposer {
    ctx: AppCtx,
    view: Rc<dyn ComposerView>,
    unsent: Rc<UnsentBar>,
    /// `window.__aiiaFocusInputRequestAtMs`: when a request for the focus was made, or 0.
    focus_requested_at: Cell<f64>,
    loaded: RefCell<Vec<Rc<dyn Fn()>>>,
}

impl WebComposer {
    pub fn new(ctx: &AppCtx, view: Rc<dyn ComposerView>, unsent: Rc<UnsentBar>) -> Rc<Self> {
        Rc::new(Self {
            ctx: *ctx,
            view,
            unsent,
            focus_requested_at: Cell::new(0.0),
            loaded: RefCell::new(Vec::new()),
        })
    }

    /// `handleRealtimeTextareaAutosave`: a key went into the answer box. The time and the task go
    /// into the stamp that the typing extension reads, even when no task is active, and the live
    /// updates hear of the key through `Live::typed`. The text goes into the record of the
    /// active task.
    pub fn on_text_input(&self) {
        let now = self.ctx.clock().now_ms();
        let active = self.ctx.active.get_untracked();
        self.ctx.typing.update_value(|stamp| {
            stamp.last_typing_at_ms = now;
            stamp.last_typing_task = active.clone();
        });
        self.ctx.seams().live.typed();
        let Some(task) = active else {
            return;
        };
        let text = self.view.text();
        self.ctx
            .with_task_local(&task, |local| local.text = Some(text));
    }

    /// `handleRealtimeOptionsAutosave` for a change of a checkbox: all boxes go into the record
    /// of the task they were drawn for. That is not always the active task, because a switch
    /// makes the next task active before its details redraw the boxes.
    pub fn on_option_change(&self) {
        if self.ctx.active.get_untracked().is_none() {
            return;
        }
        let Some(owner) = self.view.options_owner().filter(|owner| !owner.is_empty()) else {
            return;
        };
        let states = self.view.option_states();
        self.ctx.with_task_local(&TaskId::new(owner), |local| {
            local.options_state = Some(states)
        });
    }
}

impl ComposerPort for WebComposer {
    fn snapshot(&self, task: &TaskId) -> ComposerSnapshot {
        let options = self
            .view
            .options_owner()
            .filter(|owner| owner == task.as_str())
            .map(|_| self.view.option_states());
        ComposerSnapshot {
            text: Some(self.view.text()),
            options,
            images: self.ctx.seams().images.current(),
        }
    }

    fn restore(&self, text: Option<&str>, images: &[ImageItem]) {
        if let Some(text) = text {
            self.view.set_text(text);
        }
        if !images.is_empty() {
            self.ctx.seams().images.replace(images);
        }
    }

    fn clear(&self) {
        self.view.set_text("");
        self.ctx.seams().images.clear();
    }

    fn focus(&self) {
        self.view.focus();
    }

    fn request_focus(&self) {
        self.focus_requested_at.set(self.ctx.clock().now_ms());
    }

    fn apply_pending_focus(&self) {
        let step = focus_request::apply(
            self.focus_requested_at.get(),
            self.ctx.clock().now_ms(),
            self.view.page_hidden(),
            self.view.box_field(),
        );
        match step {
            Step::Keep => {}
            Step::Forget => self.focus_requested_at.set(0.0),
            Step::Focus => {
                self.focus_requested_at.set(0.0);
                self.view.focus();
            }
        }
    }

    fn on_loaded(&self, handler: Box<dyn Fn()>) {
        self.loaded.borrow_mut().push(Rc::from(handler));
    }

    fn loaded(&self) {
        // The list is copied, so a handler may register another one.
        let handlers: Vec<Rc<dyn Fn()>> = self.loaded.borrow().clone();
        for handler in handlers {
            handler();
        }
    }

    fn remember_unsent(&self, removed: &[TaskId], completed: &[TaskId]) {
        self.unsent.remember(removed, completed);
    }
}

#[cfg(test)]
mod tests {
    use leptos::reactive::owner::Owner;

    use super::*;
    use crate::seams::doubles::RecordingLive;
    use crate::unsent_bar::doubles::FakeUnsentView;

    #[test]
    fn every_key_in_the_box_tells_the_live_updates_with_or_without_an_active_task() {
        let owner = Owner::new();
        owner.with(|| {
            let (ctx, _handles) = AppCtx::for_tests();
            let live = Rc::new(RecordingLive::default());
            ctx.update_seams(|seams| seams.live = live.clone());
            let view = Rc::new(view::doubles::FakeComposerView::default());
            let unsent = Rc::new(UnsentBar::new(
                &ctx,
                Rc::new(FakeUnsentView::default()),
                view.clone(),
            ));
            let composer = WebComposer::new(&ctx, view, unsent);

            composer.on_text_input();
            ctx.active.set(Some(TaskId::from("t-a")));
            composer.on_text_input();

            assert_eq!(live.calls.all(), ["typed", "typed"]);
        });
        owner.cleanup();
    }
}

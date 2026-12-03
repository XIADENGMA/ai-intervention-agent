//! What the board of the live updates asks of the tabs and the composer.
//!
//! The board decides when tasks have closed, when a link names a task and when the answer box
//! may take the focus. It tells the page through `BoardHooks`. [`TabHooks`] turns the three calls
//! that belong to this slice into calls of the `ComposerPort` and `Tabs` seams, which are looked
//! up when the call comes, so a test double or a later owner of a seam is found.

use crate::app_ctx::AppCtx;
use crate::seams::BoardHooks;
use crate::state::TaskId;

pub struct TabHooks {
    ctx: AppCtx,
}

impl TabHooks {
    pub fn new(ctx: &AppCtx) -> Self {
        Self { ctx: *ctx }
    }
}

impl BoardHooks for TabHooks {
    fn remember_unsent(&self, removed: &[TaskId], completed: &[TaskId]) {
        self.ctx
            .seams()
            .composer
            .remember_unsent(removed, completed);
    }

    fn apply_pending_focus(&self) {
        self.ctx.seams().composer.apply_pending_focus();
    }

    fn switch_task(&self, id: &TaskId) {
        self.ctx.seams().tabs.switch(id);
    }
}

#[cfg(test)]
mod tests {
    use std::rc::Rc;

    use leptos::reactive::owner::Owner;

    use super::*;
    use crate::seams::doubles::{FakeComposer, RecordingTabs};

    #[test]
    fn the_calls_of_the_board_reach_the_composer_and_the_tabs() {
        let owner = Owner::new();
        owner.with(|| {
            let (ctx, _handles) = AppCtx::for_tests();
            let composer = Rc::new(FakeComposer::default());
            let tabs = Rc::new(RecordingTabs::default());
            ctx.update_seams(|seams| {
                seams.composer = composer.clone();
                seams.tabs = tabs.clone();
            });
            ctx.seams().hooks.add(Rc::new(TabHooks::new(&ctx)));

            let closed = [TaskId::from("a")];
            let done = [TaskId::from("b"), TaskId::from("c")];
            ctx.seams()
                .hooks
                .each(|hooks| hooks.remember_unsent(&closed, &done));
            ctx.seams().hooks.each(|hooks| hooks.apply_pending_focus());
            ctx.seams()
                .hooks
                .each(|hooks| hooks.switch_task(&TaskId::from("d")));

            assert_eq!(
                composer.calls.all(),
                ["remember_unsent [a] [b,c]", "apply_pending_focus"]
            );
            assert_eq!(tabs.calls.all(), ["switch d"]);
        });
        owner.cleanup();
    }
}

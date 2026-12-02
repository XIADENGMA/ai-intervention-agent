//! What the tabs and the composer ask of the slices around them.
//!
//! A tab switch touches three things that other slices own: the lock that holds back reads of the
//! task list (live updates), the countdown of a task (countdown), and the prompt that is on screen
//! (details). [`Host`] names the calls, with the method names of `Live` in the live-update slice,
//! so the glue that connects them is a rename.
//!
//! [`Standalone`] answers from the state in the context. It makes the tabs and the composer
//! work when those slices are not there, which is how the tests of this slice run.

use std::rc::Rc;

use aiia_ui_core::task_diff::Countdown;
use leptos::prelude::*;

use crate::app_ctx::AppCtx;
use crate::composer_port::set_active_task;
use crate::state::{Task, TaskId};

pub trait Host {
    /// A key went into the answer box. The live updates hold back an automatic extension of the
    /// countdown while somebody types.
    fn typed(&self);
    /// `switchTask` began. The lock that holds back reads closes, and the task becomes the active
    /// one, which parks the composer of the old task and loads the one of the new task through
    /// `Tabs::set_active`. The caller must not do that again.
    fn switch_began(&self, id: &TaskId);
    /// The lock of the switch is over. A read that it held back is made now.
    fn switch_settled(&self);
    /// The server did not take the switch, so read the list to learn which task is active.
    fn read_after_failed_switch(&self);
    /// The countdown that the page keeps for a task, which the ring of its tab shows.
    fn countdown(&self, id: &TaskId) -> Option<Countdown>;
    /// Show the prompt and the placeholder of a task from the list, before its details come.
    /// The options stay as they are, because the details redraw them.
    fn show_cached(&self, task: &Task);
    /// Show the options that the page remembers for the active task, or none.
    fn show_remembered_options(&self);
}

/// A host that needs no other slice: it makes the active task through the composer and reads the
/// countdown from the record of the task. The lock, the held read and the two displays are the
/// work of slices that are not here, so it leaves them out.
pub struct Standalone {
    ctx: AppCtx,
}

impl Standalone {
    pub fn new(ctx: AppCtx) -> Self {
        Self { ctx }
    }
}

impl Host for Standalone {
    fn typed(&self) {}

    fn switch_began(&self, id: &TaskId) {
        set_active_task(&self.ctx, Some(id.clone()));
    }

    fn switch_settled(&self) {}

    fn read_after_failed_switch(&self) {}

    fn countdown(&self, id: &TaskId) -> Option<Countdown> {
        let record = self
            .ctx
            .per_task
            .with_value(|records| records.get(id).and_then(|local| local.countdown))?;
        Some(Countdown {
            remaining: record.remaining,
            timeout: record.timeout,
        })
    }

    fn show_cached(&self, _task: &Task) {}

    fn show_remembered_options(&self) {}
}

/// The host that the page starts with. The glue that joins the live-update slice replaces this
/// one line.
pub fn page_host(ctx: &AppCtx) -> Rc<dyn Host> {
    Rc::new(Standalone::new(*ctx))
}

/// A host for tests: it records what it was asked and answers from what a test set.
pub mod doubles {
    use std::cell::RefCell;
    use std::collections::HashMap;

    use super::*;
    use crate::seams::doubles::Calls;

    #[derive(Default)]
    pub struct RecordingHost {
        pub calls: Calls,
        pub countdowns: RefCell<HashMap<TaskId, Countdown>>,
        /// Whether `switch_began` makes the task active, as the live updates do.
        pub activates: std::cell::Cell<bool>,
        ctx: RefCell<Option<AppCtx>>,
    }

    impl RecordingHost {
        /// A host whose `switch_began` makes the task the active one.
        pub fn activating(ctx: &AppCtx) -> Self {
            let host = Self::default();
            host.activates.set(true);
            *host.ctx.borrow_mut() = Some(*ctx);
            host
        }
    }

    impl Host for RecordingHost {
        fn typed(&self) {
            self.calls.push("typed");
        }

        fn switch_began(&self, id: &TaskId) {
            self.calls.push(format!("switch_began {id}"));
            if self.activates.get() {
                let ctx = *self.ctx.borrow();
                if let Some(ctx) = ctx {
                    set_active_task(&ctx, Some(id.clone()));
                }
            }
        }

        fn switch_settled(&self) {
            self.calls.push("switch_settled");
        }

        fn read_after_failed_switch(&self) {
            self.calls.push("read_after_failed_switch");
        }

        fn countdown(&self, id: &TaskId) -> Option<Countdown> {
            self.countdowns.borrow().get(id).copied()
        }

        fn show_cached(&self, task: &Task) {
            self.calls.push(format!("show_cached {}", task.task_id));
        }

        fn show_remembered_options(&self) {
            self.calls.push("show_remembered_options");
        }
    }
}

//! Timers that nobody cancels: the old script starts a `setTimeout` and forgets the handle.
//!
//! A guard in this crate cancels its timer when it drops, and the foundation forbids dropping a
//! guard inside its own callback. A set of one-shots keeps each guard until the next call, and a
//! callback marks itself done only after its task has returned, so a guard is never dropped while
//! its own task runs. Dropping the set cancels what is still waiting.

use std::cell::{Cell, RefCell};
use std::rc::Rc;

use aiia_ui_web::timers::TimerToken;

use crate::app_ctx::AppCtx;

struct Pending {
    // Held for its drop, which cancels the timer.
    _token: TimerToken,
    done: Rc<Cell<bool>>,
}

pub struct OneShots {
    ctx: AppCtx,
    pending: RefCell<Vec<Pending>>,
}

impl OneShots {
    pub fn new(ctx: &AppCtx) -> Self {
        Self {
            ctx: *ctx,
            pending: RefCell::new(Vec::new()),
        }
    }

    /// Run `task` once, `ms` milliseconds from now.
    pub fn after(&self, ms: u32, task: impl FnOnce() + 'static) {
        let done = Rc::new(Cell::new(false));
        let mark = Rc::clone(&done);
        let token = self.ctx.scheduler().after(
            ms,
            Box::new(move || {
                task();
                mark.set(true);
            }),
        );
        let mut pending = self.pending.borrow_mut();
        pending.retain(|entry| !entry.done.get());
        pending.push(Pending {
            _token: token,
            done,
        });
    }

    /// How many timers wait or have fired and not yet been swept.
    pub fn len(&self) -> usize {
        self.pending.borrow().len()
    }

    pub fn is_empty(&self) -> bool {
        self.pending.borrow().is_empty()
    }
}

#[cfg(test)]
mod tests {
    use leptos::reactive::owner::Owner;

    use super::*;

    #[test]
    fn a_task_runs_once_at_its_time_and_a_fired_guard_is_swept_by_the_next_call() {
        let owner = Owner::new();
        owner.with(|| {
            let (ctx, handles) = AppCtx::for_tests();
            let shots = OneShots::new(&ctx);
            let ran = Rc::new(Cell::new(0));
            let counter = Rc::clone(&ran);
            shots.after(300, move || counter.set(counter.get() + 1));
            handles.advance(299);
            assert_eq!(ran.get(), 0);
            handles.advance(1);
            assert_eq!(ran.get(), 1);
            handles.advance(10_000);
            assert_eq!(ran.get(), 1);
            assert_eq!(shots.len(), 1);
            shots.after(600, || {});
            assert_eq!(shots.len(), 1);
        });
        owner.cleanup();
    }

    #[test]
    fn dropping_the_set_cancels_what_waits() {
        let owner = Owner::new();
        owner.with(|| {
            let (ctx, handles) = AppCtx::for_tests();
            let ran = Rc::new(Cell::new(false));
            let flag = Rc::clone(&ran);
            let shots = OneShots::new(&ctx);
            shots.after(100, move || flag.set(true));
            drop(shots);
            handles.advance(1000);
            assert!(!ran.get());
        });
        owner.cleanup();
    }
}

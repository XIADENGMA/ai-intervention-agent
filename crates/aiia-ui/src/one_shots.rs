//! Timers that nobody waits for: the old script starts a `setTimeout` and often forgets the handle.
//!
//! A guard in this crate cancels its timer when it drops, and the foundation forbids dropping a
//! guard inside its own callback. A set of one-shots keeps each guard until the next call and
//! marks a timer as started before its task runs, so a guard is never dropped while its own task
//! runs. Dropping the set cancels what is still waiting.

use std::cell::{Cell, RefCell};
use std::rc::Rc;

use aiia_ui_web::timers::TimerToken;

use crate::app_ctx::AppCtx;

/// A timer of a [`OneShots`], for [`OneShots::cancel`].
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Shot(u64);

struct Pending {
    shot: Shot,
    // Held for its drop, which cancels the timer.
    _token: TimerToken,
    started: Rc<Cell<bool>>,
    done: Rc<Cell<bool>>,
}

pub struct OneShots {
    ctx: AppCtx,
    next: Cell<u64>,
    pending: RefCell<Vec<Pending>>,
}

impl OneShots {
    pub fn new(ctx: &AppCtx) -> Self {
        Self {
            ctx: *ctx,
            next: Cell::new(0),
            pending: RefCell::new(Vec::new()),
        }
    }

    /// Run `task` once, `ms` milliseconds from now.
    pub fn after(&self, ms: u32, task: impl FnOnce() + 'static) -> Shot {
        let shot = Shot(self.next.get());
        self.next.set(shot.0 + 1);
        let started = Rc::new(Cell::new(false));
        let done = Rc::new(Cell::new(false));
        let (begin, end) = (Rc::clone(&started), Rc::clone(&done));
        let token = self.ctx.scheduler().after(
            ms,
            Box::new(move || {
                begin.set(true);
                task();
                end.set(true);
            }),
        );
        let mut pending = self.pending.borrow_mut();
        pending.retain(|entry| !entry.done.get());
        pending.push(Pending {
            shot,
            _token: token,
            started,
            done,
        });
        shot
    }

    /// Stop a timer that has not started. A timer whose task is running or has run is left alone.
    pub fn cancel(&self, shot: Shot) {
        let cancelled = {
            let mut pending = self.pending.borrow_mut();
            let at = pending
                .iter()
                .position(|entry| entry.shot == shot && !entry.started.get());
            at.map(|at| pending.remove(at))
        };
        drop(cancelled);
    }

    /// How many timers wait, run or have run and not yet been swept.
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

    fn with_ctx(work: impl FnOnce(AppCtx, crate::app_ctx::Handles)) {
        let owner = Owner::new();
        owner.with(|| {
            let (ctx, handles) = AppCtx::for_tests();
            work(ctx, handles);
        });
        owner.cleanup();
    }

    #[test]
    fn a_task_runs_once_at_its_time_and_a_fired_guard_is_swept_by_the_next_call() {
        with_ctx(|ctx, handles| {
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
    }

    #[test]
    fn a_cancelled_task_never_runs() {
        with_ctx(|ctx, handles| {
            let shots = OneShots::new(&ctx);
            let ran = Rc::new(Cell::new(false));
            let flag = Rc::clone(&ran);
            let shot = shots.after(100, move || flag.set(true));
            shots.cancel(shot);
            handles.advance(1000);
            assert!(!ran.get());
            assert!(shots.is_empty());
        });
    }

    #[test]
    fn a_task_cannot_cancel_itself_and_a_late_cancel_changes_nothing() {
        with_ctx(|ctx, handles| {
            let shots = Rc::new(OneShots::new(&ctx));
            let own = Rc::new(Cell::new(None));
            let ran = Rc::new(Cell::new(0));
            let (inside, slot, counter) = (Rc::clone(&shots), Rc::clone(&own), Rc::clone(&ran));
            let shot = shots.after(50, move || {
                counter.set(counter.get() + 1);
                if let Some(shot) = slot.get() {
                    inside.cancel(shot);
                }
            });
            own.set(Some(shot));
            handles.advance(50);
            assert_eq!(ran.get(), 1);
            shots.cancel(shot);
            assert_eq!(shots.len(), 1);
        });
    }

    #[test]
    fn dropping_the_set_cancels_what_waits() {
        with_ctx(|ctx, handles| {
            let ran = Rc::new(Cell::new(false));
            let flag = Rc::clone(&ran);
            let shots = OneShots::new(&ctx);
            shots.after(100, move || flag.set(true));
            drop(shots);
            handles.advance(1000);
            assert!(!ran.get());
        });
    }
}

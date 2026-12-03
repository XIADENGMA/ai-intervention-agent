//! Small helpers for the work that outlives one call: timers and frames that nobody cancels, a
//! wake-up for the answer that waits, and a pause that a test can move by hand.
//!
//! The old script hands a callback to `setTimeout` or `requestAnimationFrame` and forgets it. A
//! scheduler token cancels its task when it drops, so the page keeps the token until the task has
//! run and lets go of it on the next call, not from inside the task itself.

use std::cell::{Cell, RefCell};
use std::future::poll_fn;
use std::rc::Rc;
use std::task::{Poll, Waker};

use aiia_ui_web::timers::{Scheduler, TimerToken};

struct Slot {
    id: u64,
    done: Rc<Cell<bool>>,
    _token: TimerToken,
}

/// The tokens of tasks that run once. A task that has run leaves the pool at the next
/// [`Pool::once`], and [`Pool::cancel`] ends one that has not run.
#[derive(Default)]
pub(super) struct Pool {
    next: Cell<u64>,
    slots: RefCell<Vec<Slot>>,
}

impl Pool {
    /// An id for [`Pool::once_as`], for a task that needs its own id when it runs.
    pub(super) fn next_id(&self) -> u64 {
        let id = self.next.get() + 1;
        self.next.set(id);
        id
    }

    /// Schedule a task with `schedule` (a method of the scheduler) and keep its token. Gives the
    /// id for [`Pool::cancel`].
    pub(super) fn once(
        &self,
        schedule: impl FnOnce(Box<dyn FnOnce()>) -> TimerToken,
        task: impl FnOnce() + 'static,
    ) -> u64 {
        let id = self.next_id();
        self.once_as(id, schedule, task);
        id
    }

    /// [`Pool::once`] under an id that [`Pool::next_id`] gave.
    pub(super) fn once_as(
        &self,
        id: u64,
        schedule: impl FnOnce(Box<dyn FnOnce()>) -> TimerToken,
        task: impl FnOnce() + 'static,
    ) {
        self.slots.borrow_mut().retain(|slot| !slot.done.get());
        let done = Rc::new(Cell::new(false));
        let flag = Rc::clone(&done);
        let token = schedule(Box::new(move || {
            flag.set(true);
            task();
        }));
        self.slots.borrow_mut().push(Slot {
            id,
            done,
            _token: token,
        });
    }

    /// `clearTimeout(id)`. An id that has run or is not known does nothing.
    pub(super) fn cancel(&self, id: u64) {
        let gone: Vec<Slot> = {
            let mut slots = self.slots.borrow_mut();
            let mut gone = Vec::new();
            let mut index = 0;
            while index < slots.len() {
                if slots[index].id == id {
                    gone.push(slots.remove(index));
                } else {
                    index += 1;
                }
            }
            gone
        };
        // Dropped here, with the borrow released, because a token may run code as it goes.
        drop(gone);
    }

    #[cfg(test)]
    fn len(&self) -> usize {
        self.slots.borrow().len()
    }
}

/// A wake-up that any number of waiters share. A waiter notes the count, checks what it waits
/// for, and sleeps until the count has moved.
#[derive(Default)]
pub(super) struct Notify {
    count: Cell<u64>,
    wakers: RefCell<Vec<Waker>>,
}

impl Notify {
    pub(super) fn count(&self) -> u64 {
        self.count.get()
    }

    pub(super) fn wake(&self) {
        self.count.set(self.count.get() + 1);
        let wakers = std::mem::take(&mut *self.wakers.borrow_mut());
        for waker in wakers {
            waker.wake();
        }
    }

    /// Ready once the count differs from `seen`.
    pub(super) async fn moved_from(&self, seen: u64) {
        poll_fn(|cx| {
            if self.count.get() != seen {
                return Poll::Ready(());
            }
            self.wakers.borrow_mut().push(cx.waker().clone());
            Poll::Pending
        })
        .await;
    }
}

/// `await new Promise((resolve) => setTimeout(resolve, ms))`. The timer ends with the future.
pub(super) async fn sleep(scheduler: &dyn Scheduler, ms: u32) {
    let state: Rc<RefCell<(bool, Option<Waker>)>> = Rc::default();
    let shared = Rc::clone(&state);
    let _token = scheduler.after(
        ms,
        Box::new(move || {
            let mut state = shared.borrow_mut();
            state.0 = true;
            if let Some(waker) = state.1.take() {
                waker.wake();
            }
        }),
    );
    poll_fn(|cx| {
        let mut state = state.borrow_mut();
        if state.0 {
            return Poll::Ready(());
        }
        state.1 = Some(cx.waker().clone());
        Poll::Pending
    })
    .await;
}

#[cfg(test)]
mod tests {
    use aiia_ui_web::spawn::{ManualSpawner, Spawner};
    use aiia_ui_web::timers::ManualScheduler;

    use super::*;

    #[test]
    fn a_task_runs_once_and_its_token_leaves_at_the_next_call() {
        let scheduler = ManualScheduler::new();
        let pool = Pool::default();
        let log = Rc::new(RefCell::new(Vec::new()));
        let seen = Rc::clone(&log);
        pool.once(
            |task| scheduler.after(10, task),
            move || seen.borrow_mut().push("first"),
        );
        scheduler.advance(10);
        assert_eq!(*log.borrow(), ["first"]);
        assert_eq!(pool.len(), 1);
        pool.once(|task| scheduler.after(10, task), || {});
        assert_eq!(pool.len(), 1);
    }

    #[test]
    fn a_cancelled_task_does_not_run() {
        let scheduler = ManualScheduler::new();
        let pool = Pool::default();
        let log = Rc::new(RefCell::new(Vec::new()));
        let seen = Rc::clone(&log);
        let id = pool.once(
            |task| scheduler.after(10, task),
            move || seen.borrow_mut().push("ran"),
        );
        pool.cancel(id);
        pool.cancel(id + 100);
        scheduler.advance(50);
        assert!(log.borrow().is_empty());
    }

    #[test]
    fn a_pause_ends_when_its_time_comes() {
        let scheduler = ManualScheduler::new();
        let spawner = ManualSpawner::new();
        let log = Rc::new(RefCell::new(Vec::new()));
        let seen = Rc::clone(&log);
        let waiting = Rc::new(scheduler.clone());
        spawner.spawn(Box::pin(async move {
            sleep(waiting.as_ref(), 50).await;
            seen.borrow_mut().push("after");
        }));
        spawner.run_until_stalled();
        scheduler.advance(49);
        spawner.run_until_stalled();
        assert!(log.borrow().is_empty());
        scheduler.advance(1);
        spawner.run_until_stalled();
        assert_eq!(*log.borrow(), ["after"]);
    }

    #[test]
    fn a_waiter_wakes_when_the_count_moves() {
        let spawner = ManualSpawner::new();
        let notify = Rc::new(Notify::default());
        let log = Rc::new(RefCell::new(Vec::new()));
        for name in ["a", "b"] {
            let notify = Rc::clone(&notify);
            let seen = Rc::clone(&log);
            spawner.spawn(Box::pin(async move {
                let count = notify.count();
                notify.moved_from(count).await;
                seen.borrow_mut().push(name);
            }));
        }
        spawner.run_until_stalled();
        assert!(log.borrow().is_empty());
        notify.wake();
        spawner.run_until_stalled();
        assert_eq!(*log.borrow(), ["a", "b"]);
    }

    #[test]
    fn a_waiter_that_noted_an_old_count_does_not_sleep() {
        let spawner = ManualSpawner::new();
        let notify = Rc::new(Notify::default());
        let seen_count = notify.count();
        notify.wake();
        let done = Rc::new(Cell::new(false));
        let flag = Rc::clone(&done);
        let waiter = Rc::clone(&notify);
        spawner.spawn(Box::pin(async move {
            waiter.moved_from(seen_count).await;
            flag.set(true);
        }));
        spawner.run_until_stalled();
        assert!(done.get());
    }
}

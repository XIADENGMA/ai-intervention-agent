//! Run a future that nobody waits for, behind the [`Spawner`] seam.
//!
//! The page has work that starts in a handler and finishes later: a locale file that is still
//! loading, a language switch. [`WebSpawner`] hands such a future to the browser's microtask
//! queue. [`ManualSpawner`] holds it until a test polls it, so a test decides when the work moves.

use std::cell::{Cell, RefCell};
use std::fmt;
use std::future::Future;
use std::pin::Pin;
use std::rc::{Rc, Weak};
use std::task::{Context, Poll, Waker};

pub type LocalTask = Pin<Box<dyn Future<Output = ()>>>;

pub trait Spawner {
    fn spawn(&self, task: LocalTask);

    /// End the work that this spawner started, and refuse to run what it is given from now on.
    /// The page calls it when it is torn down. The default does nothing, for a spawner whose
    /// tasks a test moves by hand.
    fn stop(&self) {}
}

/// One task of the page. The slot is shared, so that [`Spawner::stop`] can take the task out and
/// drop it without waiting for the browser to poll it.
type Slot = Rc<RefCell<Option<LocalTask>>>;

/// What the spawner keeps of a task: enough to reach it, not enough to keep it alive.
type Record = Weak<RefCell<Option<LocalTask>>>;

/// The spawner of the page.
#[derive(Clone, Default)]
pub struct WebSpawner {
    stopped: Rc<Cell<bool>>,
    running: Rc<RefCell<Vec<Record>>>,
}

impl fmt::Debug for WebSpawner {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("WebSpawner")
            .field("stopped", &self.stopped.get())
            .finish_non_exhaustive()
    }
}

impl WebSpawner {
    /// The future that the browser polls for `task`, and the record that lets [`Spawner::stop`]
    /// reach the task. The record forgets the tasks that have ended.
    fn wrap(&self, task: LocalTask) -> Stoppable {
        let slot: Slot = Rc::new(RefCell::new(Some(task)));
        let mut running = self.running.borrow_mut();
        running.retain(|other| other.strong_count() > 0);
        running.push(Rc::downgrade(&slot));
        Stoppable {
            slot,
            stopped: Rc::clone(&self.stopped),
        }
    }
}

impl Spawner for WebSpawner {
    fn spawn(&self, task: LocalTask) {
        wasm_bindgen_futures::spawn_local(self.wrap(task));
    }

    fn stop(&self) {
        self.stopped.set(true);
        // Collected first, so that no borrow is held while a task goes. What a task owns, such as a
        // listener, is undone as it is dropped, and that may start a task of its own.
        let tasks: Vec<Slot> = self
            .running
            .borrow()
            .iter()
            .filter_map(Weak::upgrade)
            .collect();
        for slot in tasks {
            // A task that is being polled right now, and that asked for the stop, is busy. It ends
            // at its next poll, because the flag is set.
            let task = slot.try_borrow_mut().ok().and_then(|mut cell| cell.take());
            drop(task);
        }
    }
}

/// What [`WebSpawner`] hands to the browser. A request that is still in flight when the page is
/// torn down answers later, and the task that waits for the answer would run on a context that no
/// longer exists. [`Spawner::stop`] drops the task at once, with the listeners and timers that it
/// holds, and a poll after that ends at once.
struct Stoppable {
    slot: Slot,
    stopped: Rc<Cell<bool>>,
}

impl Future for Stoppable {
    type Output = ();

    fn poll(self: Pin<&mut Self>, cx: &mut Context<'_>) -> Poll<()> {
        if self.stopped.get() {
            let task = self.slot.borrow_mut().take();
            drop(task);
            return Poll::Ready(());
        }
        let mut slot = self.slot.borrow_mut();
        match slot.as_mut() {
            Some(task) => task.as_mut().poll(cx),
            None => Poll::Ready(()),
        }
    }
}

/// A spawner for tests. A task runs when [`ManualSpawner::run_until_stalled`] polls it.
#[derive(Clone, Default)]
pub struct ManualSpawner {
    tasks: Rc<RefCell<Vec<LocalTask>>>,
}

impl ManualSpawner {
    pub fn new() -> Self {
        Self::default()
    }

    /// How many tasks have not finished.
    pub fn pending(&self) -> usize {
        self.tasks.borrow().len()
    }

    /// Poll every task, and poll again while a pass finishes a task or starts one. A task that
    /// waits for something outside, such as an answer that a test has not given yet, stays.
    pub fn run_until_stalled(&self) {
        let mut context = Context::from_waker(Waker::noop());
        loop {
            let mut batch = std::mem::take(&mut *self.tasks.borrow_mut());
            if batch.is_empty() {
                return;
            }
            let before = batch.len();
            batch.retain_mut(|task| task.as_mut().poll(&mut context).is_pending());
            let finished = before - batch.len();

            let mut tasks = self.tasks.borrow_mut();
            let started = !tasks.is_empty();
            batch.append(&mut tasks);
            *tasks = batch;
            if finished == 0 && !started {
                return;
            }
        }
    }
}

impl Spawner for ManualSpawner {
    fn spawn(&self, task: LocalTask) {
        self.tasks.borrow_mut().push(task);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A future that is pending until a test opens the gate.
    struct Gate(Rc<Cell<bool>>);

    impl Future for Gate {
        type Output = ();

        fn poll(self: Pin<&mut Self>, _: &mut Context<'_>) -> Poll<()> {
            if self.0.get() {
                Poll::Ready(())
            } else {
                Poll::Pending
            }
        }
    }

    #[test]
    fn a_task_runs_when_polled_and_a_gated_task_waits() {
        let spawner = ManualSpawner::new();
        let open = Rc::new(Cell::new(false));
        let log = Rc::new(RefCell::new(Vec::<&str>::new()));

        let sink = Rc::clone(&log);
        spawner.spawn(Box::pin(async move { sink.borrow_mut().push("free") }));
        let sink = Rc::clone(&log);
        let gate = Gate(Rc::clone(&open));
        spawner.spawn(Box::pin(async move {
            gate.await;
            sink.borrow_mut().push("gated");
        }));

        assert_eq!(spawner.pending(), 2);
        spawner.run_until_stalled();
        assert_eq!(*log.borrow(), ["free"]);
        assert_eq!(spawner.pending(), 1);

        open.set(true);
        spawner.run_until_stalled();
        assert_eq!(*log.borrow(), ["free", "gated"]);
        assert_eq!(spawner.pending(), 0);
    }

    #[test]
    fn a_task_that_starts_another_task_is_run_too() {
        let spawner = ManualSpawner::new();
        let log = Rc::new(RefCell::new(Vec::<&str>::new()));
        let inner_spawner = spawner.clone();
        let sink = Rc::clone(&log);
        spawner.spawn(Box::pin(async move {
            sink.borrow_mut().push("outer");
            let sink = Rc::clone(&sink);
            inner_spawner.spawn(Box::pin(async move { sink.borrow_mut().push("inner") }));
        }));
        spawner.run_until_stalled();
        assert_eq!(*log.borrow(), ["outer", "inner"]);
    }

    #[test]
    fn a_task_waits_for_one_that_finishes_in_the_same_pass() {
        let spawner = ManualSpawner::new();
        let done = Rc::new(Cell::new(false));
        let log = Rc::new(RefCell::new(Vec::<&str>::new()));

        // The waiter comes first, so the first pass finds it pending.
        let sink = Rc::clone(&log);
        let gate = Gate(Rc::clone(&done));
        spawner.spawn(Box::pin(async move {
            gate.await;
            sink.borrow_mut().push("waiter");
        }));
        let sink = Rc::clone(&log);
        let flag = Rc::clone(&done);
        spawner.spawn(Box::pin(async move {
            flag.set(true);
            sink.borrow_mut().push("setter");
        }));
        spawner.run_until_stalled();
        assert_eq!(*log.borrow(), ["setter", "waiter"]);
    }

    /// A flag that a test reads after the task and its captures are gone.
    struct Dropped(Rc<Cell<bool>>);

    impl Drop for Dropped {
        fn drop(&mut self) {
            self.0.set(true);
        }
    }

    #[test]
    fn stopping_drops_a_waiting_task_at_once_with_what_it_holds() {
        let spawner = WebSpawner::default();
        let ran = Rc::new(Cell::new(false));
        let dropped = Rc::new(Cell::new(false));
        let open = Rc::new(Cell::new(false));

        let gate = Gate(Rc::clone(&open));
        let ran_by_task = Rc::clone(&ran);
        let held = Dropped(Rc::clone(&dropped));
        let mut task = spawner.wrap(Box::pin(async move {
            let _held = held;
            gate.await;
            ran_by_task.set(true);
        }));
        let mut context = Context::from_waker(Waker::noop());

        // A task that has not been stopped moves as before.
        assert_eq!(Pin::new(&mut task).poll(&mut context), Poll::Pending);
        assert!(!dropped.get());

        // The stop reaches the task without a poll. A listener that it owns is gone now.
        spawner.stop();
        assert!(dropped.get());

        // The answer comes after the stop. The task must not see it.
        open.set(true);
        assert_eq!(Pin::new(&mut task).poll(&mut context), Poll::Ready(()));
        assert!(!ran.get());
    }

    #[test]
    fn a_task_that_was_never_stopped_runs_to_the_end() {
        let spawner = WebSpawner::default();
        let ran = Rc::new(Cell::new(false));
        let by_task = Rc::clone(&ran);
        let mut task = spawner.wrap(Box::pin(async move { by_task.set(true) }));
        let mut context = Context::from_waker(Waker::noop());
        assert_eq!(Pin::new(&mut task).poll(&mut context), Poll::Ready(()));
        assert!(ran.get());
    }

    #[test]
    fn a_task_that_stops_the_spawner_from_inside_ends_without_a_panic() {
        let spawner = WebSpawner::default();
        let inner = spawner.clone();
        let after = Rc::new(Cell::new(false));
        let by_task = Rc::clone(&after);
        let mut task = spawner.wrap(Box::pin(async move {
            inner.stop();
            by_task.set(true);
        }));
        let mut context = Context::from_waker(Waker::noop());
        assert_eq!(Pin::new(&mut task).poll(&mut context), Poll::Ready(()));
        assert!(after.get());
    }

    #[test]
    fn a_task_that_starts_a_task_as_it_is_dropped_does_not_break_the_stop() {
        let spawner = WebSpawner::default();
        let gate = Gate(Rc::new(Cell::new(false)));
        let started = Rc::new(RefCell::new(Vec::<Stoppable>::new()));

        /// Starts another task as it goes, like a guard that hands a token to the graveyard.
        struct Starter(WebSpawner, Rc<RefCell<Vec<Stoppable>>>);

        impl Drop for Starter {
            fn drop(&mut self) {
                let task = self.0.wrap(Box::pin(async {}));
                self.1.borrow_mut().push(task);
            }
        }

        let guard = Starter(spawner.clone(), Rc::clone(&started));
        let mut task = spawner.wrap(Box::pin(async move {
            let _guard = guard;
            gate.await;
        }));
        let mut context = Context::from_waker(Waker::noop());
        assert_eq!(Pin::new(&mut task).poll(&mut context), Poll::Pending);

        spawner.stop();
        assert_eq!(started.borrow().len(), 1);
    }

    #[test]
    fn the_record_forgets_tasks_that_have_ended() {
        let spawner = WebSpawner::default();
        let mut context = Context::from_waker(Waker::noop());
        for _ in 0..5 {
            let mut task = spawner.wrap(Box::pin(async {}));
            assert_eq!(Pin::new(&mut task).poll(&mut context), Poll::Ready(()));
            // The browser drops a finished task, and this one goes at the end of the turn.
        }
        let _last = spawner.wrap(Box::pin(async {}));
        assert_eq!(spawner.running.borrow().len(), 1);
    }

    #[test]
    fn stopping_the_web_spawner_is_seen_by_its_clones() {
        let spawner = WebSpawner::default();
        let copy = spawner.clone();
        assert!(!copy.stopped.get());
        spawner.stop();
        assert!(copy.stopped.get());
    }
}

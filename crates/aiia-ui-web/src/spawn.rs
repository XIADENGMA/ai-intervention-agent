//! Run a future that nobody waits for, behind the [`Spawner`] seam.
//!
//! The page has work that starts in a handler and finishes later: a locale file that is still
//! loading, a language switch. [`WebSpawner`] hands such a future to the browser's microtask
//! queue. [`ManualSpawner`] holds it until a test polls it, so a test decides when the work moves.

use std::cell::RefCell;
use std::future::Future;
use std::pin::Pin;
use std::rc::Rc;
use std::task::{Context, Waker};

pub type LocalTask = Pin<Box<dyn Future<Output = ()>>>;

pub trait Spawner {
    fn spawn(&self, task: LocalTask);
}

/// The spawner of the page.
#[derive(Debug, Clone, Copy, Default)]
pub struct WebSpawner;

impl Spawner for WebSpawner {
    fn spawn(&self, task: LocalTask) {
        wasm_bindgen_futures::spawn_local(task);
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
    use std::cell::Cell;
    use std::task::Poll;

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
}

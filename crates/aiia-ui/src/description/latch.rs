//! A flag that is set once and that any number of tasks wait for.
//!
//! The Prism loader needs it twice: a component that two code blocks ask for loads once, and both
//! blocks wait for that one load. A `JsFuture` of a `Promise` does the same in the old script.

use std::cell::{Cell, RefCell};
use std::future::Future;
use std::pin::Pin;
use std::rc::Rc;
use std::task::{Context, Poll, Waker};

/// A result that is not known yet. [`Latch::set`] gives it, [`Latch::wait`] waits for it.
#[derive(Default)]
pub struct Latch {
    value: Cell<Option<bool>>,
    wakers: RefCell<Vec<Waker>>,
}

impl Latch {
    pub fn new() -> Rc<Self> {
        Rc::default()
    }

    /// Give the result and wake every task that waits. A second call changes nothing, as a
    /// promise settles once.
    pub fn set(&self, value: bool) {
        if self.value.get().is_some() {
            return;
        }
        self.value.set(Some(value));
        for waker in self.wakers.borrow_mut().drain(..) {
            waker.wake();
        }
    }

    /// The result, or `None` while it is not known.
    pub fn get(&self) -> Option<bool> {
        self.value.get()
    }

    /// A future that is ready with the result. Any number of them may wait on one latch.
    pub fn wait(self: &Rc<Self>) -> Wait {
        Wait(Rc::clone(self))
    }
}

/// The future of [`Latch::wait`].
pub struct Wait(Rc<Latch>);

impl Future for Wait {
    type Output = bool;

    fn poll(self: Pin<&mut Self>, context: &mut Context<'_>) -> Poll<bool> {
        match self.0.value.get() {
            Some(value) => Poll::Ready(value),
            None => {
                let mut wakers = self.0.wakers.borrow_mut();
                if !wakers.iter().any(|waker| waker.will_wake(context.waker())) {
                    wakers.push(context.waker().clone());
                }
                Poll::Pending
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use aiia_ui_web::spawn::{ManualSpawner, Spawner};

    use super::*;

    #[test]
    fn a_waiter_stays_until_the_latch_is_set_and_then_every_waiter_gets_the_value() {
        let spawner = ManualSpawner::new();
        let latch = Latch::new();
        let seen = Rc::new(RefCell::new(Vec::<(u8, bool)>::new()));
        for who in 0..3_u8 {
            let latch = Rc::clone(&latch);
            let seen = Rc::clone(&seen);
            spawner.spawn(Box::pin(async move {
                let value = latch.wait().await;
                seen.borrow_mut().push((who, value));
            }));
        }
        spawner.run_until_stalled();
        assert!(seen.borrow().is_empty());
        assert_eq!(latch.get(), None);

        latch.set(true);
        latch.set(false);
        spawner.run_until_stalled();
        assert_eq!(*seen.borrow(), [(0, true), (1, true), (2, true)]);
        assert_eq!(latch.get(), Some(true));
    }

    #[test]
    fn a_latch_that_is_set_before_the_wait_is_ready_at_once() {
        let spawner = ManualSpawner::new();
        let latch = Latch::new();
        latch.set(false);
        let seen = Rc::new(Cell::new(None));
        let sink = Rc::clone(&seen);
        let waiting = Rc::clone(&latch);
        spawner.spawn(Box::pin(
            async move { sink.set(Some(waiting.wait().await)) },
        ));
        spawner.run_until_stalled();
        assert_eq!(seen.get(), Some(false));
    }
}

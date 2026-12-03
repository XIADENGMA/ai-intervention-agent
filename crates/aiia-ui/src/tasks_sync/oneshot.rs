//! A wait that somebody ends.
//!
//! The old page hands out promises: `refreshTasksList()` resolves when the list read has ended,
//! `loadTaskDetails(id)` when its request has. Here the driver keeps a [`Sender`] and gives the
//! caller the [`Receiver`], a future. Dropping the sender ends the wait too, so a caller never
//! hangs on a driver that was torn down.

use std::cell::RefCell;
use std::future::Future;
use std::pin::Pin;
use std::rc::Rc;
use std::task::{Context, Poll, Waker};

#[derive(Default)]
struct Shared {
    done: bool,
    waker: Option<Waker>,
}

/// The end of a wait. Dropping it ends the wait.
pub struct Sender(Rc<RefCell<Shared>>);

impl Drop for Sender {
    fn drop(&mut self) {
        let waker = {
            let mut shared = self.0.borrow_mut();
            shared.done = true;
            shared.waker.take()
        };
        if let Some(waker) = waker {
            waker.wake();
        }
    }
}

/// The future of a wait. It is ready once the sender is gone.
pub struct Receiver(Rc<RefCell<Shared>>);

impl Future for Receiver {
    type Output = ();

    fn poll(self: Pin<&mut Self>, context: &mut Context<'_>) -> Poll<()> {
        let mut shared = self.0.borrow_mut();
        if shared.done {
            Poll::Ready(())
        } else {
            shared.waker = Some(context.waker().clone());
            Poll::Pending
        }
    }
}

/// A new wait: the sender that ends it and the future that waits.
pub fn channel() -> (Sender, Receiver) {
    let shared = Rc::new(RefCell::new(Shared::default()));
    (Sender(Rc::clone(&shared)), Receiver(shared))
}

#[cfg(test)]
mod tests {
    use std::task::Waker;

    use super::*;

    fn poll(receiver: &mut Receiver) -> Poll<()> {
        let mut context = Context::from_waker(Waker::noop());
        Pin::new(receiver).poll(&mut context)
    }

    #[test]
    fn the_wait_lasts_until_the_sender_is_dropped() {
        let (sender, mut receiver) = channel();
        assert_eq!(poll(&mut receiver), Poll::Pending);
        assert_eq!(poll(&mut receiver), Poll::Pending);
        drop(sender);
        assert_eq!(poll(&mut receiver), Poll::Ready(()));
        assert_eq!(poll(&mut receiver), Poll::Ready(()), "and it stays ended");
    }

    #[test]
    fn a_sender_that_is_gone_before_the_first_poll_gives_a_ready_future() {
        let (sender, mut receiver) = channel();
        drop(sender);
        assert_eq!(poll(&mut receiver), Poll::Ready(()));
    }
}

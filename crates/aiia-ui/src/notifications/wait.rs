//! The small futures of the notification manager.
//!
//! A JavaScript `async` function runs to its first `await` before it returns, and it goes on
//! whether or not anyone waits for its promise. The browser relies on both: `requestPermission()`
//! and `resume()` must be called inside the gesture handler, and a `finally` block must run even
//! when the caller dropped the promise. [`start`] gives a Rust future the same two properties.

use std::cell::{Cell, RefCell};
use std::future::Future;
use std::rc::Rc;
use std::task::{Context, Poll, Waker};

use aiia_ui_web::spawn::{LocalTask, Spawner};
use aiia_ui_web::timers::{Scheduler, TimerToken};

struct Slot<T> {
    value: RefCell<Option<T>>,
    wakers: RefCell<Vec<Waker>>,
}

/// The result of a future that [`start`] began. Clones share it, and each can wait for it.
pub struct Promise<T> {
    slot: Rc<Slot<T>>,
}

impl<T> Clone for Promise<T> {
    fn clone(&self) -> Self {
        Self {
            slot: Rc::clone(&self.slot),
        }
    }
}

impl<T: Clone + 'static> Promise<T> {
    /// Wait for the result. A promise that is settled already gives it at once.
    pub fn wait(&self) -> impl Future<Output = T> + 'static {
        let slot = Rc::clone(&self.slot);
        std::future::poll_fn(move |context| {
            if let Some(value) = slot.value.borrow().clone() {
                return Poll::Ready(value);
            }
            slot.wakers.borrow_mut().push(context.waker().clone());
            Poll::Pending
        })
    }
}

/// Run `work` as a JavaScript `async` function runs: now, up to its first wait, and then to the
/// end on the spawner, whether or not the caller waits for the promise.
pub fn start<T: Clone + 'static>(
    spawner: &dyn Spawner,
    work: impl Future<Output = T> + 'static,
) -> Promise<T> {
    let slot = Rc::new(Slot {
        value: RefCell::new(None),
        wakers: RefCell::new(Vec::new()),
    });
    let sink = Rc::clone(&slot);
    let mut task: LocalTask = Box::pin(async move {
        let value = work.await;
        *sink.value.borrow_mut() = Some(value);
        for waker in sink.wakers.borrow_mut().drain(..) {
            waker.wake();
        }
    });
    // A first poll with a waker that does nothing is safe: whoever polls the task next gives
    // the futures inside it their real waker, and they register it again.
    if task
        .as_mut()
        .poll(&mut Context::from_waker(Waker::noop()))
        .is_pending()
    {
        spawner.spawn(task);
    }
    Promise { slot }
}

struct DelayState {
    done: Cell<bool>,
    waker: RefCell<Option<Waker>>,
}

/// `new Promise(resolve => setTimeout(resolve, ms))`. The timer starts when the delay is made.
/// Dropping the delay cancels it, as `clearTimeout` does.
pub struct Delay {
    state: Rc<DelayState>,
    _token: TimerToken,
}

impl Delay {
    pub fn new(scheduler: &dyn Scheduler, ms: u32) -> Self {
        let state = Rc::new(DelayState {
            done: Cell::new(false),
            waker: RefCell::new(None),
        });
        let fired = Rc::clone(&state);
        let token = scheduler.after(
            ms,
            Box::new(move || {
                fired.done.set(true);
                if let Some(waker) = fired.waker.borrow_mut().take() {
                    waker.wake();
                }
            }),
        );
        Self {
            state,
            _token: token,
        }
    }
}

impl Future for Delay {
    type Output = ();

    fn poll(self: std::pin::Pin<&mut Self>, context: &mut Context<'_>) -> Poll<()> {
        if self.state.done.get() {
            return Poll::Ready(());
        }
        *self.state.waker.borrow_mut() = Some(context.waker().clone());
        Poll::Pending
    }
}

/// Whole milliseconds for a timer, from a number that a setting may hold. A value below one, or
/// one that is not a number, gives zero, and a huge one gives the largest the timers take.
pub fn millis(ms: f64) -> u32 {
    if ms.is_nan() || ms <= 0.0 {
        0
    } else if ms >= f64::from(u32::MAX) {
        u32::MAX
    } else {
        ms as u32
    }
}

#[cfg(test)]
mod tests {
    use aiia_ui_web::spawn::ManualSpawner;
    use aiia_ui_web::timers::ManualScheduler;

    use super::*;

    #[test]
    fn a_started_future_runs_to_its_first_wait_before_start_returns() {
        let spawner = ManualSpawner::new();
        let scheduler = ManualScheduler::new();
        let steps = Rc::new(RefCell::new(Vec::<&str>::new()));
        let log = Rc::clone(&steps);
        let wait = Delay::new(&scheduler, 100);
        let promise = start(&spawner, async move {
            log.borrow_mut().push("before");
            wait.await;
            log.borrow_mut().push("after");
            7
        });
        assert_eq!(*steps.borrow(), ["before"]);
        assert_eq!(spawner.pending(), 1);

        scheduler.advance(100);
        spawner.run_until_stalled();
        assert_eq!(*steps.borrow(), ["before", "after"]);

        let mut waiting = Box::pin(promise.wait());
        let ready = Waker::noop();
        assert_eq!(
            waiting.as_mut().poll(&mut Context::from_waker(ready)),
            Poll::Ready(7)
        );
    }

    #[test]
    fn a_future_that_never_waits_is_done_at_once_and_is_not_spawned() {
        let spawner = ManualSpawner::new();
        let promise = start(&spawner, async { "done" });
        assert_eq!(spawner.pending(), 0);
        let mut waiting = Box::pin(promise.wait());
        assert_eq!(
            waiting
                .as_mut()
                .poll(&mut Context::from_waker(Waker::noop())),
            Poll::Ready("done")
        );
    }

    #[test]
    fn a_delay_that_is_dropped_never_fires() {
        let scheduler = ManualScheduler::new();
        let delay = Delay::new(&scheduler, 50);
        assert_eq!(scheduler.pending(), 1);
        drop(delay);
        scheduler.advance(100);
        assert_eq!(scheduler.pending(), 0);
    }

    #[test]
    fn milliseconds_come_from_any_number_without_a_panic() {
        assert_eq!(millis(f64::NAN), 0);
        assert_eq!(millis(-5.0), 0);
        assert_eq!(millis(0.9), 0);
        assert_eq!(millis(1500.7), 1500);
        assert_eq!(millis(f64::INFINITY), u32::MAX);
    }
}

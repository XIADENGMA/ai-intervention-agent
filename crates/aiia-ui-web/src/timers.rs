//! `setTimeout`, `setInterval` and `requestAnimationFrame` as guards, and the [`Scheduler`] seam.
//!
//! A guard cancels its timer when it drops. Keep it in a field for as long as the timer should
//! live. Do not drop a guard from inside its own callback: an interval or a frame loop ends by
//! returning from the callback, a timeout ends when it fires.

use std::any::Any;
use std::cell::{Cell, RefCell};
use std::collections::BTreeSet;
use std::rc::{Rc, Weak};

use wasm_bindgen::prelude::*;
use web_sys::Window;

use crate::dom;
use crate::error::{WebError, warn};

fn millis(ms: u32) -> i32 {
    i32::try_from(ms).unwrap_or(i32::MAX)
}

#[must_use = "a timeout is cancelled when its guard drops"]
pub struct Timeout {
    window: Window,
    handle: i32,
    _closure: Closure<dyn FnMut()>,
}

impl Timeout {
    pub fn after(ms: u32, task: impl FnOnce() + 'static) -> Result<Self, WebError> {
        let window = dom::window()?;
        let closure: Closure<dyn FnMut()> = Closure::once(task);
        let handle = window
            .set_timeout_with_callback_and_timeout_and_arguments_0(
                closure.as_ref().unchecked_ref(),
                millis(ms),
            )
            .map_err(|error| WebError::from_js(&error))?;
        Ok(Self {
            window,
            handle,
            _closure: closure,
        })
    }
}

impl Drop for Timeout {
    fn drop(&mut self) {
        self.window.clear_timeout_with_handle(self.handle);
    }
}

#[must_use = "an interval stops when its guard drops"]
pub struct Interval {
    window: Window,
    handle: i32,
    _closure: Closure<dyn FnMut()>,
}

impl Interval {
    pub fn every(ms: u32, task: impl FnMut() + 'static) -> Result<Self, WebError> {
        let window = dom::window()?;
        let closure = Closure::<dyn FnMut()>::new(task);
        let handle = window
            .set_interval_with_callback_and_timeout_and_arguments_0(
                closure.as_ref().unchecked_ref(),
                millis(ms),
            )
            .map_err(|error| WebError::from_js(&error))?;
        Ok(Self {
            window,
            handle,
            _closure: closure,
        })
    }
}

impl Drop for Interval {
    fn drop(&mut self) {
        self.window.clear_interval_with_handle(self.handle);
    }
}

/// The JS callback of one frame loop. It is filled after the loop exists, because it needs a weak
/// pointer to the loop.
type FrameClosure = RefCell<Option<Closure<dyn FnMut(f64)>>>;

struct FrameShared {
    window: Window,
    handle: Cell<Option<i32>>,
    closure: FrameClosure,
}

impl FrameShared {
    fn request(&self) -> Result<(), WebError> {
        let closure = self.closure.borrow();
        let Some(closure) = closure.as_ref() else {
            return Ok(());
        };
        let handle = self
            .window
            .request_animation_frame(closure.as_ref().unchecked_ref())
            .map_err(|error| WebError::from_js(&error))?;
        self.handle.set(Some(handle));
        Ok(())
    }
}

/// One animation frame. The task runs before the next paint, and dropping the guard before then
/// cancels it.
#[must_use = "a frame request is cancelled when its guard drops"]
pub struct Frame {
    window: Window,
    handle: i32,
    _closure: Closure<dyn FnMut(f64)>,
}

impl Frame {
    pub fn next(task: impl FnOnce() + 'static) -> Result<Self, WebError> {
        let window = dom::window()?;
        let closure: Closure<dyn FnMut(f64)> = Closure::once(move |_time: f64| task());
        let handle = window
            .request_animation_frame(closure.as_ref().unchecked_ref())
            .map_err(|error| WebError::from_js(&error))?;
        Ok(Self {
            window,
            handle,
            _closure: closure,
        })
    }
}

impl Drop for Frame {
    fn drop(&mut self) {
        // A frame that has already run is not an error for the browser.
        if let Err(error) = self.window.cancel_animation_frame(self.handle) {
            warn("cancelAnimationFrame", &error);
        }
    }
}

/// An animation frame loop. It calls the frame function with the time of each frame and goes on
/// while the function returns `true`.
#[must_use = "a frame loop stops when its guard drops"]
pub struct RafLoop {
    shared: Rc<FrameShared>,
}

impl RafLoop {
    pub fn start(mut frame: impl FnMut(f64) -> bool + 'static) -> Result<Self, WebError> {
        let shared = Rc::new(FrameShared {
            window: dom::window()?,
            handle: Cell::new(None),
            closure: RefCell::new(None),
        });
        // The closure holds a weak pointer, so the loop and its own closure never keep each other
        // alive.
        let weak: Weak<FrameShared> = Rc::downgrade(&shared);
        let closure = Closure::<dyn FnMut(f64)>::new(move |time| {
            let Some(shared) = weak.upgrade() else {
                return;
            };
            shared.handle.set(None);
            if frame(time)
                && let Err(error) = shared.request()
            {
                warn(
                    "requestAnimationFrame",
                    &JsValue::from_str(&error.to_string()),
                );
            }
        });
        *shared.closure.borrow_mut() = Some(closure);
        shared.request()?;
        Ok(Self { shared })
    }
}

impl Drop for RafLoop {
    fn drop(&mut self) {
        if let Some(handle) = self.shared.handle.take()
            && let Err(error) = self.shared.window.cancel_animation_frame(handle)
        {
            warn("cancelAnimationFrame", &error);
        }
        self.shared.closure.borrow_mut().take();
    }
}

/// What a scheduled task hands back. Dropping it cancels the task.
#[must_use = "a scheduled task is cancelled when its token drops"]
pub struct TimerToken {
    _guard: Box<dyn Any>,
}

impl TimerToken {
    pub fn new(guard: impl Any) -> Self {
        Self {
            _guard: Box::new(guard),
        }
    }
}

/// The seam over timers. Code that waits takes a `&dyn Scheduler`, so a test can run it against
/// [`ManualScheduler`] and move the time by hand.
pub trait Scheduler {
    fn after(&self, ms: u32, task: Box<dyn FnOnce()>) -> TimerToken;
    fn every(&self, ms: u32, task: Box<dyn FnMut()>) -> TimerToken;
    /// Run the task at the next animation frame.
    fn next_frame(&self, task: Box<dyn FnOnce()>) -> TimerToken;
}

/// The scheduler of the page. A failed call logs and returns a token that does nothing.
#[derive(Debug, Clone, Copy, Default)]
pub struct WebScheduler;

impl Scheduler for WebScheduler {
    fn after(&self, ms: u32, task: Box<dyn FnOnce()>) -> TimerToken {
        match Timeout::after(ms, task) {
            Ok(timeout) => TimerToken::new(timeout),
            Err(error) => {
                warn("setTimeout", &JsValue::from_str(&error.to_string()));
                TimerToken::new(())
            }
        }
    }

    fn every(&self, ms: u32, task: Box<dyn FnMut()>) -> TimerToken {
        match Interval::every(ms, task) {
            Ok(interval) => TimerToken::new(interval),
            Err(error) => {
                warn("setInterval", &JsValue::from_str(&error.to_string()));
                TimerToken::new(())
            }
        }
    }

    fn next_frame(&self, task: Box<dyn FnOnce()>) -> TimerToken {
        match Frame::next(task) {
            Ok(frame) => TimerToken::new(frame),
            Err(error) => {
                warn(
                    "requestAnimationFrame",
                    &JsValue::from_str(&error.to_string()),
                );
                TimerToken::new(())
            }
        }
    }
}

/// How far a frame is from the call that asks for it, on [`ManualScheduler`]. The page script
/// that this replaces falls back to a 16 ms timeout when a browser has no animation frames.
pub const FRAME_MS: u32 = 16;

enum Job {
    Once(Option<Box<dyn FnOnce()>>),
    Every { period: u32, run: Box<dyn FnMut()> },
}

struct Scheduled {
    id: u64,
    due: u64,
    job: Job,
}

#[derive(Default)]
struct ManualState {
    now: u64,
    next_id: u64,
    queue: Vec<Scheduled>,
    cancelled: BTreeSet<u64>,
}

/// A scheduler that runs on the host. Time moves only when a test calls [`advance`].
///
/// Tasks that fall due together run in the order they were scheduled. An interval runs once for
/// each period that [`advance`] covers.
///
/// [`advance`]: ManualScheduler::advance
#[derive(Clone, Default)]
pub struct ManualScheduler {
    state: Rc<RefCell<ManualState>>,
}

impl ManualScheduler {
    pub fn new() -> Self {
        Self::default()
    }

    /// Milliseconds since the scheduler was made.
    pub fn now(&self) -> u64 {
        self.state.borrow().now
    }

    /// How many tasks wait for their time.
    pub fn pending(&self) -> usize {
        self.state.borrow().queue.len()
    }

    pub fn advance(&self, ms: u32) {
        let target = self.state.borrow().now + u64::from(ms);
        while let Some(mut task) = self.take_due(target) {
            let id = task.id;
            let due = task.due;
            match task.job {
                Job::Once(ref mut once) => {
                    if let Some(run) = once.take() {
                        run();
                    }
                }
                Job::Every {
                    period,
                    ref mut run,
                } => {
                    run();
                    let mut state = self.state.borrow_mut();
                    if !state.cancelled.contains(&id) {
                        task.due = due + u64::from(period.max(1));
                        state.queue.push(task);
                    }
                }
            }
        }
        self.state.borrow_mut().now = target;
    }

    fn take_due(&self, target: u64) -> Option<Scheduled> {
        let mut state = self.state.borrow_mut();
        let index = state
            .queue
            .iter()
            .enumerate()
            .filter(|(_, task)| task.due <= target)
            .min_by_key(|(_, task)| (task.due, task.id))
            .map(|(index, _)| index)?;
        let task = state.queue.remove(index);
        state.now = state.now.max(task.due);
        Some(task)
    }

    fn schedule(&self, ms: u32, job: impl FnOnce(u64) -> Job) -> TimerToken {
        let mut state = self.state.borrow_mut();
        let id = state.next_id;
        state.next_id += 1;
        let due = state.now + u64::from(ms);
        state.queue.push(Scheduled {
            id,
            due,
            job: job(id),
        });
        TimerToken::new(ManualToken {
            state: Rc::clone(&self.state),
            id,
        })
    }
}

struct ManualToken {
    state: Rc<RefCell<ManualState>>,
    id: u64,
}

impl Drop for ManualToken {
    fn drop(&mut self) {
        let mut state = self.state.borrow_mut();
        state.queue.retain(|task| task.id != self.id);
        state.cancelled.insert(self.id);
    }
}

impl Scheduler for ManualScheduler {
    fn after(&self, ms: u32, task: Box<dyn FnOnce()>) -> TimerToken {
        self.schedule(ms, |_| Job::Once(Some(task)))
    }

    fn every(&self, ms: u32, task: Box<dyn FnMut()>) -> TimerToken {
        self.schedule(ms, |_| Job::Every {
            period: ms,
            run: task,
        })
    }

    fn next_frame(&self, task: Box<dyn FnOnce()>) -> TimerToken {
        self.after(FRAME_MS, task)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn log() -> Rc<RefCell<Vec<String>>> {
        Rc::new(RefCell::new(Vec::new()))
    }

    #[test]
    fn a_timeout_runs_once_when_its_time_comes() {
        let scheduler = ManualScheduler::new();
        let seen = log();
        let sink = Rc::clone(&seen);
        let _token = scheduler.after(
            100,
            Box::new(move || sink.borrow_mut().push("fired".into())),
        );
        scheduler.advance(99);
        assert!(seen.borrow().is_empty());
        scheduler.advance(1);
        assert_eq!(*seen.borrow(), ["fired"]);
        scheduler.advance(1000);
        assert_eq!(seen.borrow().len(), 1);
        assert_eq!(scheduler.pending(), 0);
    }

    #[test]
    fn dropping_the_token_cancels_the_timeout() {
        let scheduler = ManualScheduler::new();
        let seen = log();
        let sink = Rc::clone(&seen);
        let token = scheduler.after(10, Box::new(move || sink.borrow_mut().push("fired".into())));
        drop(token);
        scheduler.advance(50);
        assert!(seen.borrow().is_empty());
        assert_eq!(scheduler.pending(), 0);
    }

    #[test]
    fn an_interval_runs_for_every_period_that_advance_covers() {
        let scheduler = ManualScheduler::new();
        let count = Rc::new(Cell::new(0u32));
        let counter = Rc::clone(&count);
        let token = scheduler.every(1000, Box::new(move || counter.set(counter.get() + 1)));
        scheduler.advance(3500);
        assert_eq!(count.get(), 3);
        scheduler.advance(500);
        assert_eq!(count.get(), 4);
        drop(token);
        scheduler.advance(5000);
        assert_eq!(count.get(), 4);
    }

    #[test]
    fn tasks_that_fall_due_together_run_in_the_order_they_were_made() {
        let scheduler = ManualScheduler::new();
        let seen = log();
        let first = Rc::clone(&seen);
        let second = Rc::clone(&seen);
        let third = Rc::clone(&seen);
        let _a = scheduler.after(20, Box::new(move || first.borrow_mut().push("a".into())));
        let _b = scheduler.after(10, Box::new(move || second.borrow_mut().push("b".into())));
        let _c = scheduler.after(20, Box::new(move || third.borrow_mut().push("c".into())));
        scheduler.advance(20);
        assert_eq!(*seen.borrow(), ["b", "a", "c"]);
    }

    #[test]
    fn a_task_may_schedule_another_while_it_runs() {
        let scheduler = ManualScheduler::new();
        let seen = log();
        let inner_scheduler = scheduler.clone();
        let sink = Rc::clone(&seen);
        let kept: Rc<RefCell<Vec<TimerToken>>> = Rc::default();
        let keep = Rc::clone(&kept);
        let _outer = scheduler.after(
            10,
            Box::new(move || {
                sink.borrow_mut().push("outer".into());
                let inner_sink = Rc::clone(&sink);
                keep.borrow_mut().push(inner_scheduler.after(
                    5,
                    Box::new(move || inner_sink.borrow_mut().push("inner".into())),
                ));
            }),
        );
        scheduler.advance(14);
        assert_eq!(*seen.borrow(), ["outer"]);
        scheduler.advance(1);
        assert_eq!(*seen.borrow(), ["outer", "inner"]);
    }

    #[test]
    fn a_frame_comes_16_ms_after_the_call_and_can_be_cancelled() {
        let scheduler = ManualScheduler::new();
        let seen = log();
        let sink = Rc::clone(&seen);
        let _frame = scheduler.next_frame(Box::new(move || sink.borrow_mut().push("frame".into())));
        scheduler.advance(15);
        assert!(seen.borrow().is_empty());
        scheduler.advance(1);
        assert_eq!(*seen.borrow(), ["frame"]);

        let sink = Rc::clone(&seen);
        let cancelled =
            scheduler.next_frame(Box::new(move || sink.borrow_mut().push("never".into())));
        drop(cancelled);
        scheduler.advance(100);
        assert_eq!(*seen.borrow(), ["frame"]);
    }

    #[test]
    fn an_interval_that_cancels_itself_does_not_run_again() {
        let scheduler = ManualScheduler::new();
        let count = Rc::new(Cell::new(0u32));
        let counter = Rc::clone(&count);
        let slot: Rc<RefCell<Option<TimerToken>>> = Rc::default();
        let own = Rc::clone(&slot);
        let token = scheduler.every(
            10,
            Box::new(move || {
                counter.set(counter.get() + 1);
                own.borrow_mut().take();
            }),
        );
        *slot.borrow_mut() = Some(token);
        scheduler.advance(100);
        assert_eq!(count.get(), 1);
    }
}

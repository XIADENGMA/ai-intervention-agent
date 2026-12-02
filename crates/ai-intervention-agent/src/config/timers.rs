//! One-shot timers. The delayed save of the manager runs on one, and a test that holds the
//! timers by hand decides when it fires. This is `threading.Timer` of the Python code.

use std::io;
use std::sync::{Arc, Condvar, Mutex, MutexGuard};
use std::time::Duration;

/// What a timer runs.
pub type Job = Box<dyn FnOnce() + Send + 'static>;

fn locked<T>(mutex: &Mutex<T>) -> MutexGuard<'_, T> {
    mutex.lock().unwrap_or_else(|e| e.into_inner())
}

#[derive(Default)]
struct Cancel {
    called_off: Mutex<bool>,
    wake: Condvar,
}

/// A timer that was started. Calling it off after it ran does nothing.
#[derive(Clone, Default)]
pub struct TimerHandle {
    cancel: Arc<Cancel>,
}

impl TimerHandle {
    pub fn cancel(&self) {
        *locked(&self.cancel.called_off) = true;
        self.cancel.wake.notify_all();
    }

    pub fn is_cancelled(&self) -> bool {
        *locked(&self.cancel.called_off)
    }
}

pub trait Timers: Send + Sync {
    /// Run `job` once after `delay`, unless the handle is cancelled first.
    fn after(&self, delay: Duration, job: Job) -> io::Result<TimerHandle>;
}

/// A thread per timer, as `threading.Timer` does it. The thread does not keep the process
/// alive: it only sleeps, and the work it would do is done by the shutdown flush.
#[derive(Debug, Default, Clone, Copy)]
pub struct ThreadTimers;

impl Timers for ThreadTimers {
    fn after(&self, delay: Duration, job: Job) -> io::Result<TimerHandle> {
        let handle = TimerHandle::default();
        let waiter = handle.clone();
        std::thread::Builder::new()
            .name("ConfigSaveTimer".to_owned())
            .spawn(move || {
                let guard = locked(&waiter.cancel.called_off);
                let (guard, _) = waiter
                    .cancel
                    .wake
                    .wait_timeout_while(guard, delay, |called_off| !*called_off)
                    .unwrap_or_else(|e| e.into_inner());
                let called_off = *guard;
                drop(guard);
                if !called_off {
                    job();
                }
            })?;
        Ok(handle)
    }
}

struct Scheduled {
    delay: Duration,
    job: Job,
    handle: TimerHandle,
}

/// Timers that wait for the test to fire them.
#[derive(Default)]
pub struct ManualTimers {
    scheduled: Mutex<Vec<Scheduled>>,
}

impl ManualTimers {
    pub fn new() -> Self {
        Self::default()
    }

    /// The delays of the timers that are still waiting, oldest first.
    pub fn pending_delays(&self) -> Vec<Duration> {
        locked(&self.scheduled)
            .iter()
            .filter(|timer| !timer.handle.is_cancelled())
            .map(|timer| timer.delay)
            .collect()
    }

    /// Run the oldest timer that was not called off. `false` when none waits.
    pub fn fire_next(&self) -> bool {
        let next = {
            let mut scheduled = locked(&self.scheduled);
            scheduled.retain(|timer| !timer.handle.is_cancelled());
            if scheduled.is_empty() {
                None
            } else {
                Some(scheduled.remove(0))
            }
        };
        match next {
            Some(timer) => {
                (timer.job)();
                true
            }
            None => false,
        }
    }
}

impl Timers for ManualTimers {
    fn after(&self, delay: Duration, job: Job) -> io::Result<TimerHandle> {
        let handle = TimerHandle::default();
        locked(&self.scheduled).push(Scheduled {
            delay,
            job,
            handle: handle.clone(),
        });
        Ok(handle)
    }
}

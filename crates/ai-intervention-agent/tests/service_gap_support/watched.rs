//! A spawner that writes down what happens to the processes it starts.
//!
//! The Python tests give the manager a `MagicMock` as its process and assert on the calls:
//! `terminate`, `kill`, and `stdout.close`. A process of this port is a trait object, so the same
//! facts are read from a wrapper. `terminate` and `kill` are counted. The drop of the wrapper
//! stands for the closing of the pipes, because the pipes belong to the process object and close
//! with it.

use std::io;
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
use std::sync::{Arc, Mutex};

use ai_intervention_agent::service::spawn::{ChildProcess, Launch, Spawner};

use crate::service_support::locked;

/// What happened to one process.
#[derive(Default)]
pub struct Fate {
    terminated: AtomicUsize,
    killed: AtomicUsize,
    dropped: AtomicBool,
}

impl Fate {
    /// How many times the provider asked the process to end (`process.terminate`).
    pub fn terminations(&self) -> usize {
        self.terminated.load(Ordering::SeqCst)
    }

    /// How many times the provider killed the process (`process.kill`).
    pub fn kills(&self) -> usize {
        self.killed.load(Ordering::SeqCst)
    }

    /// Did the provider let go of the process object?
    pub fn is_dropped(&self) -> bool {
        self.dropped.load(Ordering::SeqCst)
    }
}

/// Starts processes with another spawner and keeps a [`Fate`] for each.
pub struct Watched {
    inner: Arc<dyn Spawner>,
    fates: Mutex<Vec<Arc<Fate>>>,
}

impl Watched {
    pub fn around(inner: Arc<dyn Spawner>) -> Arc<Self> {
        Arc::new(Self {
            inner,
            fates: Mutex::new(Vec::new()),
        })
    }

    /// The fates of the processes that were started, in order.
    pub fn fates(&self) -> Vec<Arc<Fate>> {
        locked(&self.fates).clone()
    }
}

impl Spawner for Watched {
    fn spawn(&self, launch: Launch) -> io::Result<Box<dyn ChildProcess>> {
        let child = self.inner.spawn(launch)?;
        let fate = Arc::new(Fate::default());
        locked(&self.fates).push(Arc::clone(&fate));
        Ok(Box::new(Seen { child, fate }))
    }
}

struct Seen {
    child: Box<dyn ChildProcess>,
    fate: Arc<Fate>,
}

impl ChildProcess for Seen {
    fn id(&self) -> u32 {
        self.child.id()
    }

    fn poll(&mut self) -> io::Result<Option<i32>> {
        self.child.poll()
    }

    fn terminate(&mut self) -> io::Result<()> {
        self.fate.terminated.fetch_add(1, Ordering::SeqCst);
        self.child.terminate()
    }

    fn kill(&mut self) -> io::Result<()> {
        self.fate.killed.fetch_add(1, Ordering::SeqCst);
        self.child.kill()
    }
}

impl Drop for Seen {
    fn drop(&mut self) {
        self.fate.dropped.store(true, Ordering::SeqCst);
    }
}

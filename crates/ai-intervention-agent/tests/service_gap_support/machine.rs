//! A computer on which a start takes time: the process is made after a delay, and the Web UI that
//! it runs listens a while after that.
//!
//! This is the `_Machine` of `tests/test_web_ui_cold_start_race_r774.py`. It lets calls that come
//! at the same time overlap, which a spawner that answers at once does not.

use std::io;
use std::sync::atomic::{AtomicU32, Ordering};
use std::sync::{Arc, Mutex};
use std::time::Duration;

use ai_intervention_agent::service::spawn::{ChildProcess, Launch, Spawner};
use ai_intervention_agent::service::version::own_version;

use crate::service_support::locked;
use crate::service_support::world::{Launched, Web};

/// The pid of the first process. The nth one has `FIRST_PID + n`.
const FIRST_PID: u32 = 4242;

pub struct Machine {
    /// How long a start of a process takes (`popen_delay`).
    spawn_delay: Duration,
    /// How long after the start the Web UI listens (`bind_delay`).
    bind_delay: Duration,
    spawns: Mutex<Vec<Launched>>,
    /// The operating system error that the next starts fail with (`popen_error`).
    failure: Mutex<Option<i32>>,
    webs: Arc<Mutex<Vec<Arc<Web>>>>,
    count: AtomicU32,
}

impl Machine {
    pub fn new(spawn_delay: Duration, bind_delay: Duration) -> Arc<Self> {
        Arc::new(Self {
            spawn_delay,
            bind_delay,
            spawns: Mutex::new(Vec::new()),
            failure: Mutex::new(None),
            webs: Arc::new(Mutex::new(Vec::new())),
            count: AtomicU32::new(0),
        })
    }

    /// Make every start from now on fail with this error, or none.
    pub fn fail_with(&self, errno: Option<i32>) {
        *locked(&self.failure) = errno;
    }

    /// The processes that were made (`spawns`). A start that failed made none.
    pub fn spawns(&self) -> Vec<Launched> {
        locked(&self.spawns).clone()
    }

    /// The Web UIs that came up.
    pub fn webs(&self) -> Vec<Arc<Web>> {
        locked(&self.webs).clone()
    }

    pub fn end_the_web_uis(&self) {
        for web in self.webs() {
            web.stop(0);
        }
    }
}

/// A process that runs until it is told to end.
struct Alive {
    pid: u32,
    ended: Option<i32>,
}

impl ChildProcess for Alive {
    fn id(&self) -> u32 {
        self.pid
    }

    fn poll(&mut self) -> io::Result<Option<i32>> {
        Ok(self.ended)
    }

    fn terminate(&mut self) -> io::Result<()> {
        self.ended = Some(-15);
        Ok(())
    }

    fn kill(&mut self) -> io::Result<()> {
        self.ended = Some(-9);
        Ok(())
    }
}

impl Spawner for Machine {
    fn spawn(&self, launch: Launch) -> io::Result<Box<dyn ChildProcess>> {
        if let Some(errno) = *locked(&self.failure) {
            return Err(io::Error::from_raw_os_error(errno));
        }
        // The start blocks, as `Popen` does. The test runs on a runtime with several threads, so
        // a call that comes meanwhile is on another one.
        std::thread::sleep(self.spawn_delay);
        let launched = Launched {
            program: launch.program.clone(),
            args: launch
                .args
                .iter()
                .map(|arg| arg.to_string_lossy().into_owned())
                .collect(),
            env: Vec::new(),
            has_log: launch.log.is_some(),
            detach: launch.detach,
        };
        let port = launched
            .flag("--port")
            .and_then(|text| text.parse::<u16>().ok())
            .expect("a --port flag");
        let pid = {
            let mut spawns = locked(&self.spawns);
            spawns.push(launched);
            FIRST_PID + self.count.fetch_add(1, Ordering::SeqCst) + 1
        };
        let webs = Arc::clone(&self.webs);
        let bind_delay = self.bind_delay;
        std::thread::spawn(move || {
            std::thread::sleep(bind_delay);
            if let Ok(web) = Web::start(port, Some(own_version()), true) {
                locked(&webs).push(web);
            }
        });
        Ok(Box::new(Alive { pid, ended: None }))
    }
}

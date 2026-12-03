//! A "Web UI" whose process is a real process of the operating system.
//!
//! `TestWithARealProcess` of `tests/test_web_ui_stays_while_in_use.py` registers a process that
//! really runs (`sleep`) under the name of the Web UI. It then asks `poll()` whether the manager
//! left the process alone or stopped it, so that "left running" is not a mock that was not
//! called. The provider here starts what its spawner gives it, so this spawner starts the real
//! process, and a fake Web UI answers on the port beside it. A signal for the process ends the
//! fake too, as the end of a real Web UI frees its port.

use std::ffi::OsString;
use std::io;
use std::path::PathBuf;
use std::sync::{Arc, Mutex};

use ai_intervention_agent::service::spawn::{ChildProcess, Launch, OsSpawner, Spawner};

use crate::service_support::locked;
use crate::service_support::world::FakeSpawner;

/// A real process that the test and the provider both hold.
pub type Real = Arc<Mutex<Box<dyn ChildProcess>>>;

/// How long the real process lives when nobody ends it. The test ends it long before.
const SLEEP_SECONDS: &str = "60";

pub struct Sleepers {
    fake: Arc<FakeSpawner>,
    real: Mutex<Vec<Real>>,
}

impl Sleepers {
    /// `fake` plays the Web UI that listens on the port.
    pub fn beside(fake: &Arc<FakeSpawner>) -> Arc<Self> {
        Arc::new(Self {
            fake: Arc::clone(fake),
            real: Mutex::new(Vec::new()),
        })
    }

    /// The real processes that were started, in order.
    pub fn started(&self) -> Vec<Real> {
        locked(&self.real).clone()
    }
}

impl Spawner for Sleepers {
    fn spawn(&self, launch: Launch) -> io::Result<Box<dyn ChildProcess>> {
        let web = self.fake.spawn(Launch {
            program: launch.program.clone(),
            args: launch.args.clone(),
            env: launch.env.clone(),
            log: None,
            detach: launch.detach,
        })?;
        let real = OsSpawner.spawn(Launch {
            program: PathBuf::from("/bin/sleep"),
            args: vec![OsString::from(SLEEP_SECONDS)],
            env: Vec::new(),
            log: None,
            detach: launch.detach,
        })?;
        let real: Real = Arc::new(Mutex::new(real));
        locked(&self.real).push(Arc::clone(&real));
        Ok(Box::new(Sleeper { real, web }))
    }
}

impl Drop for Sleepers {
    /// A test that failed halfway leaves no `sleep` behind.
    fn drop(&mut self) {
        for real in locked(&self.real).iter() {
            let mut process = locked(real);
            let _ = process.kill();
            let _ = process.poll();
        }
    }
}

struct Sleeper {
    real: Real,
    web: Box<dyn ChildProcess>,
}

impl ChildProcess for Sleeper {
    fn id(&self) -> u32 {
        locked(&self.real).id()
    }

    fn poll(&mut self) -> io::Result<Option<i32>> {
        locked(&self.real).poll()
    }

    fn terminate(&mut self) -> io::Result<()> {
        self.web.terminate()?;
        locked(&self.real).terminate()
    }

    fn kill(&mut self) -> io::Result<()> {
        self.web.kill()?;
        locked(&self.real).kill()
    }
}

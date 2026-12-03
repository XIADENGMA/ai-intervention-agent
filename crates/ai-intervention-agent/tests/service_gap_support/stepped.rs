//! A process whose looks answer from a list, and a Web UI that comes up at a chosen look.
//!
//! The Python tests give `Popen` a mock whose `poll` answers from a list, one value for each call
//! with the last one repeating, and give `health_check_service` a list of its own. Here the answers
//! to `poll` come from the list. A health check is a real request, so a Web UI that answers from
//! some round on is a real server that starts listening just before the look that the test names.
//! The looks are kept with their times, so that a test can tell the pauses between the rounds.

use std::io;
use std::sync::atomic::{AtomicU16, Ordering};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use ai_intervention_agent::service::spawn::{ChildProcess, Launch, Spawner};
use ai_intervention_agent::service::version::own_version;

use crate::service_support::locked;
use crate::service_support::world::{Launched, Web};

/// The pid of the process that it starts.
const PID: u32 = 4242;

struct Shared {
    /// What the nth look answers. The last answer stays.
    answers: Vec<Option<i32>>,
    /// The look before which a Web UI starts to listen on the port of the command line.
    web_at: Option<usize>,
    port: AtomicU16,
    looks: Mutex<Vec<Instant>>,
    launched: Mutex<Vec<Launched>>,
    webs: Mutex<Vec<Arc<Web>>>,
}

impl Shared {
    /// Note a look, and answer it.
    fn look(&self, ended: Option<i32>) -> Option<i32> {
        let index = {
            let mut looks = locked(&self.looks);
            looks.push(Instant::now());
            looks.len() - 1
        };
        if self.web_at == Some(index) {
            self.serve();
        }
        ended.or(self.answers[index.min(self.answers.len() - 1)])
    }

    fn serve(&self) {
        let port = self.port.load(Ordering::SeqCst);
        if let Ok(web) = Web::start(port, Some(own_version()), true) {
            locked(&self.webs).push(web);
        }
    }
}

pub struct Stepped {
    shared: Arc<Shared>,
}

impl Stepped {
    /// A spawner whose process answers `answers` to the looks, and that starts a Web UI before the
    /// look `web_at` when there is one. The first look is the number 0.
    pub fn new(answers: &[Option<i32>], web_at: Option<usize>) -> Arc<Self> {
        assert!(!answers.is_empty(), "a process answers its first look");
        Arc::new(Self {
            shared: Arc::new(Shared {
                answers: answers.to_vec(),
                web_at,
                port: AtomicU16::new(0),
                looks: Mutex::new(Vec::new()),
                launched: Mutex::new(Vec::new()),
                webs: Mutex::new(Vec::new()),
            }),
        })
    }

    /// When each look happened, in order. A start that fails looks once more, to see whether the
    /// process is still there before it ends it.
    pub fn looks(&self) -> Vec<Instant> {
        locked(&self.shared.looks).clone()
    }

    /// How many pauses of at least `pause` lay between two looks, and between the last look and
    /// `end` when it is given. A start that sleeps between two rounds shows as one of them. A
    /// start that finds the Web UI after its last sleep ends without another look, so its end
    /// closes that pause. The pause is the sleep of the Python code, and the Python tests count
    /// the calls of the patched `time.sleep`.
    pub fn pauses(&self, pause: Duration, end: Option<Instant>) -> usize {
        let looks = self.looks();
        let between = looks
            .windows(2)
            .filter(|pair| pair[1].duration_since(pair[0]) >= pause)
            .count();
        let after = match (looks.last(), end) {
            (Some(last), Some(end)) => usize::from(end.duration_since(*last) >= pause),
            _ => 0,
        };
        between + after
    }

    pub fn launched(&self) -> Vec<Launched> {
        locked(&self.shared.launched).clone()
    }

    /// The Web UIs that it started, to end them at the end of a test.
    pub fn webs(&self) -> Vec<Arc<Web>> {
        locked(&self.shared.webs).clone()
    }

    /// End the Web UIs that it started.
    pub fn end_the_web_uis(&self) {
        for web in self.webs() {
            web.stop(0);
        }
    }
}

struct SteppedChild {
    owner: Arc<Shared>,
    /// Set by `terminate` and `kill`: the process is over from then on.
    ended: Option<i32>,
}

impl ChildProcess for SteppedChild {
    fn id(&self) -> u32 {
        PID
    }

    fn poll(&mut self) -> io::Result<Option<i32>> {
        Ok(self.owner.look(self.ended))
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

impl Spawner for Stepped {
    fn spawn(&self, launch: Launch) -> io::Result<Box<dyn ChildProcess>> {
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
        self.shared.port.store(port, Ordering::SeqCst);
        locked(&self.shared.launched).push(launched);
        Ok(Box::new(SteppedChild {
            owner: Arc::clone(&self.shared),
            ended: None,
        }))
    }
}

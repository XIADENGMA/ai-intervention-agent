//! A Web UI that no operating system knows, and a way to start it.
//!
//! [`Web`] answers the routes that the service manager uses (health, tasks, leases and close) and
//! keeps what it was asked. It runs on a runtime of its own in its own thread, so that stopping
//! it closes the port and every connection, as the end of a process does. [`FakeSpawner`] turns a
//! command line of the manager into one of these, or into a process that ends at once, never
//! listens or cannot be started.

use std::collections::{HashSet, VecDeque};
use std::io;
use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, AtomicI32, AtomicU32, AtomicUsize, Ordering};
use std::sync::{Arc, Mutex};
use std::time::Duration;

use ai_intervention_agent::service::spawn::{ChildProcess, Detach, Launch, Spawner};
use ai_intervention_agent::service::version::own_version;
use axum::extract::State;
use axum::http::StatusCode;
use axum::routing::{get, post};
use axum::{Json, Router};
use serde_json::{Value, json};
use tokio::sync::oneshot;

use super::locked;

#[path = "../ports/mod.rs"]
mod ports;

/// What `exit` holds while the Web UI runs.
const RUNNING: i32 = i32::MIN;

/// What a fake Web UI keeps and what the test can set.
pub struct Web {
    pub port: u16,
    /// The version that `/api/health` reports, or none at all.
    pub version: Mutex<Option<String>>,
    /// How many tasks `/api/tasks` lists.
    pub open_tasks: AtomicUsize,
    /// Does `/api/close` answer yes?
    pub accept_close: AtomicBool,
    /// Does it then end, as the real one does?
    pub exit_on_close: AtomicBool,
    /// Does the last release of a lease end it, as `--exit-when-unused` does?
    pub exit_when_unused: AtomicBool,
    holders: Mutex<HashSet<String>>,
    requests: Mutex<Vec<String>>,
    stop: Mutex<Option<oneshot::Sender<i32>>>,
    exit: AtomicI32,
}

impl Web {
    /// Listen on `port`. Fails when the port is taken.
    pub fn start(
        port: u16,
        version: Option<&str>,
        exit_when_unused: bool,
    ) -> io::Result<Arc<Self>> {
        let listener = std::net::TcpListener::bind(("127.0.0.1", port))?;
        listener.set_nonblocking(true)?;
        let (stop, stopped) = oneshot::channel::<i32>();
        let web = Arc::new(Self {
            port: listener.local_addr()?.port(),
            version: Mutex::new(version.map(str::to_owned)),
            open_tasks: AtomicUsize::new(0),
            accept_close: AtomicBool::new(true),
            exit_on_close: AtomicBool::new(true),
            exit_when_unused: AtomicBool::new(exit_when_unused),
            holders: Mutex::new(HashSet::new()),
            requests: Mutex::new(Vec::new()),
            stop: Mutex::new(Some(stop)),
            exit: AtomicI32::new(RUNNING),
        });
        let shared = Arc::clone(&web);
        std::thread::spawn(move || {
            let runtime = tokio::runtime::Builder::new_multi_thread()
                .worker_threads(1)
                .enable_all()
                .build()
                .expect("runtime of the fake web ui");
            let code = runtime.block_on(async {
                let listener = tokio::net::TcpListener::from_std(listener).expect("listener");
                let router = Router::new()
                    .route("/api/health", get(health))
                    .route("/api/tasks", get(tasks))
                    .route("/api/lease", post(lease))
                    .route("/api/lease/release", post(release))
                    .route("/api/close", post(close))
                    .with_state(Arc::clone(&shared));
                tokio::select! {
                    _ = axum::serve(listener, router) => 0,
                    code = stopped => code.unwrap_or(0),
                }
            });
            // Dropping the runtime ends the connections that are still open.
            runtime.shutdown_background();
            shared.exit.store(code, Ordering::SeqCst);
        });
        Ok(web)
    }

    /// End it with this exit code, as a signal or its own decision would.
    pub fn stop(&self, code: i32) {
        if let Some(stop) = locked(&self.stop).take() {
            let _ = stop.send(code);
        }
    }

    /// The exit code, once it ended.
    pub fn exited(&self) -> Option<i32> {
        match self.exit.load(Ordering::SeqCst) {
            RUNNING => None,
            code => Some(code),
        }
    }

    /// The requests that reached it, as `METHOD /path`.
    pub fn requests(&self) -> Vec<String> {
        locked(&self.requests).clone()
    }

    pub fn count(&self, request: &str) -> usize {
        self.requests()
            .iter()
            .filter(|seen| seen.as_str() == request)
            .count()
    }

    /// The holders of a lease now.
    pub fn leases(&self) -> usize {
        locked(&self.holders).len()
    }

    fn note(&self, request: &str) {
        locked(&self.requests).push(request.to_owned());
    }

    /// Stop soon, after the answer that asked for it went out.
    fn stop_soon(self: &Arc<Self>) {
        let web = Arc::clone(self);
        tokio::spawn(async move {
            tokio::time::sleep(Duration::from_millis(30)).await;
            web.stop(0);
        });
    }
}

async fn health(State(web): State<Arc<Web>>) -> Json<Value> {
    web.note("GET /api/health");
    let mut body = json!({"status": "ok"});
    if let Some(version) = locked(&web.version).clone() {
        body["version"] = json!(version);
    }
    Json(body)
}

async fn tasks(State(web): State<Arc<Web>>) -> Json<Value> {
    web.note("GET /api/tasks");
    let open = web.open_tasks.load(Ordering::SeqCst);
    let list: Vec<Value> = (0..open)
        .map(|n| json!({"task_id": format!("t{n}")}))
        .collect();
    Json(json!({
        "success": true,
        "tasks": list,
        "stats": {"total": open, "pending": open, "active": 0, "completed": 0},
    }))
}

fn holder_of(body: &str) -> String {
    serde_json::from_str::<Value>(body)
        .ok()
        .and_then(|value| {
            value
                .get("holder")
                .and_then(Value::as_str)
                .map(str::to_owned)
        })
        .unwrap_or_default()
}

async fn lease(State(web): State<Arc<Web>>, body: String) -> Json<Value> {
    web.note("POST /api/lease");
    let mut holders = locked(&web.holders);
    holders.insert(holder_of(&body));
    Json(json!({"status": "ok", "leases": holders.len(), "exiting": false}))
}

async fn release(State(web): State<Arc<Web>>, body: String) -> Json<Value> {
    web.note("POST /api/lease/release");
    let left = {
        let mut holders = locked(&web.holders);
        holders.remove(&holder_of(&body));
        holders.len()
    };
    let exiting = left == 0 && web.exit_when_unused.load(Ordering::SeqCst);
    if exiting {
        web.stop_soon();
    }
    Json(json!({"status": "ok", "leases": left, "exiting": exiting}))
}

async fn close(State(web): State<Arc<Web>>) -> (StatusCode, Json<Value>) {
    web.note("POST /api/close");
    if web.accept_close.load(Ordering::SeqCst) {
        if web.exit_on_close.load(Ordering::SeqCst) {
            web.stop_soon();
        }
        (StatusCode::OK, Json(json!({"status": "success"})))
    } else {
        (StatusCode::FORBIDDEN, Json(json!({"status": "error"})))
    }
}

// ----------------------------------------------------------------------------------- spawning

/// What a started "process" does.
#[derive(Clone, Debug)]
pub enum Script {
    /// A Web UI on the port of the command line.
    Serve {
        version: Option<String>,
        exit_when_unused: bool,
    },
    /// A process that ends at once with this code.
    Exit(i32),
    /// A process that never listens. `term_ends_it` says whether SIGTERM ends it.
    Hang { term_ends_it: bool },
    /// The start itself fails with this operating system error.
    Fail(i32),
    /// The start fails, but a Web UI of another MCP process came up in the meantime.
    FailAfterServing(i32),
    /// A process that ends with this code, and a Web UI of another MCP process comes up when it
    /// is first asked whether it ended.
    ServeAfterFirstPoll(i32),
}

impl Script {
    pub fn serve(version: &str) -> Self {
        Self::Serve {
            version: Some(version.to_owned()),
            exit_when_unused: true,
        }
    }
}

/// A command line that the manager built.
#[derive(Clone, Debug)]
pub struct Launched {
    pub program: PathBuf,
    pub args: Vec<String>,
    pub env: Vec<(String, String)>,
    pub has_log: bool,
    pub detach: Detach,
}

impl Launched {
    /// The value after a flag.
    pub fn flag(&self, name: &str) -> Option<&str> {
        let at = self.args.iter().position(|arg| arg == name)?;
        self.args.get(at + 1).map(String::as_str)
    }
}

/// Starts the scripts in order, and then the fallback.
pub struct FakeSpawner {
    scripts: Mutex<VecDeque<Script>>,
    fallback: Script,
    launched: Mutex<Vec<Launched>>,
    webs: Arc<Mutex<Vec<Arc<Web>>>>,
    next_pid: AtomicU32,
}

impl FakeSpawner {
    pub fn new(fallback: Script) -> Arc<Self> {
        Arc::new(Self {
            scripts: Mutex::new(VecDeque::new()),
            fallback,
            launched: Mutex::new(Vec::new()),
            webs: Arc::new(Mutex::new(Vec::new())),
            next_pid: AtomicU32::new(40_000),
        })
    }

    pub fn then(self: &Arc<Self>, script: Script) -> Arc<Self> {
        locked(&self.scripts).push_back(script);
        Arc::clone(self)
    }

    pub fn launched(&self) -> Vec<Launched> {
        locked(&self.launched).clone()
    }

    /// The Web UIs that it started, in order.
    pub fn webs(&self) -> Vec<Arc<Web>> {
        locked(&self.webs).clone()
    }
}

enum Kind {
    Web(Arc<Web>),
    Over(i32),
    Late {
        port: u16,
        code: i32,
        web: Mutex<Option<Arc<Web>>>,
        webs: Arc<Mutex<Vec<Arc<Web>>>>,
    },
    Hang {
        term_ends_it: bool,
        exit: AtomicI32,
    },
}

struct FakeChild {
    pid: u32,
    kind: Kind,
}

impl ChildProcess for FakeChild {
    fn id(&self) -> u32 {
        self.pid
    }

    fn poll(&mut self) -> io::Result<Option<i32>> {
        Ok(match &self.kind {
            Kind::Web(web) => web.exited(),
            Kind::Over(code) => Some(*code),
            Kind::Late {
                port,
                code,
                web,
                webs,
            } => {
                let mut started = locked(web);
                if started.is_none()
                    && let Ok(fresh) = Web::start(*port, Some(own_version()), true)
                {
                    locked(webs).push(Arc::clone(&fresh));
                    *started = Some(fresh);
                }
                Some(*code)
            }
            Kind::Hang { exit, .. } => match exit.load(Ordering::SeqCst) {
                RUNNING => None,
                code => Some(code),
            },
        })
    }

    fn terminate(&mut self) -> io::Result<()> {
        match &self.kind {
            Kind::Web(web) => web.stop(-15),
            Kind::Hang { term_ends_it, exit } if *term_ends_it => {
                exit.store(-15, Ordering::SeqCst);
            }
            Kind::Hang { .. } | Kind::Over(_) | Kind::Late { .. } => {}
        }
        Ok(())
    }

    fn kill(&mut self) -> io::Result<()> {
        match &self.kind {
            Kind::Web(web) => web.stop(-9),
            Kind::Hang { exit, .. } => exit.store(-9, Ordering::SeqCst),
            Kind::Over(_) | Kind::Late { .. } => {}
        }
        Ok(())
    }
}

impl Spawner for FakeSpawner {
    fn spawn(&self, launch: Launch) -> io::Result<Box<dyn ChildProcess>> {
        let launched = Launched {
            program: launch.program.clone(),
            args: launch
                .args
                .iter()
                .map(|arg| arg.to_string_lossy().into_owned())
                .collect(),
            env: launch
                .env
                .iter()
                .map(|(key, value)| {
                    (
                        key.to_string_lossy().into_owned(),
                        value.to_string_lossy().into_owned(),
                    )
                })
                .collect(),
            has_log: launch.log.is_some(),
            detach: launch.detach,
        };
        locked(&self.launched).push(launched.clone());
        let script = locked(&self.scripts)
            .pop_front()
            .unwrap_or_else(|| self.fallback.clone());
        let pid = self.next_pid.fetch_add(1, Ordering::SeqCst);
        let kind = match script {
            Script::Fail(errno) => return Err(io::Error::from_raw_os_error(errno)),
            Script::FailAfterServing(errno) => {
                let port = port_of(&launched);
                if let Ok(web) = Web::start(port, Some(own_version()), true) {
                    locked(&self.webs).push(web);
                }
                return Err(io::Error::from_raw_os_error(errno));
            }
            Script::ServeAfterFirstPoll(code) => Kind::Late {
                port: port_of(&launched),
                code,
                web: Mutex::new(None),
                webs: Arc::clone(&self.webs),
            },
            Script::Exit(code) => Kind::Over(code),
            Script::Hang { term_ends_it } => Kind::Hang {
                term_ends_it,
                exit: AtomicI32::new(RUNNING),
            },
            Script::Serve {
                version,
                exit_when_unused,
            } => {
                match Web::start(port_of(&launched), version.as_deref(), exit_when_unused) {
                    Ok(web) => {
                        locked(&self.webs).push(Arc::clone(&web));
                        Kind::Web(web)
                    }
                    // A Web UI that cannot bind its port ends with an error, as the real one does.
                    Err(_) => Kind::Over(1),
                }
            }
        };
        Ok(Box::new(FakeChild { pid, kind }))
    }
}

fn port_of(launched: &Launched) -> u16 {
    launched
        .flag("--port")
        .and_then(|text| text.parse().ok())
        .expect("a --port flag")
}

/// A free port on this computer. `ports` explains why it is not a `bind("127.0.0.1:0")` that is
/// dropped.
pub fn free_port() -> u16 {
    ports::free_port()
}

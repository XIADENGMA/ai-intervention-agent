//! `contract/vectors/service_web_lease.json.gz`: the lease book and the watcher that ends an unused
//! Web UI.
//!
//! A script of calls runs on a book whose clock the script sets, so nothing waits. A watch runs
//! `watch_until_unused` over a world where each wait is one tick: the world moves the clock, the
//! leases and the answers of the callback by tick. The recorder ran the same scripts through
//! Python.

use std::future::Future;
use std::sync::{Arc, Mutex, MutexGuard};

use ai_intervention_agent::clock::Clock;
use ai_intervention_agent::constants::{
    WEB_UI_EXIT_GRACE_SECONDS, WEB_UI_LEASE_TTL_SECONDS, WEB_UI_STARTUP_GRACE_SECONDS,
};
use ai_intervention_agent::service::mdns::Stop;
use ai_intervention_agent::web::lease::{
    CHECK_INTERVAL_SECONDS, FROZEN_GAP_SECONDS, Graces, LeaseBook, MAX_LEASES, Release,
    TooManyLeases, is_holder_name, watch_until_unused,
};
use aiia_contract::vectors::{self, Replay};
use serde_json::{Value, json};

fn load() -> Value {
    vectors::load("service_web_lease").expect("load the service_web_lease vectors")
}

fn list<'a>(data: &'a Value, key: &str) -> &'a [Value] {
    data[key].as_array().expect("a list of cases")
}

fn text(value: &Value) -> &str {
    value.as_str().expect("a string")
}

fn number(value: &Value) -> f64 {
    value.as_f64().expect("a number")
}

/// A clock that a script sets. The book never moves it.
struct SetClock(Mutex<f64>);

impl SetClock {
    fn new(now: f64) -> Arc<Self> {
        Arc::new(Self(Mutex::new(now)))
    }

    fn read(&self) -> MutexGuard<'_, f64> {
        self.0.lock().expect("clock lock")
    }

    fn set(&self, now: f64) {
        *self.read() = now;
    }

    fn advance(&self, seconds: f64) {
        *self.read() += seconds;
    }

    fn now(&self) -> f64 {
        *self.read()
    }
}

impl Clock for SetClock {
    fn unix_seconds(&self) -> f64 {
        self.now()
    }

    fn monotonic_seconds(&self) -> f64 {
        self.now()
    }
}

#[test]
fn the_numbers_are_the_ones_of_python() {
    let data = load();
    let want = &data["constants"];
    let got = json!({
        "max_leases": MAX_LEASES,
        "check_interval": CHECK_INTERVAL_SECONDS,
        "frozen_gap": FROZEN_GAP_SECONDS,
        "ttl": WEB_UI_LEASE_TTL_SECONDS,
        "exit_grace": WEB_UI_EXIT_GRACE_SECONDS,
        "startup_grace": WEB_UI_STARTUP_GRACE_SECONDS,
    });
    for (name, value) in got.as_object().expect("an object") {
        assert_eq!(value, &want[name], "{name}");
    }
}

#[test]
fn a_text_is_a_holder_name_when_python_says_so() {
    let data = load();
    let mut replay = Replay::new();
    for case in list(&data, "holders") {
        let got = json!(is_holder_name(text(&case["text"])));
        replay.check("holder name", &case["text"], &got, &case["ok"]);
    }
    replay.finish("service_web_lease holders");
}

fn apply(book: &LeaseBook, call: &[Value]) -> Value {
    match text(&call[0]) {
        "renew" => match book.renew(text(&call[1])) {
            Ok(count) => json!(["ok", count]),
            Err(TooManyLeases) => json!(["full"]),
        },
        "release" => {
            let Release { was_alive, left } = book.release(text(&call[1]));
            json!([was_alive, left])
        }
        "live" => json!(book.live_count()),
        "forgive" => json!(book.forgive_a_frozen_gap()),
        "exit" => {
            let graces = if call.len() == 1 {
                Graces::default()
            } else {
                Graces {
                    exit: number(&call[1]),
                    startup: number(&call[2]),
                }
            };
            json!(book.should_exit(graces))
        }
        other => panic!("unknown call {other}"),
    }
}

#[test]
fn a_script_of_calls_gets_the_answers_of_python() {
    let data = load();
    let mut replay = Replay::new();
    for case in list(&data, "books") {
        let spec = &case["spec"];
        let clock = SetClock::new(number(&spec["start"]));
        let book = LeaseBook::with_ttl(clock.clone(), number(&spec["ttl"]));
        let mut answers = Vec::new();
        for step in spec["steps"].as_array().expect("steps") {
            let step = step.as_array().expect("a step");
            clock.set(number(&step[0]));
            answers.push(apply(&book, &step[1..]));
        }
        replay.check(
            &format!("book: {}", text(&spec["name"])),
            &spec["steps"],
            &json!(answers),
            &case["answers"],
        );
    }
    replay.finish("service_web_lease books");
}

struct Progress {
    tick: u64,
    calls: Vec<Value>,
}

/// The simulated computer: the clock, the book and the script of one watch.
#[derive(Clone)]
struct World {
    spec: Arc<Value>,
    clock: Arc<SetClock>,
    book: Arc<LeaseBook>,
    progress: Arc<Mutex<Progress>>,
}

impl World {
    fn new(spec: &Value) -> Self {
        let clock = SetClock::new(number(&spec["start"]));
        let book = Arc::new(LeaseBook::with_ttl(clock.clone(), number(&spec["ttl"])));
        Self {
            spec: Arc::new(spec.clone()),
            clock,
            book,
            progress: Arc::new(Mutex::new(Progress {
                tick: 0,
                calls: Vec::new(),
            })),
        }
    }

    fn progress(&self) -> MutexGuard<'_, Progress> {
        self.progress.lock().expect("progress lock")
    }

    fn act(&self, action: &Value) {
        match text(&action[0]) {
            "renew" => {
                // The script does not read the answer. A full book is a case of its own.
                let _ = self.book.renew(text(&action[1]));
            }
            "release" => {
                self.book.release(text(&action[1]));
            }
            "sleep" => self.clock.advance(number(&action[1])),
            other => panic!("unknown action {other}"),
        }
    }

    /// One tick: the watcher waits. `true` once the ticks of the world are used up.
    fn advance(&self, interval: f64) -> bool {
        let tick = {
            let mut progress = self.progress();
            progress.tick += 1;
            progress.tick
        };
        if tick > self.spec["ticks"].as_u64().expect("ticks") {
            return true;
        }
        for entry in self.spec["at"].as_array().expect("at") {
            if entry[0].as_u64() == Some(tick) {
                self.act(&entry[1]);
            }
        }
        self.clock.advance(interval);
        false
    }

    /// The callback of the watcher. `true` ends the watch.
    fn on_unused(&self) -> bool {
        let number = {
            let mut progress = self.progress();
            let entry = json!([progress.tick, self.clock.now()]);
            progress.calls.push(entry);
            progress.calls.len()
        };
        if let Some(actions) = self.spec["on_call"].get(number.to_string()) {
            for action in actions.as_array().expect("actions") {
                self.act(action);
            }
        }
        let answers = self.spec["answers"].as_array().expect("answers");
        match answers.get(number - 1).map_or("none", text) {
            "false" => false,
            "none" | "true" => true,
            other => panic!("unknown answer {other}"),
        }
    }
}

/// The stop of the watcher: every wait is one tick of the world.
struct Ticks(World);

impl Stop for Ticks {
    fn wait(&mut self, interval: f64) -> impl Future<Output = bool> + Send {
        let stopped = self.0.advance(interval);
        async move { stopped }
    }
}

#[tokio::test(flavor = "current_thread")]
async fn the_watcher_calls_back_like_python_in_every_world() {
    let data = load();
    let mut replay = Replay::new();
    for case in list(&data, "watches") {
        let spec = &case["spec"];
        let world = World::new(spec);
        for action in spec["setup"].as_array().expect("setup") {
            world.act(action);
        }
        let callback = world.clone();
        watch_until_unused(
            &world.book,
            &mut Ticks(world.clone()),
            move || callback.on_unused(),
            number(&spec["interval"]),
        )
        .await;

        let progress = world.progress();
        let got = json!({
            "calls": progress.calls,
            "ended_at": progress.tick,
            "now": world.clock.now(),
            "live": world.book.live_count(),
            "exit": world.book.should_exit(Graces::default()),
        });
        let want = json!({
            "calls": case["calls"],
            "ended_at": case["ended_at"],
            "now": case["now"],
            "live": case["live"],
            "exit": case["exit"],
        });
        replay.check(
            &format!("watch: {}", text(&spec["name"])),
            spec,
            &got,
            &want,
        );
    }
    replay.finish("service_web_lease watches");
}

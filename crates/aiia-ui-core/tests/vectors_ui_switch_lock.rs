//! Replays `contract/vectors/ui_switch_lock.json.gz`: the events, the lock state and the timers of
//! `switchTask` in the old page after every click, answer and span of time. Recorded by
//! `tools/golden/js/ui_switch_lock.mjs`.
//!
//! The machine owns no timer, so this test plays the part of the page: it keeps the timers that the
//! effects ask for, fires them in the order of the browser and writes the log lines that the
//! recorder wrote.

use aiia_contract::vectors::{self, Replay};
use aiia_ui_core::switch_lock::{
    ACTIVATE_TIMEOUT_MS, Effect, MAX_LOCK_MS, MIN_LOCK_MS, RECOVER_READ_DELAY_MS, SwitchLock,
};
use serde_json::{Value, json};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Kind {
    Cap(u64),
    Minimum(u64),
    Recover,
}

struct Timer {
    id: u64,
    ms: u32,
    due: u64,
    kind: Kind,
}

struct Request {
    seq: u64,
    task_id: String,
}

#[derive(Default)]
struct Page {
    lock: SwitchLock,
    now: u64,
    next_timer: u64,
    timers: Vec<Timer>,
    requests: Vec<Request>,
    active: Option<String>,
    log: Vec<String>,
}

impl Page {
    fn set_timer(&mut self, ms: u32, kind: Kind) {
        self.next_timer += 1;
        self.timers.push(Timer {
            id: self.next_timer,
            ms,
            due: self.now + u64::from(ms),
            kind,
        });
    }

    fn apply(&mut self, effects: Vec<Effect>) {
        for effect in effects {
            match effect {
                Effect::SetCap { seq } => self.set_timer(MAX_LOCK_MS, Kind::Cap(seq)),
                Effect::ClearCap { seq } => self.timers.retain(|t| t.kind != Kind::Cap(seq)),
                Effect::SetMinimum { seq } => self.set_timer(MIN_LOCK_MS, Kind::Minimum(seq)),
                Effect::ClearMinimum => self.timers.retain(|t| !matches!(t.kind, Kind::Minimum(_))),
                Effect::Started { task_id } => self.log.push(format!("taskSwitchStart:{task_id}")),
                Effect::Completed { task_id } => {
                    self.log.push(format!("taskSwitchComplete:{task_id}"));
                }
                Effect::SwitchFailed => self.log.push("status:error:status.switchFailed".into()),
                Effect::RecoverRead => self.set_timer(RECOVER_READ_DELAY_MS, Kind::Recover),
            }
        }
    }

    fn switch(&mut self, task_id: &str) {
        let (seq, effects) = self.lock.begin(task_id);
        self.apply(effects);
        self.active = Some(task_id.to_owned());
        self.log
            .push(format!("activate:{task_id}:POST:{ACTIVATE_TIMEOUT_MS}"));
        self.requests.push(Request {
            seq,
            task_id: task_id.to_owned(),
        });
    }

    fn answer(&mut self, n: usize, how: &str) {
        let (seq, task_id) = {
            let request = &self.requests[n];
            (request.seq, request.task_id.clone())
        };
        let effects =
            self.lock
                .activation_ended(seq, &task_id, how == "ok", self.active.as_deref());
        self.apply(effects);
    }

    fn advance(&mut self, ms: u64) {
        let target = self.now + ms;
        loop {
            let next = self
                .timers
                .iter()
                .filter(|t| t.due <= target)
                .min_by_key(|t| (t.due, t.id))
                .map(|t| (t.id, t.due, t.kind));
            let Some((id, due, kind)) = next else { break };
            self.now = self.now.max(due);
            self.timers.retain(|t| t.id != id);
            match kind {
                Kind::Cap(seq) => {
                    let effects = self.lock.cap_reached(seq);
                    self.apply(effects);
                }
                Kind::Minimum(seq) => {
                    let effects = self.lock.minimum_passed(seq);
                    self.apply(effects);
                }
                Kind::Recover => self.log.push("read:activate-failed".into()),
            }
        }
        self.now = target;
    }

    fn step(&mut self, op: &Value) -> Value {
        let before = self.log.len();
        match op["op"].as_str().expect("an op name") {
            "switch" => self.switch(op["id"].as_str().expect("a task id")),
            "answer" => self.answer(
                usize::try_from(op["n"].as_u64().expect("a request number")).expect("small"),
                op["how"].as_str().expect("an outcome"),
            ),
            "advance" => self.advance(op["ms"].as_u64().expect("a span")),
            other => panic!("unknown op {other}"),
        }
        json!({
            "switching": self.lock.is_switching(),
            "seq": self.lock.seq(),
            "active": self.active,
            "log": self.log[before..],
            "timers": self.timers.iter().map(|t| t.ms).collect::<Vec<_>>(),
        })
    }
}

#[test]
fn the_lock_opens_and_closes_like_in_the_old_page() {
    let vectors = vectors::load("ui_switch_lock").expect("the vectors are recorded");
    let mut replay = Replay::new();
    for scenario in vectors["scenarios"].as_array().expect("scenarios") {
        let mut page = Page::default();
        let steps: Vec<Value> = scenario["ops"]
            .as_array()
            .expect("ops")
            .iter()
            .map(|op| page.step(op))
            .collect();
        replay.check(
            "steps of a scenario",
            &json!({ "name": scenario["name"], "ops": scenario["ops"] }),
            &Value::Array(steps),
            &scenario["steps"],
        );
    }
    replay.finish("ui_switch_lock");
}

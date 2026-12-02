//! Plays recorded task queue scripts on the Rust queue.
//!
//! `tools/golden/vectors/_tasks_harness.py` plays a script on the Python `TaskQueue` and records
//! what a caller sees after each step. This module plays the same script on `TaskQueue` and
//! builds the same record. The three vector files of the queue share the format.

use std::collections::BTreeMap;
use std::fs;
use std::path::PathBuf;
use std::sync::Arc;

use ai_intervention_agent::clock::{Clock, ManualClock};
use ai_intervention_agent::constants::AUTO_RESUBMIT_TIMEOUT_DEFAULT;
use ai_intervention_agent::tasks::{ExtendLimits, NewTask, Task, TaskEvent, TaskQueue};
use aiia_contract::vectors::{self, Replay};
use aiia_types::PromptImage;
use base64::Engine;
use base64::engine::general_purpose::STANDARD;
use serde_json::{Map, Value, json};
use sha2::{Digest, Sha256};
use tempfile::TempDir;
use tokio::sync::broadcast::Receiver;
use tokio::sync::broadcast::error::TryRecvError;

const CLIP_ABOVE: usize = 4000;

/// Replays every scenario of the vector file `name` and compares each step with Python.
pub fn replay_scenarios(name: &str) {
    let data = vectors::load(name).expect("load vectors");
    let scenarios = data["scenarios"].as_array().expect("scenarios");
    let mut replay = Replay::new();
    for scenario in scenarios {
        let label = scenario["name"].as_str().expect("scenario name");
        let input = &scenario["input"];
        let want = &scenario["output"];
        let mut harness = Harness::new(input);
        replay.check(
            &format!("{label} after open"),
            &json!({"files": input["files"]}),
            &harness.opened(),
            &want["open"],
        );
        let steps = input["steps"].as_array().expect("steps");
        for (index, op) in steps.iter().enumerate() {
            let got = harness.step(op, index + 1 == steps.len());
            replay.check(
                &format!("{label} step {index} ({})", op["op"]),
                op,
                &got,
                &want["steps"][index],
            );
        }
    }
    replay.finish(name);
}

struct Harness {
    dir: TempDir,
    clock: Arc<ManualClock>,
    max_tasks: usize,
    persist: String,
    use_digest: bool,
    queue: TaskQueue,
    events: Receiver<TaskEvent>,
}

impl Harness {
    fn new(scenario: &Value) -> Self {
        let dir = tempfile::tempdir().expect("temp dir");
        if let Some(files) = scenario["files"].as_object() {
            for (name, text) in files {
                fs::write(dir.path().join(name), text.as_str().expect("file text"))
                    .expect("write file");
            }
        }
        if let Some(files) = scenario["files_b64"].as_object() {
            for (name, text) in files {
                let bytes = STANDARD
                    .decode(text.as_str().expect("file bytes"))
                    .expect("base64");
                fs::write(dir.path().join(name), bytes).expect("write file");
            }
        }
        let persist = scenario["persist"].as_str().unwrap_or("file").to_owned();
        if persist == "blocked" {
            fs::write(dir.path().join("blocker"), "a file in the way").expect("write blocker");
        }
        let clock = Arc::new(ManualClock::new(
            scenario["start"].as_f64().expect("start time"),
        ));
        let max_tasks = scenario["max_tasks"].as_u64().expect("max_tasks") as usize;
        let (queue, events) = open(&dir, max_tasks, &clock, &persist);
        Self {
            dir,
            clock,
            max_tasks,
            persist,
            use_digest: scenario["digest"].as_bool().unwrap_or(false),
            queue,
            events,
        }
    }

    /// The state right after the queue opened, and whether the queue persists.
    fn opened(&self) -> Value {
        let mut state = self.state();
        if let Value::Object(map) = &mut state {
            map.insert(
                "persisting".into(),
                json!(self.queue.persist_path().is_some()),
            );
        }
        state
    }

    fn step(&mut self, op: &Value, last: bool) -> Value {
        drain(&mut self.events);
        let ret = self.apply(op);
        let events: Vec<Value> = drain(&mut self.events)
            .iter()
            .map(TaskEvent::payload)
            .collect();
        let mut record = Map::new();
        record.insert("ret".into(), ret);
        record.insert("events".into(), Value::Array(events));
        let state = self.state();
        if self.use_digest {
            record.insert("digest".into(), json!(digest(&state)));
            if last {
                record.insert("state".into(), state);
            }
        } else {
            record.insert("state".into(), state);
        }
        Value::Object(record)
    }

    fn apply(&mut self, op: &Value) -> Value {
        let kind = op["op"].as_str().expect("op");
        let id = || op["task_id"].as_str().expect("task_id").to_owned();
        match kind {
            "add" => json!(self.queue.add_task(new_task(op)).is_ok()),
            "get" => self
                .queue
                .get_task(&id())
                .map_or(Value::Null, |task| self.render_task(&task)),
            "activate" => json!(self.queue.set_active_task(&id()).is_ok()),
            "complete" => {
                let result = op["result"].as_object().expect("result").clone();
                json!(self.queue.complete_task(&id(), result).is_ok())
            }
            "remove" => json!(self.queue.remove_task(&id()).is_ok()),
            "extend" => {
                let limits = ExtendLimits {
                    max_extends: op["max_extends"].as_i64().expect("max_extends"),
                    min_seconds: op["min_seconds"].as_i64().expect("min_seconds"),
                    max_seconds: op["max_seconds"].as_i64().expect("max_seconds"),
                    typing_max_extends: op["typing_max_extends"].as_i64(),
                };
                let seconds = op["seconds"].as_i64().expect("seconds");
                match self.queue.extend_task_deadline(&id(), seconds, limits) {
                    Ok(done) => json!([true, null, done.extends_used, done.auto_resubmit_timeout]),
                    Err(refused) => json!([
                        false,
                        refused.error.code(),
                        refused.state.extends_used,
                        refused.state.auto_resubmit_timeout
                    ]),
                }
            }
            "freeze" => match self.queue.freeze_task_deadline(&id()) {
                Ok(done) => json!([true, null, done.auto_resubmit_timeout]),
                Err(refused) => json!([
                    false,
                    refused.error.code(),
                    refused.state.auto_resubmit_timeout
                ]),
            },
            "update_timeout_all" => json!(
                self.queue
                    .update_auto_resubmit_timeout_for_all(op["seconds"].as_i64().expect("seconds"))
            ),
            "clear_completed" => json!(self.queue.clear_completed_tasks()),
            "clear_all" => json!(self.queue.clear_all_tasks()),
            "cleanup" => json!(
                self.queue
                    .cleanup_completed_tasks(op["age"].as_i64().expect("age"))
            ),
            "cleanup_throttled" => json!(self.queue.cleanup_completed_tasks_throttled(
                op["age"].as_i64().expect("age"),
                op["throttle"].as_f64().expect("throttle")
            )),
            "advance" => {
                self.clock.advance(op["seconds"].as_f64().expect("seconds"));
                Value::Null
            }
            "restart" => {
                let (queue, events) = open(&self.dir, self.max_tasks, &self.clock, &self.persist);
                self.queue = queue;
                self.events = events;
                Value::Null
            }
            "write_file" => {
                let path = self.dir.path().join(op["name"].as_str().expect("name"));
                match op["b64"].as_str() {
                    Some(text) => fs::write(path, STANDARD.decode(text).expect("base64")),
                    None => fs::write(path, op["text"].as_str().expect("text")),
                }
                .expect("write file");
                Value::Null
            }
            "delete_file" => {
                let path = self.dir.path().join(op["name"].as_str().expect("name"));
                let _ = fs::remove_file(path);
                Value::Null
            }
            "observe" => Value::Null,
            other => panic!("unknown op {other}"),
        }
    }

    fn state(&self) -> Value {
        let (tasks, stats) = self.queue.get_all_tasks_with_stats();
        let active = self.queue.get_active_task();
        let first = self.queue.get_first_incomplete_task();
        json!({
            "tasks": tasks.iter().map(|task| self.render_task(task)).collect::<Vec<_>>(),
            "stats": stats,
            "active": active.map(|task| task.task_id.clone()),
            "first_incomplete": first.map(|task| task.task_id.clone()),
            "has_tasks": self.queue.has_tasks(),
            "loops": self.queue.get_loops_snapshot(),
            "files": render_files(self.dir.path()),
        })
    }

    fn render_task(&self, task: &Task) -> Value {
        let now = self.clock.monotonic_seconds();
        let deadline = task.get_deadline_monotonic();
        json!({
            "task_id": task.task_id,
            "status": task.status,
            "prompt": clip(&task.prompt),
            "created_at": task.created_at.isoformat(),
            "created_at_monotonic": task.created_at_monotonic,
            "auto_resubmit_timeout": task.auto_resubmit_timeout,
            "explicit": task.auto_resubmit_timeout_explicit,
            "remaining_time": task.get_remaining_time(now),
            "expired": task.is_expired(now),
            "deadline_monotonic": deadline.is_finite().then_some(deadline),
            "extends_used": task.extends_used,
            "typing_extends_used": task.typing_extends_used,
            "predefined_options": task.predefined_options,
            "predefined_options_defaults": task.predefined_options_defaults,
            "feedback_placeholder": task.feedback_placeholder,
            "header_label": task.header_label,
            "loop_id": task.loop_id,
            "loop_objective": task.loop_objective,
            "loop_phase": task.loop_phase,
            "success_criteria": task.success_criteria,
            "iteration_label": task.iteration_label,
            "completed_at": task.completed_at.map(|moment| moment.isoformat()),
            "result": task.result,
            "images": task
                .prompt_images
                .iter()
                .map(|image| image.as_ref().map(|image| json!([image.mime_type, image.data.len()])))
                .collect::<Vec<_>>(),
        })
    }
}

/// Opens a queue where the scenario says it persists: `file`, `none`, `empty` or `blocked`.
fn open(
    dir: &TempDir,
    max_tasks: usize,
    clock: &Arc<ManualClock>,
    persist: &str,
) -> (TaskQueue, Receiver<TaskEvent>) {
    let path = match persist {
        "file" => Some(dir.path().join("tasks.json")),
        "none" => None,
        "empty" => Some(PathBuf::new()),
        "blocked" => Some(dir.path().join("blocker").join("tasks.json")),
        other => panic!("unknown persist mode {other:?}"),
    };
    let queue = TaskQueue::new(max_tasks, path, clock.clone());
    let events = queue.subscribe();
    (queue, events)
}

fn drain(events: &mut Receiver<TaskEvent>) -> Vec<TaskEvent> {
    let mut out = Vec::new();
    loop {
        match events.try_recv() {
            Ok(event) => out.push(event),
            Err(TryRecvError::Lagged(_)) => {}
            Err(TryRecvError::Empty | TryRecvError::Closed) => return out,
        }
    }
}

fn new_task(op: &Value) -> NewTask {
    let prompt = match &op["prompt"] {
        Value::Object(spec) => {
            let repeat = spec["repeat"].as_array().expect("repeat");
            let unit = repeat[0].as_str().expect("unit");
            unit.repeat(repeat[1].as_u64().expect("count") as usize)
        }
        other => other.as_str().unwrap_or_default().to_owned(),
    };
    let mut task = NewTask::new(op["task_id"].as_str().expect("task_id"), prompt);
    task.predefined_options = op["options"].as_array().map(|items| {
        items
            .iter()
            .map(|item| item.as_str().expect("option").to_owned())
            .collect()
    });
    task.predefined_options_defaults = op["defaults"].as_array().map(|items| {
        items
            .iter()
            .map(|item| item.as_bool().expect("default"))
            .collect()
    });
    task.auto_resubmit_timeout = op["timeout"]
        .as_i64()
        .unwrap_or(AUTO_RESUBMIT_TIMEOUT_DEFAULT);
    task.auto_resubmit_timeout_explicit = op["explicit"].as_bool().unwrap_or(false);
    let text = |key: &str| op[key].as_str().map(str::to_owned);
    task.feedback_placeholder = text("placeholder");
    task.header_label = text("header");
    task.loop_id = text("loop_id");
    task.loop_objective = text("objective");
    task.loop_phase = text("phase");
    task.success_criteria = text("criteria");
    task.iteration_label = text("iteration");
    task.prompt_images = op["images"]
        .as_array()
        .map(|images| {
            images
                .iter()
                .map(|image| {
                    image.as_object().map(|spec| PromptImage {
                        mime_type: spec["mime"].as_str().expect("mime").to_owned(),
                        data: vec![0; spec["size"].as_u64().expect("size") as usize],
                    })
                })
                .collect()
        })
        .unwrap_or_default();
    task
}

/// Long text as its length and both ends, as the recorder writes it.
fn clip(text: &str) -> Value {
    let length = text.chars().count();
    if length <= CLIP_ABOVE {
        return json!(text);
    }
    let head: String = text.chars().take(200).collect();
    let tail: String = text.chars().skip(length - 200).collect();
    json!({"len": length, "head": head, "tail": tail})
}

fn render_files(dir: &std::path::Path) -> Value {
    let mut files: BTreeMap<String, PathBuf> = BTreeMap::new();
    for entry in fs::read_dir(dir).expect("read dir") {
        let entry = entry.expect("dir entry");
        files.insert(
            entry.file_name().to_string_lossy().into_owned(),
            entry.path(),
        );
    }
    let mut out = Map::new();
    for (name, path) in files {
        let raw = fs::read(path).expect("read file");
        let value = match String::from_utf8(raw) {
            Ok(text) => clip(&text),
            Err(error) => json!({"b64": STANDARD.encode(error.into_bytes())}),
        };
        out.insert(name, value);
    }
    Value::Object(out)
}

/// The first 16 hex digits of the SHA-256 of the state, as the recorder writes them.
fn digest(state: &Value) -> String {
    let text = serde_json::to_string(state).expect("state is JSON");
    Sha256::digest(text.as_bytes())
        .iter()
        .take(8)
        .map(|byte| format!("{byte:02x}"))
        .collect()
}

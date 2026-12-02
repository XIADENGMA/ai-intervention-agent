use std::sync::Arc;

use indexmap::IndexMap;
use serde::Serialize;
use serde_json::{Map, Value, json};
use tracing::info;

use super::pydatetime::PyDateTime;
use super::pyvalue::{py_str, truthy};
use super::status::TaskStatus;
use super::task::{Task, TaskResult, normalize_optional_text};
use crate::constants::{
    LOOP_HISTORY_MAX_LOOPS, LOOP_HISTORY_MAX_ROUNDS, LOOP_TEXT_MAX_LENGTH, LOOP_VERDICT_MAX_LENGTH,
};

/// A task of a loop that is still in the queue, as `get_loops_snapshot` lists it.
#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct LiveLoopTask {
    pub task_id: String,
    pub status: TaskStatus,
    pub iteration_label: Option<String>,
    pub loop_phase: Option<String>,
    pub header_label: Option<String>,
    pub created_at: String,
}

/// One loop of the ledger with the tasks that belong to it now. Fields are in the order of the
/// `/api/loops` JSON.
#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct LoopSnapshot {
    pub loop_id: String,
    pub objective: Option<String>,
    pub success_criteria: Option<String>,
    /// The text of the last round's `completed_at`. A restored file can hold any JSON here.
    pub updated_at: Value,
    /// Finished rounds, oldest first. Each is a dict. A restored file can add keys.
    pub rounds: Vec<Map<String, Value>>,
    pub live_tasks: Vec<LiveLoopTask>,
}

/// The two texts that a round without its own copy takes over from an earlier round.
#[derive(Debug, Clone, Copy)]
pub(super) enum CarriedText {
    Objective,
    SuccessCriteria,
}

impl CarriedText {
    fn of_task(self, task: &Task) -> Option<&str> {
        match self {
            Self::Objective => task.loop_objective.as_deref(),
            Self::SuccessCriteria => task.success_criteria.as_deref(),
        }
        .filter(|text| !text.is_empty())
    }

    fn of_bucket(self, bucket: &LoopBucket) -> Option<&str> {
        match self {
            Self::Objective => bucket.objective.as_deref(),
            Self::SuccessCriteria => bucket.success_criteria.as_deref(),
        }
        .filter(|text| !text.is_empty())
    }
}

#[derive(Debug, Clone)]
struct LoopBucket {
    loop_id: String,
    objective: Option<String>,
    success_criteria: Option<String>,
    updated_at: Value,
    rounds: Vec<Map<String, Value>>,
    /// Python builds a new bucket with `rounds` before `updated_at` and a restored one the other
    /// way round. The file keeps whichever order the bucket was built in.
    updated_before_rounds: bool,
}

impl LoopBucket {
    fn to_json(&self) -> Value {
        let mut map = Map::new();
        map.insert("loop_id".into(), json!(self.loop_id));
        map.insert("objective".into(), json!(self.objective));
        map.insert("success_criteria".into(), json!(self.success_criteria));
        let rounds = Value::Array(self.rounds.iter().cloned().map(Value::Object).collect());
        if self.updated_before_rounds {
            map.insert("updated_at".into(), self.updated_at.clone());
            map.insert("rounds".into(), rounds);
        } else {
            map.insert("rounds".into(), rounds);
            map.insert("updated_at".into(), self.updated_at.clone());
        }
        Value::Object(map)
    }
}

/// The ledger: for each loop the agent runs, a compressed record of its finished rounds.
///
/// It keeps at most `LOOP_HISTORY_MAX_LOOPS` loops, the one that was updated longest ago
/// first in line to go, and at most `LOOP_HISTORY_MAX_ROUNDS` rounds per loop.
#[derive(Debug, Clone, Default)]
pub(super) struct Ledger {
    buckets: IndexMap<String, LoopBucket>,
}

impl Ledger {
    pub(super) fn is_empty(&self) -> bool {
        self.buckets.is_empty()
    }

    pub(super) fn clear(&mut self) {
        self.buckets.clear();
    }

    /// The ledger as the `loop_history` value of the snapshot file.
    pub(super) fn to_json(&self) -> Value {
        Value::Object(
            self.buckets
                .iter()
                .map(|(loop_id, bucket)| (loop_id.clone(), bucket.to_json()))
                .collect(),
        )
    }

    /// The text a new round of `loop_id` should start with when the caller gave none: the latest
    /// non-empty value of the loop's tasks in the queue or of the ledger, whichever is newer.
    pub(super) fn carried_text(
        &self,
        tasks: &IndexMap<String, Arc<Task>>,
        loop_id: &str,
        which: CarriedText,
    ) -> Option<String> {
        let mut newest: Option<&Task> = None;
        for task in tasks.values() {
            if task.loop_id.as_deref() != Some(loop_id) || which.of_task(task).is_none() {
                continue;
            }
            if newest.is_none_or(|best| instant(&task.created_at) >= instant(&best.created_at)) {
                newest = Some(task);
            }
        }

        let bucket = self.buckets.get(loop_id);
        let recorded = bucket.and_then(|bucket| which.of_bucket(bucket));
        let Some(newest) = newest else {
            return recorded.map(str::to_owned);
        };
        if let (Some(recorded), Some(bucket)) = (recorded, bucket)
            && let Some(recorded_at) = parse_utc_timestamp(&bucket.updated_at)
            && instant(&recorded_at) > instant(&newest.created_at)
        {
            return Some(recorded.to_owned());
        }
        which.of_task(newest).map(str::to_owned)
    }

    /// Adds a finished round of a loop task. Returns the loop that was dropped for room, if any.
    pub(super) fn record_round(
        &mut self,
        task: &Task,
        result: &TaskResult,
        now: PyDateTime,
    ) -> Option<String> {
        let loop_id = task.loop_id.as_deref().filter(|id| !id.is_empty())?;

        let user_input = ["user_input", "feedback"]
            .iter()
            .filter_map(|key| result.get(*key))
            .find(|value| truthy(value))
            .map_or_else(String::new, py_str);
        let selected: Vec<String> = match result.get("selected_options") {
            Some(Value::Array(items)) => items
                .iter()
                .map(|item| clip(&py_str(item), LOOP_VERDICT_MAX_LENGTH))
                .collect(),
            _ => Vec::new(),
        };
        let image_count = match result.get("images") {
            Some(Value::Array(items)) => items.len(),
            _ => 0,
        };
        let completed_at = task.completed_at.unwrap_or(now).isoformat();

        let mut entry = Map::new();
        entry.insert("task_id".into(), json!(task.task_id));
        entry.insert("iteration_label".into(), json!(task.iteration_label));
        entry.insert("loop_phase".into(), json!(task.loop_phase));
        entry.insert("header_label".into(), json!(task.header_label));
        entry.insert("completed_at".into(), json!(completed_at));
        entry.insert(
            "verdict".into(),
            json!({
                "user_input": clip(&user_input, LOOP_VERDICT_MAX_LENGTH),
                "selected_options": selected,
                "image_count": image_count,
            }),
        );

        let mut bucket = self
            .buckets
            .shift_remove(loop_id)
            .unwrap_or_else(|| LoopBucket {
                loop_id: loop_id.to_owned(),
                objective: None,
                success_criteria: None,
                updated_at: Value::Null,
                rounds: Vec::new(),
                updated_before_rounds: false,
            });
        if let Some(objective) = task
            .loop_objective
            .as_deref()
            .filter(|text| !text.is_empty())
        {
            bucket.objective = Some(objective.to_owned());
        }
        if let Some(criteria) = task
            .success_criteria
            .as_deref()
            .filter(|text| !text.is_empty())
        {
            bucket.success_criteria = Some(criteria.to_owned());
        }
        bucket.rounds.push(entry);
        if bucket.rounds.len() > LOOP_HISTORY_MAX_ROUNDS {
            let excess = bucket.rounds.len() - LOOP_HISTORY_MAX_ROUNDS;
            bucket.rounds.drain(..excess);
        }
        bucket.updated_at = Value::String(completed_at);

        self.buckets.insert(loop_id.to_owned(), bucket);
        let mut evicted = None;
        while self.buckets.len() > LOOP_HISTORY_MAX_LOOPS {
            if let Some((oldest, _)) = self.buckets.shift_remove_index(0) {
                info!(loop_id = %oldest, "loop ledger is full, dropped the loop updated longest ago");
                evicted = Some(oldest);
            }
        }
        evicted
    }

    /// The ledger newest loop first, then the loops that only have tasks in the queue.
    pub(super) fn snapshot(&self, tasks: &IndexMap<String, Arc<Task>>) -> Vec<LoopSnapshot> {
        let mut live_by_loop: IndexMap<&str, Vec<LiveLoopTask>> = IndexMap::new();
        for task in tasks.values() {
            let Some(loop_id) = task.loop_id.as_deref().filter(|id| !id.is_empty()) else {
                continue;
            };
            live_by_loop.entry(loop_id).or_default().push(LiveLoopTask {
                task_id: task.task_id.clone(),
                status: task.status,
                iteration_label: task.iteration_label.clone(),
                loop_phase: task.loop_phase.clone(),
                header_label: task.header_label.clone(),
                created_at: task.created_at.isoformat(),
            });
        }

        let mut snapshot = Vec::new();
        for (loop_id, bucket) in self.buckets.iter().rev() {
            snapshot.push(LoopSnapshot {
                loop_id: loop_id.clone(),
                objective: bucket.objective.clone(),
                success_criteria: bucket.success_criteria.clone(),
                updated_at: bucket.updated_at.clone(),
                rounds: bucket.rounds.clone(),
                live_tasks: live_by_loop
                    .get(loop_id.as_str())
                    .cloned()
                    .unwrap_or_default(),
            });
        }

        for (loop_id, live_tasks) in live_by_loop {
            if self.buckets.contains_key(loop_id) {
                continue;
            }
            let mut objective = None;
            let mut criteria = None;
            for task in tasks.values() {
                if task.loop_id.as_deref() != Some(loop_id) {
                    continue;
                }
                if let Some(text) = CarriedText::Objective.of_task(task) {
                    objective = Some(text.to_owned());
                }
                if let Some(text) = CarriedText::SuccessCriteria.of_task(task) {
                    criteria = Some(text.to_owned());
                }
            }
            snapshot.push(LoopSnapshot {
                loop_id: loop_id.to_owned(),
                objective,
                success_criteria: criteria,
                updated_at: Value::Null,
                rounds: Vec::new(),
                live_tasks,
            });
        }
        snapshot
    }

    /// Reads the `loop_history` value of a snapshot file. Entries that are not usable are
    /// skipped. Nothing here can fail, as in Python.
    pub(super) fn restore(raw: &Value) -> Self {
        let Value::Object(entries) = raw else {
            return Self::default();
        };
        let mut restored: IndexMap<String, LoopBucket> = IndexMap::new();
        for (loop_id, bucket) in entries {
            if crate::pycompat::strip(loop_id).is_empty() {
                continue;
            }
            let Value::Object(bucket) = bucket else {
                continue;
            };
            let mut rounds: Vec<Map<String, Value>> = match bucket.get("rounds") {
                Some(Value::Array(items)) => items
                    .iter()
                    .filter_map(|item| item.as_object().cloned())
                    .collect(),
                _ => Vec::new(),
            };
            if rounds.len() > LOOP_HISTORY_MAX_ROUNDS {
                let excess = rounds.len() - LOOP_HISTORY_MAX_ROUNDS;
                rounds.drain(..excess);
            }
            let text = |key: &str| {
                normalize_optional_text(
                    bucket.get(key).and_then(Value::as_str),
                    LOOP_TEXT_MAX_LENGTH,
                )
            };
            restored.insert(
                loop_id.clone(),
                LoopBucket {
                    loop_id: loop_id.clone(),
                    objective: text("objective"),
                    success_criteria: text("success_criteria"),
                    updated_at: bucket.get("updated_at").cloned().unwrap_or(Value::Null),
                    rounds,
                    updated_before_rounds: true,
                },
            );
        }
        if restored.len() > LOOP_HISTORY_MAX_LOOPS {
            let excess = restored.len() - LOOP_HISTORY_MAX_LOOPS;
            restored.drain(..excess);
        }
        if !restored.is_empty() {
            info!(
                loops = restored.len(),
                "restored the loop ledger from the snapshot file"
            );
        }
        Self { buckets: restored }
    }
}

fn clip(text: &str, max_chars: usize) -> String {
    text.chars().take(max_chars).collect()
}

/// The instant of a value that may be naive. A naive value is read as UTC.
fn instant(moment: &PyDateTime) -> i64 {
    // `as_utc` makes the value aware, and an aware value always has an instant.
    moment.as_utc().utc_micros().unwrap_or_default()
}

fn parse_utc_timestamp(value: &Value) -> Option<PyDateTime> {
    PyDateTime::from_isoformat(value.as_str()?)
        .ok()
        .map(PyDateTime::as_utc)
}

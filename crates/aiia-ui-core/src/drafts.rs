//! Drafts of unfinished answers. Port of the rules in `feedback_drafts.js`.
//!
//! The page keeps one JSON document in local storage under `aiia.feedbackDrafts.v1`. It maps a
//! task id to the text that the user typed and the time of the last change. A draft lives seven
//! days, and the store holds at most 50, the newest first. The page copies the typed text into the
//! document 500 ms after the last key, every 30 s from its memory cache, and when it is hidden.
//!
//! `DraftStore` holds the storage rules and takes the storage as a trait, because the foundation
//! wraps `localStorage`. `DraftSession` adds the two timers' rules and says which timer action the
//! web layer must take. Time is an argument everywhere, in milliseconds since the epoch.
//!
//! The old code keeps task ids in plain JavaScript objects. That has two effects that this module
//! copies. A key that looks like an array index sorts first, ascending, in every listing. And the
//! key `__proto__` is never stored, because assigning to it sets a prototype. Such a draft still
//! takes one of the 50 places while the list is cut, then it disappears.

use serde_json::{Map, Value, json};

use crate::jscompat;

pub const STORAGE_KEY: &str = "aiia.feedbackDrafts.v1";
pub const SCHEMA_VERSION: u32 = 1;
pub const TARGET_ID: &str = "feedback-text";
/// Seven days.
pub const TTL_MS: f64 = 7.0 * 24.0 * 60.0 * 60.0 * 1000.0;
pub const MAX_DRAFTS: usize = 50;
/// The page writes the textarea this long after the last input event.
pub const INPUT_DEBOUNCE_MS: u64 = 500;
/// The page copies its memory cache into the store this often while it is visible.
pub const SYNC_INTERVAL_MS: u64 = 30 * 1000;

const PROBE_KEY: &str = "__aiia_drafts_probe__";
const PROTO_KEY: &str = "__proto__";

/// What `window.taskTextareaContents` holds: the text of each task's answer box, by task id. A
/// value that is not text is skipped, as in the old code.
pub type Memory = Map<String, Value>;

/// A storage call failed: no storage, a full quota, or a privacy setting.
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
#[error("storage call failed: {0}")]
pub struct StorageError(pub String);

/// The three `localStorage` calls that the store makes.
pub trait DraftStorage {
    fn get_item(&self, key: &str) -> Result<Option<String>, StorageError>;
    fn set_item(&mut self, key: &str, value: &str) -> Result<(), StorageError>;
    fn remove_item(&mut self, key: &str) -> Result<(), StorageError>;
}

/// One stored draft.
#[derive(Debug, Clone, PartialEq)]
pub struct Draft {
    pub text: String,
    /// Milliseconds since the epoch, as the page wrote it.
    pub saved_at: f64,
}

/// The drafts of a store in the order that JavaScript lists them.
#[derive(Debug, Clone, PartialEq, Default)]
pub struct DraftMap {
    entries: Vec<(String, Draft)>,
}

impl DraftMap {
    pub fn len(&self) -> usize {
        self.entries.len()
    }

    pub fn is_empty(&self) -> bool {
        self.entries.is_empty()
    }

    pub fn get(&self, task_id: &str) -> Option<&Draft> {
        self.entries
            .iter()
            .find(|(id, _)| id == task_id)
            .map(|(_, draft)| draft)
    }

    pub fn iter(&self) -> impl Iterator<Item = (&str, &Draft)> {
        self.entries.iter().map(|(id, draft)| (id.as_str(), draft))
    }

    /// The map as the JSON object that `JSON.stringify` would write.
    pub fn to_json(&self) -> Value {
        let mut out = Map::new();
        for (id, draft) in &self.entries {
            out.insert(
                id.clone(),
                json!({ "text": draft.text, "saved_at": jscompat::json_number(draft.saved_at) }),
            );
        }
        Value::Object(out)
    }
}

/// `_normalizeDraft`: a stored entry is a draft when it is an object with a text. A `saved_at`
/// that is not a finite number counts as 0, which is long expired.
pub fn normalize_draft(entry: &Value) -> Option<Draft> {
    let object = entry.as_object()?;
    let text = object.get("text")?.as_str()?;
    let saved_at = match object.get("saved_at") {
        Some(Value::Number(n)) => n.as_f64().filter(|f| f.is_finite()).unwrap_or(0.0),
        _ => 0.0,
    };
    Some(Draft {
        text: text.to_owned(),
        saved_at,
    })
}

/// `_applyTtlAndLru`: drop what is older than seven days or not a draft, order by the time of
/// the last change with the newest first, and keep 50.
///
/// Two drafts with the same time keep the order in which JavaScript lists the object.
pub fn apply_ttl_and_lru(drafts: &Map<String, Value>, now: f64) -> DraftMap {
    let cutoff = now - TTL_MS;
    let mut fresh: Vec<(&str, Draft)> = Vec::new();
    for (task_id, entry) in jscompat::js_entries(drafts) {
        let Some(draft) = normalize_draft(entry) else {
            continue;
        };
        if draft.saved_at < cutoff {
            continue;
        }
        fresh.push((task_id.as_str(), draft));
    }
    // A stable sort, newest first.
    fresh.sort_by(|a, b| {
        b.1.saved_at
            .partial_cmp(&a.1.saved_at)
            .unwrap_or(std::cmp::Ordering::Equal)
    });
    fresh.truncate(MAX_DRAFTS);
    // `result["__proto__"] = draft` sets a prototype and stores nothing.
    let kept: Vec<(&str, Draft)> = fresh
        .into_iter()
        .filter(|(id, _)| *id != PROTO_KEY)
        .collect();
    let order = jscompat::js_key_order(kept.iter().map(|(id, _)| *id));
    let entries = order
        .into_iter()
        .filter_map(|id| {
            kept.iter()
                .find(|(kept_id, _)| *kept_id == id)
                .map(|(kept_id, draft)| ((*kept_id).to_owned(), draft.clone()))
        })
        .collect();
    DraftMap { entries }
}

/// `_readEnvelope`: the stored drafts, or `None` when there is no usable document.
///
/// The document must be an object with `schema_version` 1 and a `drafts` object. A `drafts`
/// array passes too, and its indexes become the keys, as in JavaScript.
pub fn read_envelope(raw: Option<&str>) -> Option<Map<String, Value>> {
    let raw = raw.filter(|text| !text.is_empty())?;
    let parsed = jscompat::parse_json(raw).ok()?;
    let envelope = parsed.as_object()?;
    if envelope.get("schema_version").and_then(Value::as_f64) != Some(f64::from(SCHEMA_VERSION)) {
        return None;
    }
    match envelope.get("drafts")? {
        Value::Object(drafts) => Some(drafts.clone()),
        Value::Array(items) => Some(
            items
                .iter()
                .enumerate()
                .map(|(index, item)| (index.to_string(), item.clone()))
                .collect(),
        ),
        _ => None,
    }
}

/// The text that `JSON.stringify` gives for the envelope. Numbers are written the JavaScript
/// way, so `1700000000000` has no `.0`.
pub fn write_envelope(drafts: &DraftMap, now: f64) -> String {
    let mut out = String::from("{\"schema_version\":1,\"drafts\":{");
    for (index, (id, draft)) in drafts.entries.iter().enumerate() {
        if index > 0 {
            out.push(',');
        }
        out.push_str(&json_string(id));
        out.push_str(":{\"text\":");
        out.push_str(&json_string(&draft.text));
        out.push_str(",\"saved_at\":");
        out.push_str(&json_number_text(draft.saved_at));
        out.push('}');
    }
    out.push_str("},\"saved_at\":");
    out.push_str(&json_number_text(now));
    out.push('}');
    out
}

fn json_string(text: &str) -> String {
    // `serde_json` escapes the same characters as `JSON.stringify`.
    serde_json::to_string(text).unwrap_or_else(|_| "\"\"".to_owned())
}

/// A number as `JSON.stringify` writes it: `null` when it is not finite.
fn json_number_text(x: f64) -> String {
    if x.is_finite() {
        jscompat::number_to_string(x)
    } else {
        "null".to_owned()
    }
}

/// `window.taskTextareaContents[task_id] = text`. Assigning to `__proto__` sets the prototype of a
/// plain object, and a text is not an object, so nothing changes. Only an own `__proto__` key,
/// which `JSON.parse` can make, takes the new text.
fn set_memory(memory: &mut Memory, task_id: &str, text: &str) {
    let value = Value::String(text.to_owned());
    if task_id != PROTO_KEY {
        memory.insert(task_id.to_owned(), value);
    } else if let Some(slot) = memory.get_mut(task_id) {
        *slot = value;
    }
}

/// The active task id, when there is one: a non-empty string.
fn active_task(active_task_id: Option<&str>) -> Option<&str> {
    active_task_id.filter(|id| !id.is_empty())
}

/// The storage rules of the draft store.
#[derive(Debug)]
pub struct DraftStore<S> {
    storage: S,
}

impl<S: DraftStorage> DraftStore<S> {
    pub fn new(storage: S) -> Self {
        Self { storage }
    }

    pub fn storage(&self) -> &S {
        &self.storage
    }

    pub fn storage_mut(&mut self) -> &mut S {
        &mut self.storage
    }

    pub fn into_storage(self) -> S {
        self.storage
    }

    /// `_isStorageAvailable`: write a probe key and remove it.
    pub fn is_storage_available(&mut self) -> bool {
        self.storage.set_item(PROBE_KEY, "1").is_ok() && self.storage.remove_item(PROBE_KEY).is_ok()
    }

    fn read_envelope(&self) -> Option<Map<String, Value>> {
        let raw = self.storage.get_item(STORAGE_KEY).ok()?;
        read_envelope(raw.as_deref())
    }

    fn write_envelope(&mut self, drafts: &DraftMap, now: f64) -> bool {
        self.storage
            .set_item(STORAGE_KEY, &write_envelope(drafts, now))
            .is_ok()
    }

    /// `loadAllDrafts`.
    pub fn load_all(&self, now: f64) -> DraftMap {
        match self.read_envelope() {
            Some(drafts) => apply_ttl_and_lru(&drafts, now),
            None => DraftMap::default(),
        }
    }

    /// `getDraft`: the text of a task's draft.
    pub fn get_draft(&self, task_id: &str, now: f64) -> Option<String> {
        if task_id.is_empty() {
            return None;
        }
        self.load_all(now)
            .get(task_id)
            .map(|draft| draft.text.clone())
    }

    /// `saveDraft`: store the text, or remove the draft when the text is empty. Returns whether
    /// the storage took the write.
    pub fn save_draft(&mut self, task_id: &str, text: &str, now: f64) -> bool {
        if task_id.is_empty() || !self.is_storage_available() {
            return false;
        }
        let mut drafts = self.read_envelope().unwrap_or_default();
        if text.is_empty() {
            drafts.shift_remove(task_id);
        } else {
            let entry = json!({ "text": text, "saved_at": jscompat::json_number(now) });
            if task_id != PROTO_KEY {
                drafts.insert(task_id.to_owned(), entry);
            } else if let Some(slot) = drafts.get_mut(task_id) {
                // A stored own `__proto__` key takes the value. Otherwise it is a prototype.
                *slot = entry;
            }
        }
        let trimmed = apply_ttl_and_lru(&drafts, now);
        self.write_envelope(&trimmed, now)
    }

    /// `clearDraft`.
    pub fn clear_draft(&mut self, task_id: &str, now: f64) -> bool {
        self.save_draft(task_id, "", now)
    }

    /// `clearAllDrafts`: remove the whole document.
    pub fn clear_all_drafts(&mut self) -> bool {
        self.is_storage_available() && self.storage.remove_item(STORAGE_KEY).is_ok()
    }

    /// `hydrateMemoryCache`: put the stored drafts into the memory cache, except for the tasks
    /// that it has already. Returns how many it added.
    pub fn hydrate_memory_cache(&self, memory: &mut Memory, now: f64) -> usize {
        let drafts = self.load_all(now);
        let mut hydrated = 0;
        for (task_id, draft) in drafts.iter() {
            if memory.contains_key(task_id) {
                continue;
            }
            set_memory(memory, task_id, &draft.text);
            hydrated += 1;
        }
        hydrated
    }

    /// `reconcileMemoryToStorage`: write the memory cache as the new document. A text that the
    /// store already holds keeps its time. Any other text gets `now`.
    pub fn reconcile_memory_to_storage(&mut self, memory: &Memory, now: f64) -> bool {
        let existing = self.read_envelope().unwrap_or_default();
        let mut merged = Map::new();
        for (task_id, value) in jscompat::js_entries(memory) {
            let Some(text) = value.as_str().filter(|text| !text.is_empty()) else {
                continue;
            };
            let previous = existing.get(task_id).and_then(normalize_draft);
            let saved_at = match previous {
                Some(prev) if prev.text == text => prev.saved_at,
                _ => now,
            };
            if task_id != PROTO_KEY {
                merged.insert(
                    task_id.clone(),
                    json!({ "text": text, "saved_at": jscompat::json_number(saved_at) }),
                );
            }
        }
        let trimmed = apply_ttl_and_lru(&merged, now);
        self.write_envelope(&trimmed, now)
    }
}

/// The 500 ms timer of the input handler. The web layer owns the timer. This holds whether one
/// is pending.
#[derive(Debug, Default, Clone, Copy, PartialEq, Eq)]
pub struct InputDebounce {
    pending: bool,
}

impl InputDebounce {
    /// An input event came. The result says whether to clear the pending timer first. Then start
    /// a new one of `INPUT_DEBOUNCE_MS`.
    pub fn on_input(&mut self) -> bool {
        std::mem::replace(&mut self.pending, true)
    }

    /// The timer fired.
    pub fn on_fire(&mut self) {
        self.pending = false;
    }

    /// A flush clears a pending timer. Says whether there was one.
    pub fn cancel(&mut self) -> bool {
        std::mem::replace(&mut self.pending, false)
    }
}

/// The 30 s interval. The web layer owns it. This holds whether it runs.
#[derive(Debug, Default, Clone, Copy, PartialEq, Eq)]
pub struct PeriodicSync {
    running: bool,
}

impl PeriodicSync {
    /// `setupPeriodicSync`: true when the caller must create the interval now.
    pub fn start(&mut self) -> bool {
        !std::mem::replace(&mut self.running, true)
    }

    /// `stopPeriodicSync`: true when the caller must clear the interval.
    pub fn stop(&mut self) -> bool {
        std::mem::replace(&mut self.running, false)
    }

    pub fn is_running(&self) -> bool {
        self.running
    }
}

/// What the web layer must do with its timers after a call.
#[derive(Debug, Default, Clone, Copy, PartialEq, Eq)]
pub struct TimerActions {
    /// Clear the pending debounce timer.
    pub clear_debounce: bool,
    /// Create the 30 s interval.
    pub start_interval: bool,
    /// Clear the 30 s interval.
    pub clear_interval: bool,
}

/// What `init` returns.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct InitOutcome {
    /// The textarea exists, so its input listener is installed.
    pub has_input: bool,
    /// The interval runs after `init`: the page is visible.
    pub has_interval: bool,
    pub actions: TimerActions,
}

/// The page state that the lifecycle calls read: the memory cache, the task that is open, and the
/// text of the answer box. `textarea` is `None` when the page has no answer box.
#[derive(Debug)]
pub struct PageState<'a> {
    pub memory: &'a mut Memory,
    pub active_task_id: Option<&'a str>,
    pub textarea: Option<&'a str>,
}

/// The store with the timer rules of the page.
#[derive(Debug)]
pub struct DraftSession<S> {
    store: DraftStore<S>,
    debounce: InputDebounce,
    sync: PeriodicSync,
}

impl<S: DraftStorage> DraftSession<S> {
    pub fn new(storage: S) -> Self {
        Self {
            store: DraftStore::new(storage),
            debounce: InputDebounce::default(),
            sync: PeriodicSync::default(),
        }
    }

    pub fn store(&self) -> &DraftStore<S> {
        &self.store
    }

    pub fn store_mut(&mut self) -> &mut DraftStore<S> {
        &mut self.store
    }

    /// `init`: `None` when the storage does not work. Otherwise fill the memory cache and start
    /// the interval, or when the page is hidden, write at once.
    pub fn init(&mut self, hidden: bool, page: PageState<'_>, now: f64) -> Option<InitOutcome> {
        if !self.store.is_storage_available() {
            return None;
        }
        let has_input = page.textarea.is_some();
        self.store.hydrate_memory_cache(page.memory, now);
        let mut actions = TimerActions::default();
        if hidden {
            let (_, flush_actions) = self.flush_for_page_exit(page, now);
            actions.clear_debounce = flush_actions.clear_debounce;
        } else {
            actions.start_interval = self.sync.start();
        }
        Some(InitOutcome {
            has_input,
            has_interval: !hidden,
            actions,
        })
    }

    /// An input event on the answer box.
    pub fn on_input(&mut self) -> TimerActions {
        TimerActions {
            clear_debounce: self.debounce.on_input(),
            ..TimerActions::default()
        }
    }

    /// The debounce timer fired: save what is in the answer box under the open task. `None` when
    /// no task is open.
    pub fn on_debounce_fire(
        &mut self,
        active_task_id: Option<&str>,
        textarea: &str,
        now: f64,
    ) -> Option<bool> {
        self.debounce.on_fire();
        let task_id = active_task(active_task_id)?;
        Some(self.store.save_draft(task_id, textarea, now))
    }

    /// `flushActiveTextareaDraft`: write the answer box into the memory cache and the store.
    pub fn flush_active_textarea_draft(
        &mut self,
        page: PageState<'_>,
        now: f64,
    ) -> (bool, TimerActions) {
        let actions = TimerActions {
            clear_debounce: self.debounce.cancel(),
            ..TimerActions::default()
        };
        let Some(task_id) = active_task(page.active_task_id) else {
            return (false, actions);
        };
        let Some(text) = page.textarea else {
            return (false, actions);
        };
        set_memory(page.memory, task_id, text);
        (self.store.save_draft(task_id, text, now), actions)
    }

    /// `flushDraftsForPageExit`: the memory cache first, then the answer box.
    pub fn flush_for_page_exit(&mut self, page: PageState<'_>, now: f64) -> (bool, TimerActions) {
        self.store.reconcile_memory_to_storage(page.memory, now);
        self.flush_active_textarea_draft(page, now)
    }

    /// The `visibilitychange` handler. Hidden: write everything and stop the interval. Visible:
    /// read the store into the memory cache and start the interval.
    pub fn handle_visibility_change(
        &mut self,
        hidden: bool,
        page: PageState<'_>,
        now: f64,
    ) -> TimerActions {
        if hidden {
            let (_, mut actions) = self.flush_for_page_exit(page, now);
            actions.clear_interval = self.sync.stop();
            actions
        } else {
            self.store.hydrate_memory_cache(page.memory, now);
            TimerActions {
                start_interval: self.sync.start(),
                ..TimerActions::default()
            }
        }
    }

    /// The 30 s tick: `reconcileMemoryToStorage`.
    pub fn on_sync_tick(&mut self, memory: &Memory, now: f64) -> bool {
        self.store.reconcile_memory_to_storage(memory, now)
    }
}

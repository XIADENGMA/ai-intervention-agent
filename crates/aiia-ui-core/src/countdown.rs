//! The countdown of a task: how much time is left, when the ring is drawn, when the page holds at
//! zero because somebody is typing, when it asks the server for more time, and what it sends when
//! the time is up.
//!
//! The rules are those of `startTaskCountdown`, `tickTaskCountdown`, `calculateTaskCountdownRemaining`,
//! `maybeAutoExtendCountdownForTyping` and `autoSubmitTask` in `multi_task.js`. A [`Countdowns`]
//! value holds what the page keeps in `taskCountdowns`, `taskDeadlines`, `serverTimeOffset` and the
//! typing flags. The [`Board`](crate::board::Board) owns one and calls it.
//!
//! The page keeps no clock here. Time comes in as milliseconds since 1970 from the wall clock, and
//! a deadline is a time of the server's clock, so a laptop that slept for an hour draws the right
//! number on its next tick. Numbers stay `f64`, like in the old page, so that a NaN from an odd
//! answer shows up in the same place.

use std::collections::BTreeMap;

use aiia_types::{ExtendResult, Task};
use serde_json::Value;

use crate::board::{Effect, Timer};
use crate::js::{self, KeyedMap};
use crate::task_diff::{or_default_total, ring_circumference, ring_offset};

/// How often the one shared ticker runs, in milliseconds.
pub const TICK_MS: u32 = 1000;
/// A keystroke counts as typing for this long, in milliseconds.
pub const TYPING_HOLD_IDLE_MS: f64 = 10_000.0;
/// A typing extension is asked for when this many seconds or fewer are left.
pub const TYPING_HOLD_TRIGGER_S: f64 = 15.0;
/// The shortest time between two typing extensions, whether the last one worked or not.
pub const TYPING_EXTEND_MIN_GAP_MS: f64 = 6000.0;
/// What one typing extension asks for, in seconds.
pub const TYPING_EXTEND_SECONDS: i64 = 60;
/// A task is answered automatically at most once in this time, in milliseconds.
pub const AUTO_SUBMIT_RETRY_MS: f64 = 30_000.0;

/// What the page keeps for the countdown of one task.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Entry {
    /// Seconds left as of the last tick or the last list. NaN when the server gave none.
    pub remaining: f64,
    /// The length in seconds. Zero or NaN means that the ring uses 240.
    pub timeout: f64,
    /// False once the countdown has ended, until a list update starts it again.
    pub running: bool,
}

/// What the page knows about itself when it ticks.
#[derive(Debug, Clone, Copy)]
pub struct Facts<'a> {
    /// The wall clock, in milliseconds since 1970.
    pub now_ms: i64,
    /// Whether the page is in the background. Nothing is drawn then.
    pub hidden: bool,
    pub active: Option<&'a str>,
    pub tasks: &'a [Task],
}

/// Seconds left for a task. With a deadline it is the deadline minus the server's time as the
/// page estimates it, rounded down and never below zero. Without one it is one second less than
/// before. A deadline of zero counts as none.
pub fn remaining_at(
    deadline: Option<f64>,
    entry_remaining: f64,
    now_ms: f64,
    offset_s: f64,
) -> f64 {
    match deadline.filter(|value| *value != 0.0 && !value.is_nan()) {
        Some(deadline) => {
            let adjusted_now = now_ms / 1000.0 + truthy_or_zero(offset_s);
            js::max(0.0, (deadline - adjusted_now).floor())
        }
        None => js::max(0.0, entry_remaining - 1.0),
    }
}

/// `x || 0` for a number.
fn truthy_or_zero(value: f64) -> f64 {
    if value == 0.0 || value.is_nan() {
        0.0
    } else {
        value
    }
}

/// `x || fallback` for a number.
fn or_else(value: f64, fallback: f64) -> f64 {
    if value == 0.0 || value.is_nan() {
        fallback
    } else {
        value
    }
}

/// The dash offset that a redraw after a hidden stretch writes. It differs from a tick's: the
/// number is whole and not below zero, and a length of zero or less gives an empty ring.
pub fn redraw_numbers(remaining: f64, timeout: f64) -> (f64, f64) {
    let shown = js::max(0.0, or_else(remaining, 0.0).floor());
    let total = or_default_total(timeout);
    let progress = if total > 0.0 { shown / total } else { 0.0 };
    (shown, ring_circumference() * (1.0 - progress))
}

/// What the page keeps for the countdowns of all tasks.
#[derive(Debug, Default)]
pub struct Countdowns {
    entries: KeyedMap<Entry>,
    ticker: bool,
    deadlines: KeyedMap<f64>,
    offset_s: f64,
    attempts: KeyedMap<f64>,
    typing_at_ms: f64,
    typing_task: Option<String>,
    extend_in_flight: bool,
    extend_next_at_ms: f64,
    blocked: KeyedMap<()>,
}

/// The countdown part of the state that a test or a debug view may want to see.
#[derive(Debug, Clone, PartialEq, serde::Serialize)]
pub struct CountdownState {
    pub countdowns: BTreeMap<String, EntryState>,
    pub ticker: bool,
    pub deadlines: BTreeMap<String, f64>,
    pub offset_s: f64,
    pub attempts: BTreeMap<String, f64>,
    pub typing_at_ms: f64,
    pub typing_task: Option<String>,
    pub extend_in_flight: bool,
    pub extend_next_at_ms: f64,
    pub extend_blocked: BTreeMap<String, bool>,
}

#[derive(Debug, Clone, Copy, PartialEq, serde::Serialize)]
pub struct EntryState {
    pub remaining: f64,
    pub timeout: f64,
    pub running: bool,
}

impl Countdowns {
    pub fn new() -> Self {
        Self::default()
    }

    pub fn state(&self) -> CountdownState {
        CountdownState {
            countdowns: self
                .entries
                .iter()
                .map(|(id, entry)| {
                    (
                        id.to_owned(),
                        EntryState {
                            remaining: entry.remaining,
                            timeout: entry.timeout,
                            running: entry.running,
                        },
                    )
                })
                .collect(),
            ticker: self.ticker,
            deadlines: self
                .deadlines
                .iter()
                .map(|(id, value)| (id.to_owned(), *value))
                .collect(),
            offset_s: self.offset_s,
            attempts: self
                .attempts
                .iter()
                .map(|(id, value)| (id.to_owned(), *value))
                .collect(),
            typing_at_ms: self.typing_at_ms,
            typing_task: self.typing_task.clone(),
            extend_in_flight: self.extend_in_flight,
            extend_next_at_ms: self.extend_next_at_ms,
            extend_blocked: self
                .blocked
                .iter()
                .map(|(id, _)| (id.to_owned(), true))
                .collect(),
        }
    }

    /// The entry of a task, if the page keeps one.
    pub fn entry(&self, task_id: &str) -> Option<&Entry> {
        self.entries.get(task_id)
    }

    pub fn contains(&self, task_id: &str) -> bool {
        self.entries.contains_key(task_id)
    }

    /// Whether an entry exists and still runs.
    pub fn is_running(&self, task_id: &str) -> bool {
        self.entries.get(task_id).is_some_and(|entry| entry.running)
    }

    /// The seconds that the page estimates the server's clock to be ahead of its own.
    pub fn offset_s(&self) -> f64 {
        self.offset_s
    }

    /// A list came from the server at `now_ms`, and it said that its clock read `server_time`.
    /// `window.serverTimeOffset` is the difference. A time of zero says nothing.
    pub fn note_server_time(&mut self, server_time: Option<f64>, now_ms: i64) {
        if let Some(server_time) = server_time.filter(|value| *value != 0.0 && !value.is_nan()) {
            self.offset_s = server_time - now_ms as f64 / 1000.0;
        }
    }

    /// Keep a deadline of the server.
    pub fn set_deadline(&mut self, task_id: &str, deadline: f64) {
        self.deadlines.insert(task_id, deadline);
    }

    pub fn forget_deadline(&mut self, task_id: &str) {
        self.deadlines.remove(task_id);
    }

    /// The part of `fetchAndApplyTasks` that copies what the list says into the entries that
    /// exist already: a deadline for every task that has one, a new length for a task that
    /// has an entry, and the end of the countdown of a task whose length is now zero or less.
    pub fn apply_list_fields(&mut self, tasks: &[Task], fx: &mut Vec<Effect>) {
        for task in tasks {
            let id = task.task_id.as_str();
            if let Some(deadline) = task
                .deadline
                .filter(|value| *value != 0.0 && !value.is_nan())
            {
                self.deadlines.insert(id, deadline);
            }
            if self.entries.contains_key(id) && task.status != aiia_types::TaskStatus::Completed {
                if let Some(timeout) = task.auto_resubmit_timeout {
                    if timeout <= 0 {
                        self.clear(id, fx);
                        self.deadlines.remove(id);
                    } else if let Some(entry) = self.entries.get_mut(id) {
                        entry.timeout = timeout as f64;
                    }
                }
                if let Some(remaining) = task.remaining_time
                    && let Some(entry) = self.entries.get_mut(id)
                {
                    entry.remaining = remaining as f64;
                }
            }
        }
    }

    fn has_running(&self) -> bool {
        self.entries.iter().any(|(_, entry)| entry.running)
    }

    fn stop_ticker_if_idle(&mut self, fx: &mut Vec<Effect>) {
        if self.has_running() {
            return;
        }
        if self.ticker {
            self.ticker = false;
            fx.push(Effect::ClearTimer {
                timer: Timer::Ticker,
            });
        }
    }

    fn ensure_ticker(&mut self, fx: &mut Vec<Effect>) {
        if self.ticker {
            return;
        }
        self.ticker = true;
        fx.push(Effect::SetTimer {
            timer: Timer::Ticker,
            delay_ms: TICK_MS,
            repeat: true,
        });
    }

    /// `startTaskCountdown`. The length is `total`, or `remaining` when `total` is zero, NaN or
    /// missing. An entry that exists is dropped first, which stops the ticker for a moment when it
    /// was the only one.
    pub fn start(
        &mut self,
        task_id: &str,
        remaining: f64,
        total: Option<f64>,
        fx: &mut Vec<Effect>,
    ) {
        let timeout = match total {
            Some(total) if total != 0.0 && !total.is_nan() => total,
            _ => remaining,
        };
        self.clear(task_id, fx);
        self.entries.insert(
            task_id,
            Entry {
                remaining,
                timeout,
                running: true,
            },
        );
        self.ensure_ticker(fx);
    }

    /// `_clearTaskCountdown`. An empty id is ignored, as in the old page.
    pub fn clear(&mut self, task_id: &str, fx: &mut Vec<Effect>) {
        if task_id.is_empty() || !self.entries.contains_key(task_id) {
            return;
        }
        self.entries.remove(task_id);
        self.stop_ticker_if_idle(fx);
    }

    /// The countdown part of `clearTaskLocalState`: the entry, the deadline and the mark of the last
    /// automatic answer. The page clears what the composer saved for the task itself.
    pub fn forget_task(&mut self, task_id: &str, fx: &mut Vec<Effect>) {
        if task_id.is_empty() {
            return;
        }
        if self.entries.contains_key(task_id) {
            self.clear(task_id, fx);
        }
        self.deadlines.remove(task_id);
        self.attempts.remove(task_id);
    }

    /// A keystroke in the answer box of the task on screen.
    pub fn typed(&mut self, now_ms: i64, active: Option<&str>) {
        self.typing_at_ms = now_ms as f64;
        self.typing_task = active.filter(|id| !id.is_empty()).map(str::to_owned);
    }

    /// `isUserActivelyTyping`: somebody typed in the task on screen within the last 10 seconds.
    /// A keystroke made when no task was on screen counts for the task that comes next.
    pub fn is_typing(&self, now_ms: i64, active: Option<&str>) -> bool {
        if let Some(owner) = self.typing_task.as_deref()
            && Some(owner) != active
        {
            return false;
        }
        self.typing_at_ms > 0.0 && (now_ms as f64) - self.typing_at_ms < TYPING_HOLD_IDLE_MS
    }

    /// The tick of the shared timer: every running countdown is brought up to date in turn.
    pub fn tick_all(&mut self, facts: &Facts<'_>, fx: &mut Vec<Effect>) {
        for task_id in self.entries.keys() {
            self.tick(&task_id, facts, fx);
        }
        self.stop_ticker_if_idle(fx);
    }

    fn tick(&mut self, task_id: &str, facts: &Facts<'_>, fx: &mut Vec<Effect>) {
        let Some(entry) = self.entries.get(task_id).copied() else {
            return;
        };
        if !entry.running {
            return;
        }
        let deadline = self.deadlines.get(task_id).copied();
        let remaining = remaining_at(
            deadline,
            entry.remaining,
            facts.now_ms as f64,
            self.offset_s,
        );
        if let Some(slot) = self.entries.get_mut(task_id) {
            slot.remaining = remaining;
        }
        if !facts.hidden {
            let total = or_default_total(entry.timeout);
            fx.push(Effect::Draw {
                task_id: task_id.to_owned(),
                remaining,
                offset: ring_offset(remaining, total),
            });
        }
        self.maybe_extend(task_id, remaining, facts, fx);
        if remaining <= 0.0 {
            // While the server may still extend, a person who is typing keeps the task. Once it
            // has refused, what was typed goes out instead.
            if facts.active == Some(task_id)
                && self.is_typing(facts.now_ms, facts.active)
                && !self.blocked.contains_key(task_id)
            {
                return;
            }
            if let Some(slot) = self.entries.get_mut(task_id) {
                slot.running = false;
            }
            self.stop_ticker_if_idle(fx);
            self.auto_submit(facts.now_ms, task_id, fx);
        }
    }

    /// The page is visible again. Every running countdown is drawn from what it holds.
    pub fn redraw_all(&self, hidden: bool, fx: &mut Vec<Effect>) {
        if hidden {
            return;
        }
        for (task_id, entry) in self.entries.iter() {
            if !entry.running {
                continue;
            }
            let (remaining, offset) = redraw_numbers(entry.remaining, entry.timeout);
            fx.push(Effect::Draw {
                task_id: task_id.to_owned(),
                remaining,
                offset,
            });
        }
    }

    /// `maybeAutoExtendCountdownForTyping`: ask the server for 60 more seconds when the task on
    /// screen is within 15 seconds of its end and somebody is typing in it. At most one request is
    /// in flight, and two are at least 6 seconds apart whether the first one worked or not. A task
    /// that the server refused with `extends_limit_reached` is not asked again.
    fn maybe_extend(
        &mut self,
        task_id: &str,
        remaining: f64,
        facts: &Facts<'_>,
        fx: &mut Vec<Effect>,
    ) {
        if facts.active != Some(task_id) {
            return;
        }
        // `!(x <= n)` also rejects NaN.
        if remaining
            .partial_cmp(&TYPING_HOLD_TRIGGER_S)
            .is_none_or(|order| order.is_gt())
        {
            return;
        }
        if !self.is_typing(facts.now_ms, facts.active) {
            return;
        }
        if self.extend_in_flight || self.blocked.contains_key(task_id) {
            return;
        }
        if (facts.now_ms as f64) < self.extend_next_at_ms {
            return;
        }
        let Some(task) = facts.tasks.iter().find(|task| task.task_id == task_id) else {
            return;
        };
        if task.auto_resubmit_timeout.unwrap_or(0) <= 0 {
            return;
        }
        self.extend_in_flight = true;
        self.extend_next_at_ms = facts.now_ms as f64 + TYPING_EXTEND_MIN_GAP_MS;
        fx.push(Effect::Extend {
            task_id: task_id.to_owned(),
        });
    }

    /// The answer of the extension request, or its failure (`body` is `None` then, and `ok` is
    /// false). A refusal with the limit code blocks the task. An accepted extension moves the
    /// deadline and updates the entry and the task in the list.
    pub fn extend_done(
        &mut self,
        now_ms: i64,
        task_id: &str,
        ok: bool,
        body: Option<&ExtendResult>,
        tasks: &mut [Task],
    ) {
        match body {
            Some(result) if ok && result.success => {
                let new_remaining = result.new_remaining_time.map(|value| value as f64);
                let new_timeout = result.new_auto_resubmit_timeout.map(|value| value as f64);
                let adjusted_now = now_ms as f64 / 1000.0 + truthy_or_zero(self.offset_s);
                self.deadlines
                    .insert(task_id, adjusted_now + new_remaining.unwrap_or(f64::NAN));
                if let Some(entry) = self.entries.get_mut(task_id) {
                    entry.remaining = new_remaining.unwrap_or(f64::NAN);
                    entry.timeout = new_timeout.unwrap_or(f64::NAN);
                }
                if let Some(task) = tasks.iter_mut().find(|task| task.task_id == task_id) {
                    task.auto_resubmit_timeout = result.new_auto_resubmit_timeout;
                    task.remaining_time = result.new_remaining_time;
                }
            }
            Some(result) => {
                if result.code.as_deref() == Some(ExtendResult::LIMIT_REACHED) {
                    self.blocked.insert(task_id, ());
                }
            }
            None => {}
        }
        self.extend_in_flight = false;
    }

    /// The gate of `autoSubmitTask`: a task is tried at most once in 30 seconds. A mark that lies in
    /// the future, written by a clock that has been set back, holds the task until the clock
    /// catches up. The mark is written when the gate lets the call through.
    pub fn auto_submit(&mut self, now_ms: i64, task_id: &str, fx: &mut Vec<Effect>) {
        let now = now_ms as f64;
        if let Some(last) = self.attempts.get(task_id)
            && *last > 0.0
            && now - last < AUTO_SUBMIT_RETRY_MS
        {
            return;
        }
        self.attempts.insert(task_id, now);
        fx.push(Effect::AutoSubmit {
            task_id: task_id.to_owned(),
        });
    }
}

/// What the page sends when a countdown ends.
#[derive(Debug, Clone, PartialEq, Eq, serde::Serialize)]
pub struct Answer {
    pub text: String,
    pub options: Vec<String>,
    pub images: usize,
    /// True when the answer is the resubmit prompt alone, which the server counts as "nobody
    /// answered" (`auto_resubmit=1`).
    pub only_prompt: bool,
}

/// What `autoSubmitTask` does after its gate and after the images are ready.
#[derive(Debug, Clone, PartialEq, Eq, serde::Serialize)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum AutoAnswer {
    /// Typed text, ticked options or images are an answer.
    Send { answer: Answer },
    /// Nothing was entered. Fetch the resubmit prompt and call [`prompt_answer`].
    NeedPrompt,
}

/// The first half of the answer. `typed` is [`typed_feedback`], `options` is [`chosen_options`] and
/// `images` counts the images that have a file after compression. The text goes out as typed, with
/// its edges.
pub fn auto_answer(typed: &str, options: Vec<String>, images: usize) -> AutoAnswer {
    if !js::trim(typed).is_empty() || !options.is_empty() || images > 0 {
        AutoAnswer::Send {
            answer: Answer {
                text: typed.to_owned(),
                options,
                images,
                only_prompt: false,
            },
        }
    } else {
        AutoAnswer::NeedPrompt
    }
}

/// The second half: the resubmit prompt of the configuration, sent alone and marked. Without one
/// the page sends nothing.
pub fn prompt_answer(resubmit_prompt: Option<&str>) -> Option<Answer> {
    resubmit_prompt
        .filter(|text| !text.is_empty())
        .map(|text| Answer {
            text: text.to_owned(),
            options: Vec::new(),
            images: 0,
            only_prompt: true,
        })
}

/// `collectTypedFeedbackForTask`. `on_screen` says that the task is the one on screen. `live` is
/// the value of the answer box, when the box exists and holds a string. `saved` is the text that the
/// composer saved for the task, when that is a string. Text in the box with something other than
/// white space in it wins, but only for the task on screen. Else the saved text is used, even when
/// it is blank, and else there is none.
pub fn typed_feedback(on_screen: bool, live: Option<&str>, saved: Option<&str>) -> String {
    if on_screen
        && let Some(live) = live
        && !js::trim(live).is_empty()
    {
        return live.to_owned();
    }
    saved.unwrap_or("").to_owned()
}

/// One option box of a task, as it is drawn or as it was saved.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct OptionBox {
    pub label: String,
    pub checked: bool,
    /// Whether the AI pre-checked this box.
    pub recommended: bool,
}

/// The rule of `collectSelectedOptionsForTask` once the boxes are known. A box that stands as the AI
/// recommended it is the AI's own suggestion and not an answer. When every box does, nothing was
/// chosen. When any box differs, the reviewer chose, and every checked box counts, recommended
/// ones too.
pub fn chosen_options(boxes: &[OptionBox]) -> Vec<String> {
    let changed = boxes
        .iter()
        .any(|option| option.checked != option.recommended);
    if !changed {
        return Vec::new();
    }
    boxes
        .iter()
        .filter(|option| option.checked)
        .map(|option| option.label.clone())
        .collect()
}

/// The check boxes on screen, with the task that they were drawn for
/// (`container.dataset.renderedTaskId`). A page without an options container, or with one that
/// cannot list its boxes, passes none.
#[derive(Debug, Clone, Copy)]
pub struct DrawnOptions<'a> {
    pub rendered_for: Option<&'a str>,
    pub boxes: &'a [OptionBox],
}

/// What is known of the options of a task that is not drawn: the labels and the pre-checked flags
/// that its details gave (`rememberTaskOptionSet`), and the ticks that the composer saved
/// (`taskOptionsStates`). The ticks are a list in the order of the boxes, or an object whose keys
/// are the ids of the boxes (`option-0`) or the positions.
#[derive(Debug, Clone, Copy)]
pub struct SavedOptions<'a> {
    pub options: &'a [String],
    /// Whether the AI pre-checked each option. A flag that is missing counts as no.
    pub defaults: &'a [bool],
    pub ticks: Option<&'a Value>,
}

/// Whether the saved ticks hold a tick for the box at `index`: `states["option-" + index] ||
/// states[index]`.
fn saved_tick(ticks: &Value, index: usize) -> bool {
    let by_id = match ticks {
        Value::Object(map) => map.get(&format!("option-{index}")),
        _ => None,
    };
    let by_position = match ticks {
        Value::Array(items) => items.get(index),
        Value::Object(map) => map.get(&index.to_string()),
        _ => None,
    };
    by_id.is_some_and(js::truthy) || by_position.is_some_and(js::truthy)
}

/// The boxes of a task that is not drawn. Without saved ticks every box stands as the AI
/// recommended it.
pub fn saved_option_boxes(saved: &SavedOptions<'_>) -> Vec<OptionBox> {
    let ticks = saved.ticks.filter(|value| js::truthy(value));
    saved
        .options
        .iter()
        .enumerate()
        .map(|(index, label)| {
            let recommended = saved.defaults.get(index).copied() == Some(true);
            let checked = match ticks {
                Some(ticks) => saved_tick(ticks, index),
                None => recommended,
            };
            OptionBox {
                label: label.clone(),
                checked,
                recommended,
            }
        })
        .collect()
}

/// `collectSelectedOptionsForTask`. The boxes on screen count when the task is the one on screen
/// and they were drawn for it and there is at least one. Else the task's remembered options are
/// compared with its saved ticks, because the list of tasks carries no options.
pub fn selected_options(
    task_id: &str,
    on_screen: bool,
    drawn: Option<DrawnOptions<'_>>,
    saved: Option<SavedOptions<'_>>,
) -> Vec<String> {
    if on_screen
        && let Some(drawn) = drawn
        && drawn.rendered_for == Some(task_id)
        && !drawn.boxes.is_empty()
    {
        return chosen_options(drawn.boxes);
    }
    saved
        .map(|saved| chosen_options(&saved_option_boxes(&saved)))
        .unwrap_or_default()
}

#[cfg(test)]
mod tests {
    use super::*;
    use aiia_types::TaskStatus;

    fn task(id: &str, timeout: Option<i64>) -> Task {
        Task {
            task_id: id.to_owned(),
            status: TaskStatus::Active,
            auto_resubmit_timeout: timeout,
            ..Task::default()
        }
    }

    fn facts<'a>(now_ms: i64, active: Option<&'a str>, tasks: &'a [Task]) -> Facts<'a> {
        Facts {
            now_ms,
            hidden: false,
            active,
            tasks,
        }
    }

    #[test]
    fn the_time_left_is_the_deadline_minus_the_servers_clock() {
        // The server's clock runs 100 s ahead of this page's clock.
        assert_eq!(
            remaining_at(Some(1_000_160.0), 7.0, 1_000_000_000.0 - 100_000.0, 100.0),
            160.0
        );
        assert_eq!(
            remaining_at(Some(1_000_000.5), 7.0, 1_000_000_000.0, 0.0),
            0.0
        );
    }

    #[test]
    fn a_deadline_in_the_past_stops_at_zero() {
        assert_eq!(remaining_at(Some(10.0), 7.0, 1_000_000_000.0, 0.0), 0.0);
    }

    #[test]
    fn without_a_deadline_one_second_goes_per_tick_and_zero_is_the_floor() {
        assert_eq!(remaining_at(None, 7.0, 0.0, 0.0), 6.0);
        assert_eq!(remaining_at(Some(0.0), 7.0, 0.0, 0.0), 6.0);
        assert_eq!(remaining_at(None, 0.0, 0.0, 0.0), 0.0);
        assert!(remaining_at(None, f64::NAN, 0.0, 0.0).is_nan());
    }

    #[test]
    fn a_countdown_ends_at_zero_and_the_ticker_stops() {
        let mut countdowns = Countdowns::new();
        let mut fx = Vec::new();
        countdowns.start("a", 1.0, Some(10.0), &mut fx);
        assert!(matches!(
            fx[0],
            Effect::SetTimer {
                timer: Timer::Ticker,
                ..
            }
        ));
        fx.clear();
        let tasks = [task("a", Some(10))];
        countdowns.tick_all(&facts(1_000, Some("a"), &tasks), &mut fx);
        assert!(
            fx.iter()
                .any(|effect| matches!(effect, Effect::AutoSubmit { task_id } if task_id == "a"))
        );
        assert!(fx.iter().any(|effect| matches!(
            effect,
            Effect::ClearTimer {
                timer: Timer::Ticker
            }
        )));
        assert!(!countdowns.is_running("a"));
    }

    #[test]
    fn a_task_in_the_background_is_answered_when_its_time_is_up() {
        let mut countdowns = Countdowns::new();
        let mut fx = Vec::new();
        countdowns.start("b", 1.0, Some(10.0), &mut fx);
        fx.clear();
        let tasks = [task("a", Some(10)), task("b", Some(10))];
        countdowns.tick_all(&facts(0, Some("a"), &tasks), &mut fx);
        assert!(
            fx.iter()
                .any(|effect| matches!(effect, Effect::AutoSubmit { task_id } if task_id == "b"))
        );
    }

    #[test]
    fn typing_holds_the_task_on_screen_at_zero_and_asks_for_more() {
        let mut countdowns = Countdowns::new();
        let mut fx = Vec::new();
        countdowns.start("a", 1.0, Some(10.0), &mut fx);
        countdowns.typed(500, Some("a"));
        fx.clear();
        let tasks = [task("a", Some(10))];
        countdowns.tick_all(&facts(1_000, Some("a"), &tasks), &mut fx);
        assert!(
            fx.iter()
                .any(|effect| matches!(effect, Effect::Extend { .. }))
        );
        assert!(
            !fx.iter()
                .any(|effect| matches!(effect, Effect::AutoSubmit { .. }))
        );
        assert!(countdowns.is_running("a"));
    }

    #[test]
    fn a_refused_extension_lets_the_countdown_end() {
        let mut countdowns = Countdowns::new();
        let mut fx = Vec::new();
        countdowns.start("a", 1.0, Some(10.0), &mut fx);
        countdowns.typed(500, Some("a"));
        let mut tasks = [task("a", Some(10))];
        countdowns.tick_all(&facts(1_000, Some("a"), &tasks), &mut fx);
        let refused = ExtendResult {
            success: false,
            code: Some("extends_limit_reached".to_owned()),
            ..ExtendResult::default()
        };
        countdowns.extend_done(1_200, "a", false, Some(&refused), &mut tasks);
        fx.clear();
        countdowns.tick_all(&facts(7_500, Some("a"), &tasks), &mut fx);
        assert!(
            fx.iter()
                .any(|effect| matches!(effect, Effect::AutoSubmit { .. }))
        );
        assert!(
            !fx.iter()
                .any(|effect| matches!(effect, Effect::Extend { .. }))
        );
    }

    #[test]
    fn two_extensions_are_at_least_six_seconds_apart() {
        let mut countdowns = Countdowns::new();
        let mut fx = Vec::new();
        countdowns.start("a", 100.0, Some(100.0), &mut fx);
        countdowns.set_deadline("a", 1_010.0);
        countdowns.typed(999_000, Some("a"));
        let mut tasks = [task("a", Some(100))];
        fx.clear();
        countdowns.tick_all(&facts(1_000_000, Some("a"), &tasks), &mut fx);
        assert_eq!(
            fx.iter()
                .filter(|e| matches!(e, Effect::Extend { .. }))
                .count(),
            1
        );
        let failed = ExtendResult::default();
        countdowns.extend_done(1_000_100, "a", false, Some(&failed), &mut tasks);
        fx.clear();
        countdowns.typed(1_003_000, Some("a"));
        countdowns.tick_all(&facts(1_005_900, Some("a"), &tasks), &mut fx);
        assert!(!fx.iter().any(|e| matches!(e, Effect::Extend { .. })));
        countdowns.typed(1_006_000, Some("a"));
        countdowns.tick_all(&facts(1_006_000, Some("a"), &tasks), &mut fx);
        assert!(fx.iter().any(|e| matches!(e, Effect::Extend { .. })));
    }

    #[test]
    fn a_keystroke_belongs_to_the_task_it_was_made_in() {
        let mut countdowns = Countdowns::new();
        countdowns.typed(1_000, Some("a"));
        assert!(countdowns.is_typing(2_000, Some("a")));
        assert!(!countdowns.is_typing(2_000, Some("b")));
        assert!(!countdowns.is_typing(2_000, None));
        assert!(!countdowns.is_typing(11_000, Some("a")));
        countdowns.typed(1_000, None);
        assert!(countdowns.is_typing(2_000, Some("b")));
    }

    #[test]
    fn a_task_is_answered_once_in_thirty_seconds() {
        let mut countdowns = Countdowns::new();
        let mut fx = Vec::new();
        countdowns.auto_submit(100_000, "a", &mut fx);
        countdowns.auto_submit(129_999, "a", &mut fx);
        assert_eq!(fx.len(), 1);
        countdowns.auto_submit(130_000, "a", &mut fx);
        assert_eq!(fx.len(), 2);
        // A clock that was set back holds the task until it catches up.
        countdowns.auto_submit(100_000, "a", &mut fx);
        assert_eq!(fx.len(), 2);
    }

    #[test]
    fn the_ring_after_a_hidden_stretch_is_whole_and_never_negative() {
        let (shown, offset) = redraw_numbers(-3.0, 60.0);
        assert_eq!(shown, 0.0);
        assert_eq!(offset, ring_circumference());
        let (shown, _) = redraw_numbers(12.7, 60.0);
        assert_eq!(shown, 12.0);
        let (shown, offset) = redraw_numbers(f64::NAN, -5.0);
        assert_eq!(shown, 0.0);
        assert_eq!(offset, ring_circumference() * (1.0 - 0.0 / -5.0));
    }

    #[test]
    fn something_typed_is_an_answer_and_nothing_gets_the_prompt() {
        assert!(matches!(
            auto_answer("hello", vec![], 0),
            AutoAnswer::Send { .. }
        ));
        assert!(matches!(
            auto_answer("  ", vec!["A".to_owned()], 0),
            AutoAnswer::Send { .. }
        ));
        assert!(matches!(
            auto_answer("", vec![], 2),
            AutoAnswer::Send { .. }
        ));
        assert_eq!(auto_answer(" \u{feff}", vec![], 0), AutoAnswer::NeedPrompt);
        let sent = prompt_answer(Some("go on")).unwrap();
        assert!(sent.only_prompt);
        assert_eq!(prompt_answer(Some("")), None);
        assert_eq!(prompt_answer(None), None);
    }

    #[test]
    fn options_that_stand_as_recommended_are_no_answer() {
        let boxes = |states: &[(bool, bool)]| -> Vec<OptionBox> {
            states
                .iter()
                .enumerate()
                .map(|(index, (checked, recommended))| OptionBox {
                    label: format!("o{index}"),
                    checked: *checked,
                    recommended: *recommended,
                })
                .collect()
        };
        assert!(chosen_options(&boxes(&[(true, true), (false, false)])).is_empty());
        assert_eq!(
            chosen_options(&boxes(&[(true, true), (true, false)])),
            ["o0", "o1"]
        );
        assert!(chosen_options(&boxes(&[(false, true)])).is_empty());
    }

    #[test]
    fn typed_text_on_screen_wins_unless_it_is_blank() {
        assert_eq!(typed_feedback(true, Some(" hi "), Some("old")), " hi ");
        assert_eq!(typed_feedback(true, Some("  "), Some("old")), "old");
        assert_eq!(typed_feedback(true, None, Some("old")), "old");
        assert_eq!(typed_feedback(true, Some(""), None), "");
        // The box belongs to the task on screen, not to this one.
        assert_eq!(typed_feedback(false, Some("box"), Some("old")), "old");
    }

    #[test]
    fn options_of_a_task_in_the_background_come_from_its_saved_ticks() {
        fn saved<'a>(
            options: &'a [String],
            defaults: &'a [bool],
            ticks: Option<&'a Value>,
        ) -> SavedOptions<'a> {
            SavedOptions {
                options,
                defaults,
                ticks,
            }
        }
        let options = ["A".to_owned(), "B".to_owned(), "C".to_owned()];
        let defaults = [true, false];
        // No ticks saved: every box stands as recommended.
        assert!(
            selected_options("t", false, None, Some(saved(&options, &defaults, None))).is_empty()
        );
        // A list of ticks that differs from the recommendation.
        let list = serde_json::json!([true, true, false]);
        assert_eq!(
            selected_options(
                "t",
                false,
                None,
                Some(saved(&options, &defaults, Some(&list)))
            ),
            ["A", "B"]
        );
        // An object by the id of the box, and one by position.
        let named = serde_json::json!({"option-0": true, "option-2": 1});
        assert_eq!(
            selected_options(
                "t",
                false,
                None,
                Some(saved(&options, &defaults, Some(&named)))
            ),
            ["A", "C"]
        );
        let numbered = serde_json::json!({"1": true});
        assert_eq!(
            selected_options(
                "t",
                false,
                None,
                Some(saved(&options, &defaults, Some(&numbered)))
            ),
            ["B"]
        );
        // A saved list that equals the recommendation is no choice.
        let same = serde_json::json!([true, false, false]);
        assert!(
            selected_options(
                "t",
                false,
                None,
                Some(saved(&options, &defaults, Some(&same)))
            )
            .is_empty()
        );
    }

    #[test]
    fn boxes_on_screen_count_only_for_the_task_they_were_drawn_for() {
        let boxes = [OptionBox {
            label: "A".to_owned(),
            checked: true,
            recommended: false,
        }];
        let drawn = |rendered_for| DrawnOptions {
            rendered_for,
            boxes: &boxes,
        };
        assert_eq!(
            selected_options("t", true, Some(drawn(Some("t"))), None),
            ["A"]
        );
        assert!(selected_options("t", true, Some(drawn(Some("other"))), None).is_empty());
        assert!(selected_options("t", true, Some(drawn(None)), None).is_empty());
        assert!(selected_options("t", false, Some(drawn(Some("t"))), None).is_empty());
    }
}

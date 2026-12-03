//! The lock that a manual tab switch holds. Port of the timing rules of `switchTask` in
//! `multi_task.js`.
//!
//! A click on a tab closes the lock. While it is closed, the live updates do not take the switch
//! back with an older task list. The lock opens when the server has answered the activation and
//! 200 ms have passed since the click, or after 15 s whatever happened. Only the newest switch
//! opens it, so a switch that a newer one overtook never does.
//!
//! The machine owns no timer. A call returns the effects that the page must carry out, in order,
//! and the page calls back when a timer fires or the activation ends. Time is not an argument
//! because the machine never reads it.
//!
//! One timer is shared by all switches, as in the old page: a new switch clears the 200 ms timer
//! of the one before. A switch that was overtaken has no use for it.

/// How long the lock stays closed at least.
pub const MIN_LOCK_MS: u32 = 200;
/// How long the lock stays closed at most. The request of the activation gives up after 10 s.
pub const MAX_LOCK_MS: u32 = 15_000;
/// How long a read waits after a failed activation. It is the minimum plus 50 ms.
pub const RECOVER_READ_DELAY_MS: u32 = MIN_LOCK_MS + 50;
/// The activation request gives up after this long.
pub const ACTIVATE_TIMEOUT_MS: u32 = 10_000;

/// What the page does next. The order of a list is the order of the old code.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Effect {
    /// Start the timer that forces the lock open for this switch.
    SetCap { seq: u64 },
    /// Stop the timer that forces the lock open for this switch.
    ClearCap { seq: u64 },
    /// Start the 200 ms timer of this switch. It replaces the timer of the switch before, which
    /// the page must have cleared by then.
    SetMinimum { seq: u64 },
    /// Clear the 200 ms timer that is still pending, when there is one.
    ClearMinimum,
    /// Dispatch `taskSwitchStart` on `window`.
    Started { task_id: String },
    /// Dispatch `taskSwitchComplete` on `window`. The reads that the lock held back follow.
    Completed { task_id: String },
    /// Tell the reader that the server refused the switch.
    SwitchFailed,
    /// Read the task list once after `RECOVER_READ_DELAY_MS`, because the server did not take
    /// the switch and the page shows a task that is not the active one there.
    RecoverRead,
}

/// The switch whose lock is still closed.
#[derive(Debug, Clone, PartialEq, Eq)]
struct Closed {
    seq: u64,
    task_id: String,
    answered: bool,
    minimum_passed: bool,
}

/// `isManualSwitching` and `manualSwitchSeq` with the state of the newest switch.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct SwitchLock {
    seq: u64,
    switching: bool,
    newest: Option<Closed>,
}

impl SwitchLock {
    pub fn new() -> Self {
        Self::default()
    }

    /// `isManualSwitching`.
    pub fn is_switching(&self) -> bool {
        self.switching
    }

    /// `manualSwitchSeq`: how many switches began.
    pub fn seq(&self) -> u64 {
        self.seq
    }

    /// The first half of `switchTask`: the lock closes. Returns the number of this switch and the
    /// effects up to the 200 ms timer. The page makes the switch itself between the start event and
    /// the timer.
    pub fn begin(&mut self, task_id: &str) -> (u64, Vec<Effect>) {
        self.switching = true;
        self.seq += 1;
        let seq = self.seq;
        self.newest = Some(Closed {
            seq,
            task_id: task_id.to_owned(),
            answered: false,
            minimum_passed: false,
        });
        let effects = vec![
            Effect::SetCap { seq },
            Effect::Started {
                task_id: task_id.to_owned(),
            },
            Effect::ClearMinimum,
            Effect::SetMinimum { seq },
        ];
        (seq, effects)
    }

    /// The request of the activation ended. `ok` says whether the server answered with a body that
    /// has a true `success`. `task_id` is the task this switch asked for and `active` is the task
    /// that is on screen now.
    pub fn activation_ended(
        &mut self,
        seq: u64,
        task_id: &str,
        ok: bool,
        active: Option<&str>,
    ) -> Vec<Effect> {
        let mut effects = Vec::new();
        if !ok && active == Some(task_id) {
            effects.push(Effect::SwitchFailed);
            effects.push(Effect::RecoverRead);
        }
        if let Some(closed) = self.newest.as_mut().filter(|closed| closed.seq == seq) {
            closed.answered = true;
        }
        self.try_open(seq, false, &mut effects);
        effects
    }

    /// The 200 ms timer of switch `seq` fired.
    pub fn minimum_passed(&mut self, seq: u64) -> Vec<Effect> {
        if let Some(closed) = self.newest.as_mut().filter(|closed| closed.seq == seq) {
            closed.minimum_passed = true;
        }
        let mut effects = Vec::new();
        self.try_open(seq, false, &mut effects);
        effects
    }

    /// The 15 s timer of switch `seq` fired.
    pub fn cap_reached(&mut self, seq: u64) -> Vec<Effect> {
        let mut effects = Vec::new();
        self.try_open(seq, true, &mut effects);
        effects
    }

    /// `openLock`: only the newest switch opens, and without `force` only when the server has
    /// answered and the minimum has passed.
    fn try_open(&mut self, seq: u64, force: bool, effects: &mut Vec<Effect>) {
        let Some(closed) = self.newest.as_ref().filter(|closed| closed.seq == seq) else {
            return;
        };
        let ready = force || (closed.answered && closed.minimum_passed);
        if !ready {
            return;
        }
        effects.push(Effect::ClearCap { seq });
        effects.push(Effect::Completed {
            task_id: closed.task_id.clone(),
        });
        self.switching = false;
        self.newest = None;
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn kinds(effects: &[Effect]) -> Vec<&'static str> {
        effects
            .iter()
            .map(|effect| match effect {
                Effect::SetCap { .. } => "set-cap",
                Effect::ClearCap { .. } => "clear-cap",
                Effect::SetMinimum { .. } => "set-minimum",
                Effect::ClearMinimum => "clear-minimum",
                Effect::Started { .. } => "started",
                Effect::Completed { .. } => "completed",
                Effect::SwitchFailed => "switch-failed",
                Effect::RecoverRead => "recover-read",
            })
            .collect()
    }

    #[test]
    fn a_switch_opens_when_it_is_answered_and_the_minimum_has_passed() {
        let mut lock = SwitchLock::new();
        let (seq, began) = lock.begin("a");
        assert_eq!(
            kinds(&began),
            ["set-cap", "started", "clear-minimum", "set-minimum"]
        );
        assert!(lock.is_switching());
        assert!(lock.minimum_passed(seq).is_empty());
        let done = lock.activation_ended(seq, "a", true, Some("a"));
        assert_eq!(kinds(&done), ["clear-cap", "completed"]);
        assert!(!lock.is_switching());
    }

    #[test]
    fn the_answer_may_come_before_the_minimum() {
        let mut lock = SwitchLock::new();
        let (seq, _) = lock.begin("a");
        assert!(lock.activation_ended(seq, "a", true, Some("a")).is_empty());
        assert_eq!(kinds(&lock.minimum_passed(seq)), ["clear-cap", "completed"]);
    }

    #[test]
    fn only_the_newest_switch_opens_the_lock() {
        let mut lock = SwitchLock::new();
        let (first, _) = lock.begin("a");
        let (second, _) = lock.begin("b");
        assert_eq!((first, second), (1, 2));
        assert!(lock.minimum_passed(first).is_empty());
        assert!(
            lock.activation_ended(first, "a", true, Some("b"))
                .is_empty()
        );
        assert!(lock.cap_reached(first).is_empty());
        assert!(lock.is_switching());
        assert!(lock.minimum_passed(second).is_empty());
        let done = lock.activation_ended(second, "b", true, Some("b"));
        assert_eq!(
            done[1],
            Effect::Completed {
                task_id: "b".into()
            }
        );
    }

    #[test]
    fn the_cap_opens_the_lock_without_an_answer() {
        let mut lock = SwitchLock::new();
        let (seq, _) = lock.begin("a");
        assert_eq!(kinds(&lock.cap_reached(seq)), ["clear-cap", "completed"]);
        assert!(!lock.is_switching());
        assert!(
            lock.minimum_passed(seq).is_empty(),
            "a late timer does nothing"
        );
        assert!(lock.activation_ended(seq, "a", true, Some("a")).is_empty());
    }

    #[test]
    fn a_failed_activation_of_the_task_on_screen_asks_for_a_read() {
        let mut lock = SwitchLock::new();
        let (seq, _) = lock.begin("a");
        lock.minimum_passed(seq);
        let done = lock.activation_ended(seq, "a", false, Some("a"));
        assert_eq!(
            kinds(&done),
            ["switch-failed", "recover-read", "clear-cap", "completed"]
        );
    }

    #[test]
    fn a_failed_activation_of_a_task_that_is_not_on_screen_is_silent() {
        let mut lock = SwitchLock::new();
        let (seq, _) = lock.begin("a");
        let done = lock.activation_ended(seq, "a", false, Some("b"));
        assert!(done.is_empty());
        let done = lock.activation_ended(seq, "a", false, None);
        assert!(done.is_empty());
    }
}

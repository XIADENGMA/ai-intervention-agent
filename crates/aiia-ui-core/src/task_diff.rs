//! What a new task list means: which tasks came, which went, which one is active, what to
//! announce, and what each tab shows.
//!
//! These are the pure parts of `updateTasksList`, `_buildTaskTabRenderState` and `createTaskTab` in
//! `multi_task.js`. The page reads the list, and this module says what changed. It never touches
//! the page. The tab functions take the ids of the tabs that are on screen as an argument.

use std::collections::HashSet;
use std::f64::consts::PI;

use aiia_types::{Task, TaskStatus};
use serde::Serialize;
use serde_json::Value;

use crate::js;

/// Key of the session storage entry that holds the ids of the last list a tab showed.
pub const SEEN_TASK_IDS_KEY: &str = "aiia:seen-task-ids";
/// Key of the session storage entry that the offline page writes before it reloads the page.
pub const OFFLINE_RECOVERY_MARK_KEY: &str = "aiia:offline-recovered-at";
/// How long after the offline page wrote its mark the mark still counts, in milliseconds.
pub const OFFLINE_RECOVERY_MARK_FRESH_MS: f64 = 60_000.0;
/// How long a recovered page waits for the notification settings before it announces, in milliseconds.
pub const NOTIFICATION_SETTINGS_WAIT_MS: u32 = 3000;
/// The number that is shown with the ring when a task has no countdown timeout of its own.
pub const DEFAULT_RING_TOTAL: f64 = 240.0;
/// The radius of the countdown ring in a tab.
pub const RING_RADIUS: f64 = 9.0;
/// The stroke of the ring of the tab on screen.
pub const ACTIVE_RING_STROKE: &str = "rgba(255, 255, 255, 0.9)";
/// The stroke of the ring of every other tab.
pub const INACTIVE_RING_STROKE: &str = "rgba(217, 119, 87, 0.9)";
/// The longest tab label, in code points.
pub const TAB_LABEL_MAX_CODE_POINTS: usize = 16;
/// How many tab changes the page applies in place. More rebuild the whole bar.
pub const MAX_INCREMENTAL_TAB_CHANGES: usize = 2;
/// The key that `_t` answers with when the language file has no text for the new-task hint.
const NEW_TASKS_HINT_KEY: &str = "page.noContent.newTasks";

/// The tasks that came and the ids that went between two lists, both in list order.
#[derive(Debug, Clone, PartialEq)]
pub struct ListDiff<'a> {
    pub added: Vec<&'a Task>,
    pub removed_ids: Vec<&'a str>,
}

impl ListDiff<'_> {
    /// The ids of the added tasks.
    pub fn added_ids(&self) -> Vec<&str> {
        self.added
            .iter()
            .map(|task| task.task_id.as_str())
            .collect()
    }
}

/// `_buildTaskListDiff`. A task is new when its id is not in the old list, and gone when its id is
/// not in the new one. An id that shows twice shows twice in the answer.
pub fn list_diff<'a>(previous: &'a [Task], next: &'a [Task]) -> ListDiff<'a> {
    let old: HashSet<&str> = previous.iter().map(|task| task.task_id.as_str()).collect();
    let new: HashSet<&str> = next.iter().map(|task| task.task_id.as_str()).collect();
    ListDiff {
        added: next
            .iter()
            .filter(|task| !old.contains(task.task_id.as_str()))
            .collect(),
        removed_ids: previous
            .iter()
            .map(|task| task.task_id.as_str())
            .filter(|id| !new.contains(id))
            .collect(),
    }
}

/// A task is open until it is completed. A status that this build does not know counts as open.
pub fn is_open(task: &Task) -> bool {
    task.status != TaskStatus::Completed
}

/// What the page learns from a list besides its diff.
#[derive(Debug, Clone, PartialEq)]
pub struct RefreshState<'a> {
    /// The ids of the completed tasks. An empty id is left out.
    pub completed_ids: Vec<&'a str>,
    /// True when the list holds a task that is not completed.
    pub has_active_tasks: bool,
    /// The first open task that the server marks as active.
    pub server_active: Option<&'a Task>,
    /// The task to show: the server's active one, else the preferred one, else the first open one.
    pub next_active_id: Option<&'a str>,
}

/// `_buildTaskRefreshState`. `preferred` is the task on screen. Nothing counts as a task id that
/// is empty.
pub fn refresh_state<'a>(tasks: &'a [Task], preferred: Option<&str>) -> RefreshState<'a> {
    let preferred = preferred.filter(|id| !id.is_empty());
    let mut completed_ids = Vec::new();
    let mut has_active_tasks = false;
    let mut server_active: Option<&Task> = None;
    let mut preferred_open: Option<&Task> = None;
    let mut first_open: Option<&Task> = None;
    for task in tasks {
        let id = task.task_id.as_str();
        if !is_open(task) {
            if !id.is_empty() {
                completed_ids.push(id);
            }
            continue;
        }
        has_active_tasks = true;
        if first_open.is_none() && !id.is_empty() {
            first_open = Some(task);
        }
        if preferred_open.is_none() && preferred == Some(id) {
            preferred_open = Some(task);
        }
        if server_active.is_none() && task.status == TaskStatus::Active {
            server_active = Some(task);
        }
    }
    let fallback = preferred_open.or(first_open);
    let next_active_id = server_active
        .map(|task| task.task_id.as_str())
        .filter(|id| !id.is_empty())
        .or_else(|| {
            fallback
                .map(|task| task.task_id.as_str())
                .filter(|id| !id.is_empty())
        });
    RefreshState {
        completed_ids,
        has_active_tasks,
        server_active,
        next_active_id,
    }
}

/// The new tasks that are worth a message: open ones, and when `seen` is given (the first list of
/// a page that the offline page reloaded), only those that the tab did not show before the outage.
pub fn announced<'a>(added: &[&'a Task], seen: Option<&HashSet<String>>) -> Vec<&'a Task> {
    added
        .iter()
        .copied()
        .filter(|task| is_open(task))
        .filter(|task| seen.is_none_or(|ids| !ids.contains(&task.task_id)))
        .collect()
}

/// `_readSeenTaskIds`: the ids that the stored text holds, or nothing when there is no text, it is
/// not JSON, or it is not an array. Every entry is turned into text the way `String(x)` does.
///
/// Number text that overflows a double (`1e999`) and a lone surrogate in an escape are errors for
/// `serde_json` and not for `JSON.parse`. Such text is never written by this page.
pub fn parse_seen_ids(raw: Option<&str>) -> Option<HashSet<String>> {
    let raw = raw.filter(|text| !text.is_empty())?;
    match serde_json::from_str::<Value>(raw).ok()? {
        Value::Array(items) => Some(items.iter().map(js::to_js_string).collect()),
        _ => None,
    }
}

/// `_rememberSeenTaskIds`: the text to store for a list, which is the JSON array of its ids. An
/// empty id is left out.
pub fn seen_ids_text(tasks: &[Task]) -> String {
    let ids: Vec<&str> = tasks
        .iter()
        .map(|task| task.task_id.as_str())
        .filter(|id| !id.is_empty())
        .collect();
    // A list of plain text always serializes.
    serde_json::to_string(&ids).unwrap_or_else(|_| "[]".to_owned())
}

/// `_consumeOfflineRecoveryMark` without the storage calls: whether the mark that was read is a
/// number that lies at most a minute in the past. The page removes the mark whenever it read one.
pub fn offline_mark_is_fresh(raw: &str, now_ms: f64) -> bool {
    let age = now_ms - js::string_to_number(raw);
    (0.0..=OFFLINE_RECOVERY_MARK_FRESH_MS).contains(&age)
}

/// `_newTaskSummary`: the prompt of a task as the list carries it, or nothing when it is blank.
pub fn new_task_summary(task: &Task) -> &str {
    if js::trim(&task.prompt).is_empty() {
        ""
    } else {
        &task.prompt
    }
}

/// The text of the in-page new-task hint. `translated` is what the language lookup answered for
/// `page.noContent.newTasks`. It answers with the key itself when it has no text, and a hint must
/// not show a key.
pub fn hint_label(translated: &str, count: u32) -> String {
    if !translated.is_empty() && translated != NEW_TASKS_HINT_KEY {
        translated.to_owned()
    } else {
        let noun = if count == 1 { "question" } else { "questions" };
        format!("Received {count} new {noun}")
    }
}

/// The distance around the countdown ring, `2 * Math.PI * radius`.
pub fn ring_circumference() -> f64 {
    2.0 * PI * RING_RADIUS
}

/// The dash offset that draws `remaining` of `total` on the ring.
pub fn ring_offset(remaining: f64, total: f64) -> f64 {
    ring_circumference() * (1.0 - remaining / total)
}

/// `clampTabHeaderLabel`: the label without its edges, cut to 16 code points.
pub fn clamp_header_label(label: &str) -> String {
    js::trim(label)
        .chars()
        .take(TAB_LABEL_MAX_CODE_POINTS)
        .collect()
}

/// The words on a tab. The server's `header_label` when it has text, else the id split at its last
/// dash: a prefix of more than 12 UTF-16 units is cut to 11 and `... `, and the last part follows.
/// An id without a dash has an empty prefix, so the label starts with a space.
pub fn display_name(task: &Task) -> String {
    if let Some(label) = task.header_label.as_deref()
        && !js::trim(label).is_empty()
    {
        return clamp_header_label(label);
    }
    let (prefix, last) = task.task_id.rsplit_once('-').unwrap_or(("", &task.task_id));
    if js::utf16_len(prefix) > 12 {
        format!("{}... {last}", js::prefix_utf16(prefix, 11))
    } else {
        format!("{prefix} {last}")
    }
}

/// The text of the iteration badge, or nothing when the label is blank.
pub fn iteration_badge(task: &Task) -> Option<&str> {
    task.iteration_label
        .as_deref()
        .map(js::trim)
        .filter(|text| !text.is_empty())
}

/// True when the task has a countdown length of zero or less, which means that it has no ring.
pub fn countdown_is_off(task: &Task) -> bool {
    task.auto_resubmit_timeout
        .is_some_and(|timeout| timeout <= 0)
}

/// The countdown of a task as the page holds it: seconds left and the length in seconds.
#[derive(Debug, Clone, Copy, PartialEq, Serialize)]
pub struct Countdown {
    pub remaining: f64,
    pub timeout: f64,
}

/// The ring of a tab.
#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct Ring {
    /// The number in the ring and in its tooltip. It can be a fraction or NaN when the server gave odd numbers.
    pub remaining: f64,
    pub total: f64,
    pub circumference: f64,
    pub offset: f64,
    pub stroke: &'static str,
}

/// What a new tab holds.
#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct TabView {
    pub task_id: String,
    pub label: String,
    pub iteration: Option<String>,
    pub ring: Option<Ring>,
}

/// `createTaskTab` without the page: the label, the badge and the ring of one tab. `countdown` is
/// the entry that the page keeps for the task, if there is one. Without it the ring shows what the
/// list says.
pub fn tab_view(task: &Task, countdown: Option<Countdown>, active: Option<&str>) -> TabView {
    let ring = if is_open(task) && !countdown_is_off(task) {
        let (remaining, total) = match countdown {
            Some(entry) => (entry.remaining, or_default_total(entry.timeout)),
            None => (
                task.remaining_time
                    .or(task.auto_resubmit_timeout)
                    .map_or(DEFAULT_RING_TOTAL, |seconds| seconds as f64),
                task.auto_resubmit_timeout
                    .filter(|timeout| *timeout != 0)
                    .map_or(DEFAULT_RING_TOTAL, |timeout| timeout as f64),
            ),
        };
        let is_active = active == Some(task.task_id.as_str());
        Some(Ring {
            remaining,
            total,
            circumference: ring_circumference(),
            offset: ring_offset(remaining, total),
            stroke: if is_active {
                ACTIVE_RING_STROKE
            } else {
                INACTIVE_RING_STROKE
            },
        })
    } else {
        None
    };
    TabView {
        task_id: task.task_id.clone(),
        label: display_name(task),
        iteration: iteration_badge(task).map(str::to_owned),
        ring,
    }
}

/// `x || 240` for a length: zero and NaN are replaced.
pub fn or_default_total(timeout: f64) -> f64 {
    if timeout == 0.0 || timeout.is_nan() {
        DEFAULT_RING_TOTAL
    } else {
        timeout
    }
}

/// How the tab bar changes.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum TabsMode {
    /// The tabs on screen are the right ones. Only the active mark may move.
    Keep,
    /// A tab or two leave, a tab or two arrive, with their animations.
    Incremental,
    /// The bar is emptied and every tab is built again, each 60 ms after the one before.
    Rebuild,
}

/// What `renderTaskTabs` does to the bar.
#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct TabsPlan {
    /// True when no task is open. The bar is hidden and nothing else changes.
    pub hide: bool,
    pub mode: TabsMode,
    /// The ids of the tabs that leave (incremental only).
    pub remove: Vec<String>,
    /// The tabs to build and append: the new ones (incremental) or all of them (rebuild).
    pub create: Vec<TabView>,
    /// The id that the active mark goes to. It is set on every tab of the bar afterwards.
    pub active: Option<String>,
}

/// `_buildTaskTabRenderState` and the branches of `renderTaskTabs`. `existing` holds the ids of the
/// tabs on screen that are not leaving, in bar order. `countdown` looks up the entry that the page
/// keeps for a task.
pub fn tabs_plan(
    tasks: &[Task],
    existing: &[String],
    countdown: &dyn Fn(&str) -> Option<Countdown>,
    active: Option<&str>,
) -> TabsPlan {
    let open: Vec<&Task> = tasks.iter().filter(|task| is_open(task)).collect();
    let active_id = active.map(str::to_owned);
    if open.is_empty() {
        return TabsPlan {
            hide: true,
            mode: TabsMode::Keep,
            remove: Vec::new(),
            create: Vec::new(),
            active: active_id,
        };
    }
    let same = existing.len() == open.len()
        && existing
            .iter()
            .zip(&open)
            .all(|(shown, task)| *shown == task.task_id);
    if same {
        return TabsPlan {
            hide: false,
            mode: TabsMode::Keep,
            remove: Vec::new(),
            create: Vec::new(),
            active: active_id,
        };
    }
    let open_ids: HashSet<&str> = open.iter().map(|task| task.task_id.as_str()).collect();
    let shown_ids: HashSet<&str> = existing.iter().map(String::as_str).collect();
    let remove: Vec<String> = existing
        .iter()
        .filter(|id| !open_ids.contains(id.as_str()))
        .cloned()
        .collect();
    let added: Vec<&Task> = open
        .iter()
        .copied()
        .filter(|task| !shown_ids.contains(task.task_id.as_str()))
        .collect();
    let incremental =
        remove.len() + added.len() <= MAX_INCREMENTAL_TAB_CHANGES && !existing.is_empty();
    let view = |task: &Task| tab_view(task, countdown(&task.task_id), active);
    if incremental {
        TabsPlan {
            hide: false,
            mode: TabsMode::Incremental,
            remove,
            create: added.into_iter().map(view).collect(),
            active: active_id,
        }
    } else {
        TabsPlan {
            hide: false,
            mode: TabsMode::Rebuild,
            remove: Vec::new(),
            create: open.into_iter().map(view).collect(),
            active: active_id,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn task(id: &str, status: TaskStatus) -> Task {
        Task {
            task_id: id.to_owned(),
            status,
            ..Task::default()
        }
    }

    #[test]
    fn a_diff_lists_new_ids_and_gone_ids_in_list_order() {
        let before = [
            task("a", TaskStatus::Active),
            task("b", TaskStatus::Pending),
        ];
        let after = [
            task("b", TaskStatus::Active),
            task("c", TaskStatus::Pending),
            task("d", TaskStatus::Pending),
        ];
        let diff = list_diff(&before, &after);
        assert_eq!(diff.added_ids(), ["c", "d"]);
        assert_eq!(diff.removed_ids, ["a"]);
    }

    #[test]
    fn the_server_active_task_wins_over_the_one_on_screen() {
        let tasks = [
            task("a", TaskStatus::Pending),
            task("b", TaskStatus::Active),
            task("c", TaskStatus::Completed),
        ];
        let state = refresh_state(&tasks, Some("a"));
        assert_eq!(state.next_active_id, Some("b"));
        assert_eq!(state.completed_ids, ["c"]);
        assert!(state.has_active_tasks);
    }

    #[test]
    fn without_a_server_active_task_the_one_on_screen_stays() {
        let tasks = [
            task("a", TaskStatus::Pending),
            task("b", TaskStatus::Pending),
        ];
        assert_eq!(refresh_state(&tasks, Some("b")).next_active_id, Some("b"));
        assert_eq!(refresh_state(&tasks, Some("x")).next_active_id, Some("a"));
        assert_eq!(refresh_state(&tasks, None).next_active_id, Some("a"));
    }

    #[test]
    fn a_list_of_completed_tasks_has_no_active_task() {
        let tasks = [task("a", TaskStatus::Completed)];
        let state = refresh_state(&tasks, Some("a"));
        assert!(!state.has_active_tasks);
        assert_eq!(state.next_active_id, None);
    }

    #[test]
    fn a_task_with_an_empty_id_is_never_the_one_to_show() {
        let tasks = [task("", TaskStatus::Active), task("b", TaskStatus::Pending)];
        let state = refresh_state(&tasks, None);
        assert_eq!(state.next_active_id, Some("b"));
    }

    #[test]
    fn announcing_skips_completed_tasks_and_ids_seen_before() {
        let tasks = [
            task("a", TaskStatus::Pending),
            task("b", TaskStatus::Completed),
            task("c", TaskStatus::Pending),
        ];
        let added: Vec<&Task> = tasks.iter().collect();
        let all = announced(&added, None);
        assert_eq!(all.len(), 2);
        let seen: HashSet<String> = ["a".to_owned()].into();
        let fresh = announced(&added, Some(&seen));
        assert_eq!(fresh.len(), 1);
        assert_eq!(fresh[0].task_id, "c");
    }

    #[test]
    fn stored_ids_read_back_as_text() {
        let set = parse_seen_ids(Some(r#"["a",1,null,[1,2],true]"#)).unwrap();
        for id in ["a", "1", "null", "1,2", "true"] {
            assert!(set.contains(id), "{id}");
        }
        assert_eq!(parse_seen_ids(Some("{}")), None);
        assert_eq!(parse_seen_ids(Some("")), None);
        assert_eq!(parse_seen_ids(Some("not json")), None);
        assert_eq!(parse_seen_ids(None), None);
    }

    #[test]
    fn the_stored_ids_are_the_ids_of_the_list() {
        let tasks = [
            task("a", TaskStatus::Pending),
            task("", TaskStatus::Pending),
        ];
        assert_eq!(seen_ids_text(&tasks), r#"["a"]"#);
        assert_eq!(seen_ids_text(&[]), "[]");
    }

    #[test]
    fn the_offline_mark_counts_for_a_minute() {
        assert!(offline_mark_is_fresh("1000", 1000.0));
        assert!(offline_mark_is_fresh("1000", 61_000.0));
        assert!(!offline_mark_is_fresh("1000", 61_001.0));
        assert!(!offline_mark_is_fresh("1000", 999.0));
        assert!(!offline_mark_is_fresh("soon", 1000.0));
        assert!(offline_mark_is_fresh("", 5.0));
    }

    #[test]
    fn a_blank_prompt_says_nothing() {
        let mut item = task("a", TaskStatus::Pending);
        item.prompt = " \u{feff} ".to_owned();
        assert_eq!(new_task_summary(&item), "");
        item.prompt = "  hello ".to_owned();
        assert_eq!(new_task_summary(&item), "  hello ");
    }

    #[test]
    fn the_hint_never_shows_the_key() {
        assert_eq!(
            hint_label("page.noContent.newTasks", 1),
            "Received 1 new question"
        );
        assert_eq!(hint_label("", 3), "Received 3 new questions");
        assert_eq!(hint_label("3 neue Fragen", 3), "3 neue Fragen");
    }

    #[test]
    fn a_label_is_cut_by_code_points() {
        assert_eq!(clamp_header_label("  abc  "), "abc");
        let long = "😀".repeat(20);
        assert_eq!(clamp_header_label(&long), "😀".repeat(16));
    }

    #[test]
    fn a_tab_without_a_label_shows_the_id_split_at_its_last_dash() {
        let mut item = task("session-2026-1", TaskStatus::Pending);
        assert_eq!(display_name(&item), "session-2026 1");
        item.task_id = "a-very-long-prefix-here-9".to_owned();
        assert_eq!(display_name(&item), "a-very-long... 9");
        item.task_id = "plain".to_owned();
        assert_eq!(display_name(&item), " plain");
        item.header_label = Some("  Named  ".to_owned());
        assert_eq!(display_name(&item), "Named");
        item.header_label = Some("   ".to_owned());
        assert_eq!(display_name(&item), " plain");
    }

    #[test]
    fn a_task_with_no_countdown_gets_no_ring() {
        let mut item = task("a", TaskStatus::Pending);
        item.auto_resubmit_timeout = Some(0);
        assert!(tab_view(&item, None, None).ring.is_none());
        item.auto_resubmit_timeout = Some(60);
        item.status = TaskStatus::Completed;
        assert!(tab_view(&item, None, None).ring.is_none());
    }

    #[test]
    fn the_ring_of_the_active_tab_is_white() {
        let mut item = task("a", TaskStatus::Active);
        item.auto_resubmit_timeout = Some(100);
        item.remaining_time = Some(25);
        let ring = tab_view(&item, None, Some("a")).ring.unwrap();
        assert_eq!(ring.stroke, ACTIVE_RING_STROKE);
        assert_eq!(ring.remaining, 25.0);
        assert_eq!(ring.total, 100.0);
        let other = tab_view(&item, None, Some("b")).ring.unwrap();
        assert_eq!(other.stroke, INACTIVE_RING_STROKE);
    }

    fn no_countdown(_: &str) -> Option<Countdown> {
        None
    }

    #[test]
    fn up_to_two_changes_are_made_in_place() {
        let tasks = [
            task("a", TaskStatus::Active),
            task("b", TaskStatus::Pending),
        ];
        let shown = ["a".to_owned(), "c".to_owned()];
        let plan = tabs_plan(&tasks, &shown, &no_countdown, Some("a"));
        assert_eq!(plan.mode, TabsMode::Incremental);
        assert_eq!(plan.remove, ["c"]);
        assert_eq!(plan.create.len(), 1);
        assert_eq!(plan.create[0].task_id, "b");
    }

    #[test]
    fn three_changes_or_an_empty_bar_rebuild_the_bar() {
        let tasks = [
            task("a", TaskStatus::Active),
            task("b", TaskStatus::Pending),
            task("c", TaskStatus::Pending),
        ];
        let plan = tabs_plan(&tasks, &[], &no_countdown, None);
        assert_eq!(plan.mode, TabsMode::Rebuild);
        assert_eq!(plan.create.len(), 3);
        let shown = ["x".to_owned(), "y".to_owned(), "z".to_owned()];
        let plan = tabs_plan(&tasks, &shown, &no_countdown, None);
        assert_eq!(plan.mode, TabsMode::Rebuild);
    }

    #[test]
    fn the_same_tabs_in_the_same_order_are_kept() {
        let tasks = [
            task("a", TaskStatus::Active),
            task("b", TaskStatus::Pending),
        ];
        let shown = ["a".to_owned(), "b".to_owned()];
        assert_eq!(
            tabs_plan(&tasks, &shown, &no_countdown, None).mode,
            TabsMode::Keep
        );
        let swapped = ["b".to_owned(), "a".to_owned()];
        assert_ne!(
            tabs_plan(&tasks, &swapped, &no_countdown, None).mode,
            TabsMode::Keep
        );
    }

    #[test]
    fn a_list_without_open_tasks_hides_the_bar() {
        let tasks = [task("a", TaskStatus::Completed)];
        let plan = tabs_plan(&tasks, &["a".to_owned()], &no_countdown, None);
        assert!(plan.hide);
        assert!(plan.create.is_empty());
    }
}

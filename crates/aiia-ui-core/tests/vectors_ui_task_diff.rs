//! Replays `contract/vectors/ui_task_diff.json`: what `multi_task.js` decided for a task list.
//! Recorded by `tools/golden/js/ui_task_diff.mjs`.

use aiia_contract::vectors::{self, Replay};
use aiia_types::Task;
use aiia_ui_core::js;
use aiia_ui_core::task_diff::{self, Countdown, TabView, TabsMode};
use serde_json::{Value, json};

fn tasks(value: &Value) -> Vec<Task> {
    serde_json::from_value(value.clone()).expect("a list of tasks")
}

fn strings(value: &Value) -> Vec<String> {
    value
        .as_array()
        .expect("an array")
        .iter()
        .map(|item| item.as_str().expect("a string").to_owned())
        .collect()
}

/// A number that the recorder wrote as the text `NaN` because JSON cannot carry it.
fn number(value: &Value) -> f64 {
    match value {
        Value::String(text) if text == "NaN" => f64::NAN,
        other => other.as_f64().expect("a number"),
    }
}

fn countdown(value: &Value) -> Option<Countdown> {
    if value.is_null() {
        return None;
    }
    Some(Countdown {
        remaining: number(&value["remaining"]),
        timeout: number(&value["timeout"]),
    })
}

/// The tab as the recorder read it back from the elements the page built.
fn describe(view: &TabView) -> Value {
    let ring = view.ring.as_ref().map(|ring| {
        json!({
            "stroke": ring.stroke,
            "dasharray": js::number_to_string(ring.circumference),
            "dashoffset": js::number_to_string(ring.offset),
            "number": js::number_to_string(ring.remaining),
        })
    });
    json!({
        "task_id": view.task_id,
        "label": view.label,
        "iteration": view.iteration,
        "ring": ring,
    })
}

fn recorded(tab: &Value) -> Value {
    let ring = if tab["ring"].is_null() {
        Value::Null
    } else {
        let ring = &tab["ring"];
        json!({
            "stroke": ring["stroke"],
            "dasharray": ring["dasharray"],
            "dashoffset": ring["dashoffset"],
            "number": ring["number"],
        })
    };
    json!({
        "task_id": tab["task_id"],
        "label": tab["label"],
        "iteration": tab["iteration"],
        "ring": ring,
    })
}

#[test]
fn lists_diff_and_the_task_to_show_is_chosen_like_the_old_page() {
    let vectors = vectors::load("ui_task_diff").expect("the vectors are recorded");
    let mut replay = Replay::new();
    for case in vectors["diffs"].as_array().expect("diffs") {
        let (previous, next) = (tasks(&case["previous"]), tasks(&case["next"]));
        let diff = task_diff::list_diff(&previous, &next);
        let input = json!({"previous": case["previous"], "next": case["next"]});
        replay.check(
            "added ids",
            &input,
            &json!(diff.added_ids()),
            &case["added_ids"],
        );
        replay.check(
            "added tasks",
            &input,
            &json!(diff.added_ids()),
            &case["added_match"],
        );
        replay.check(
            "removed ids",
            &input,
            &json!(diff.removed_ids),
            &case["removed_ids"],
        );
    }
    for case in vectors["refreshes"].as_array().expect("refreshes") {
        let list = tasks(&case["tasks"]);
        let preferred = case["preferred"].as_str();
        let state = task_diff::refresh_state(&list, preferred);
        let input = json!({"tasks": case["tasks"], "preferred": case["preferred"]});
        replay.check(
            "completed ids",
            &input,
            &json!(state.completed_ids),
            &case["completed_ids"],
        );
        replay.check(
            "has active tasks",
            &input,
            &json!(state.has_active_tasks),
            &case["has_active_tasks"],
        );
        let index = state
            .server_active
            .and_then(|found| list.iter().position(|task| std::ptr::eq(task, found)));
        replay.check(
            "server active task",
            &input,
            &json!(index),
            &case["server_active_index"],
        );
        replay.check(
            "next active id",
            &input,
            &json!(state.next_active_id),
            &case["next_active_id"],
        );
    }
    replay.finish("ui_task_diff diff and refresh state");
}

#[test]
fn stored_ids_the_offline_mark_and_the_hint_match_the_old_page() {
    let vectors = vectors::load("ui_task_diff").expect("the vectors are recorded");
    let mut replay = Replay::new();
    for case in vectors["seen_reads"].as_array().expect("seen_reads") {
        let got = task_diff::parse_seen_ids(case["raw"].as_str()).map(|set| {
            let mut ids: Vec<String> = set.into_iter().collect();
            ids.sort();
            ids
        });
        replay.check("stored seen ids", &case["raw"], &json!(got), &case["ids"]);
    }
    for case in vectors["seen_writes"].as_array().expect("seen_writes") {
        let list = tasks(&case["tasks"]);
        replay.check(
            "text to store",
            &case["tasks"],
            &json!(task_diff::seen_ids_text(&list)),
            &case["text"],
        );
    }
    for case in vectors["offline_marks"].as_array().expect("offline_marks") {
        let now = case["now_ms"].as_f64().expect("now");
        let raw = case["raw"].as_str();
        let fresh = raw.is_some_and(|text| task_diff::offline_mark_is_fresh(text, now));
        let input = json!({"raw": case["raw"], "now_ms": case["now_ms"]});
        replay.check("mark is fresh", &input, &json!(fresh), &case["fresh"]);
        replay.check(
            "mark is removed",
            &input,
            &json!(raw.is_some()),
            &case["removed"],
        );
    }
    for case in vectors["summaries"].as_array().expect("summaries") {
        if case["skip_rust"].as_bool() == Some(true) {
            continue;
        }
        let task = Task {
            prompt: case["prompt"].as_str().expect("a prompt").to_owned(),
            ..Task::default()
        };
        replay.check(
            "new task summary",
            &case["prompt"],
            &json!(task_diff::new_task_summary(&task)),
            &case["summary"],
        );
    }
    for case in vectors["hints"].as_array().expect("hints") {
        let translated = case["translated"].as_str().unwrap_or("");
        let count = u32::try_from(case["count"].as_u64().expect("count")).expect("small");
        replay.check(
            "hint label",
            &json!([case["translated"], case["count"]]),
            &json!(task_diff::hint_label(translated, count)),
            &case["label"],
        );
    }
    replay.finish("ui_task_diff storage, mark and hint");
}

#[test]
fn a_tab_and_the_bar_are_built_like_the_old_page_builds_them() {
    let vectors = vectors::load("ui_task_diff").expect("the vectors are recorded");
    let mut replay = Replay::new();
    for case in vectors["tabs"].as_array().expect("tabs") {
        let task: Task = serde_json::from_value(case["task"].clone()).expect("a task");
        let view = task_diff::tab_view(
            &task,
            countdown(&case["countdown"]),
            case["active"].as_str(),
        );
        replay.check(
            "tab",
            &json!({"task": case["task"], "countdown": case["countdown"], "active": case["active"]}),
            &describe(&view),
            &recorded(&case["tab"]),
        );
    }
    for case in vectors["bars"].as_array().expect("bars") {
        let list = tasks(&case["tasks"]);
        let shown = strings(&case["shown"]);
        let active = case["active"].as_str();
        let entries = &case["countdowns"];
        let lookup = |id: &str| {
            entries
                .get(id)
                .filter(|entry| !entry.is_null())
                .and_then(countdown)
        };
        let plan = task_diff::tabs_plan(&list, &shown, &lookup, active);
        let input = json!({
            "tasks": case["tasks"], "shown": case["shown"], "active": case["active"],
            "countdowns": case["countdowns"],
        });
        replay.check("hide the bar", &input, &json!(plan.hide), &case["hide"]);
        let mode = match plan.mode {
            TabsMode::Keep => "keep",
            TabsMode::Incremental => "incremental",
            TabsMode::Rebuild => "rebuild",
        };
        replay.check("mode", &input, &json!(mode), &case["mode"]);
        replay.check(
            "tabs that leave",
            &input,
            &json!(plan.remove),
            &case["remove"],
        );
        let created: Vec<Value> = plan.create.iter().map(describe).collect();
        let want_created: Vec<Value> = case["create"]
            .as_array()
            .expect("create")
            .iter()
            .map(recorded)
            .collect();
        replay.check(
            "tabs that arrive",
            &input,
            &json!(created),
            &json!(want_created),
        );
        if plan.hide {
            continue;
        }
        let stagger: Vec<Value> = (0..plan.create.len())
            .map(|index| match plan.mode {
                TabsMode::Rebuild => json!(format!("{}ms", index * 60)),
                _ => Value::Null,
            })
            .collect();
        replay.check("stagger", &input, &json!(stagger), &case["staggered"]);
        let after: Vec<String> = match plan.mode {
            TabsMode::Keep => shown.clone(),
            TabsMode::Incremental => shown
                .iter()
                .filter(|id| !plan.remove.contains(id))
                .cloned()
                .chain(plan.create.iter().map(|view| view.task_id.clone()))
                .collect(),
            TabsMode::Rebuild => plan
                .create
                .iter()
                .map(|view| view.task_id.clone())
                .collect(),
        };
        let marked: Vec<&String> = after
            .iter()
            .filter(|id| plan.active.as_deref() == Some(id.as_str()))
            .collect();
        replay.check("active mark", &input, &json!(marked), &case["active_tabs"]);
    }
    replay.finish("ui_task_diff tab and bar");
}

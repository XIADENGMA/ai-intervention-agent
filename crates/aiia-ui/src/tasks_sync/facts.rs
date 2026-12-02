//! Rules of the wrapper that the core does not hold: they read the page, so the core takes their
//! answers as arguments.

use aiia_ui_core::js;

use crate::state::{PerTask, TaskId};

/// The longest task id that a link may name, in UTF-16 units (`multi_task.js:749`).
pub const DEEP_LINK_MAX_UNITS: usize = 200;

/// `_hasTypedInput` (`multi_task.js:1607-1632`): whether a reload of the page would lose
/// something that the reader made.
///
/// The box on screen counts when it holds more than white space, and so do the pictures on screen.
/// What is parked for the other tasks counts too: their text and their pictures. What is parked
/// for the task on screen does not, because the box was read already and the parked copy is older.
///
/// The old script compares with `String(activeTaskId)`, which is `"null"` before a task is on
/// screen. A task whose id is `null` is skipped then, and so it is here.
pub fn has_typed_input(
    box_text: &str,
    shown_images: usize,
    per_task: &PerTask,
    active: Option<&TaskId>,
) -> bool {
    if !js::trim(box_text).is_empty() || shown_images > 0 {
        return true;
    }
    let active = active.map_or("null", TaskId::as_str);
    per_task.iter().any(|(id, local)| {
        if id.as_str() == active {
            return false;
        }
        local
            .text
            .as_deref()
            .is_some_and(|text| !js::trim(text).is_empty())
            || !local.images.is_empty()
    })
}

/// `getDeepLinkedTaskIdFromUrl` (`multi_task.js:731-752`): the task that the address names.
///
/// `param` answers `new URLSearchParams(search).get(name)`. A request for the Bark test
/// (`aiia_test` of `1`, `true` or `yes`) names no task. The id is `task_id`, else `taskId`, else
/// `tid`, the first that is not empty, with white space cut off. An id of more than 200 UTF-16
/// units names no task either.
///
/// S3 owns this rule in the end (`aiia-ui::deep_link`). The page needs it at start, before
/// the first list, so the driver reads it itself.
pub fn deep_link_id(param: impl Fn(&str) -> Option<String>) -> String {
    let test = param("aiia_test").unwrap_or_default();
    let test = js::trim(&test).to_lowercase();
    if matches!(test.as_str(), "1" | "true" | "yes") {
        return String::new();
    }
    let raw = ["task_id", "taskId", "tid"]
        .iter()
        .filter_map(|name| param(name))
        .find(|value| !value.is_empty())
        .unwrap_or_default();
    let id = js::trim(&raw);
    if js::utf16_len(id) <= DEEP_LINK_MAX_UNITS {
        id.to_owned()
    } else {
        String::new()
    }
}

/// `window.serverTimeOffset` in milliseconds, for `AppCtx::offset_ms`.
pub fn offset_ms(offset_s: f64) -> i64 {
    if offset_s.is_finite() {
        js::round(offset_s * 1000.0) as i64
    } else {
        0
    }
}

#[cfg(test)]
mod tests {
    use std::collections::HashMap;

    use crate::state::{ImageItem, TaskLocal};

    use super::*;

    fn parked(entries: &[(&str, &str, usize)]) -> PerTask {
        entries
            .iter()
            .map(|(id, text, images)| {
                (
                    TaskId::from(*id),
                    TaskLocal {
                        text: (!text.is_empty()).then(|| (*text).to_owned()),
                        images: vec![ImageItem::default(); *images],
                        ..TaskLocal::default()
                    },
                )
            })
            .collect()
    }

    #[test]
    fn an_empty_page_holds_nothing_and_white_space_is_nothing() {
        assert!(!has_typed_input("", 0, &PerTask::new(), None));
        assert!(!has_typed_input(
            " \n\t\u{a0}\u{feff}",
            0,
            &PerTask::new(),
            None
        ));
    }

    #[test]
    fn text_or_a_picture_in_the_box_on_screen_is_typed_input() {
        assert!(has_typed_input("hi", 0, &PerTask::new(), None));
        assert!(has_typed_input("", 1, &PerTask::new(), None));
    }

    #[test]
    fn what_is_parked_for_another_task_counts_and_what_is_parked_for_the_active_task_does_not() {
        let active = TaskId::from("a");
        let per_task = parked(&[("a", "old text", 2), ("b", "  ", 0)]);
        assert!(
            !has_typed_input("", 0, &per_task, Some(&active)),
            "the copy of the active task is older than the box"
        );
        let per_task = parked(&[("a", "old text", 2), ("b", "kept", 0)]);
        assert!(has_typed_input("", 0, &per_task, Some(&active)));
        let per_task = parked(&[("a", "", 0), ("c", "", 1)]);
        assert!(
            has_typed_input("", 0, &per_task, Some(&active)),
            "a picture parked for another task"
        );
        // With no active task every record is another task's.
        let per_task = parked(&[("a", "x", 0)]);
        assert!(has_typed_input("", 0, &per_task, None));
    }

    #[test]
    fn before_a_task_is_on_screen_a_task_named_null_is_skipped_as_in_the_old_script() {
        let per_task = parked(&[("null", "kept", 0)]);
        assert!(!has_typed_input("", 0, &per_task, None));
        assert!(has_typed_input("", 0, &per_task, Some(&TaskId::from("x"))));
        let per_task = parked(&[("undefined", "kept", 0)]);
        assert!(has_typed_input("", 0, &per_task, None));
    }

    fn link(query: &[(&str, &str)]) -> String {
        let map: HashMap<String, String> = query
            .iter()
            .map(|(name, value)| ((*name).to_owned(), (*value).to_owned()))
            .collect();
        deep_link_id(|name| map.get(name).cloned())
    }

    #[test]
    fn a_link_names_a_task_in_one_of_three_parameters_in_order() {
        assert_eq!(link(&[]), "");
        assert_eq!(link(&[("task_id", "t1")]), "t1");
        assert_eq!(link(&[("taskId", "t2")]), "t2");
        assert_eq!(link(&[("tid", "t3")]), "t3");
        assert_eq!(
            link(&[("tid", "t3"), ("taskId", "t2"), ("task_id", "t1")]),
            "t1"
        );
        assert_eq!(
            link(&[("tid", "t3"), ("taskId", "t2")]),
            "t2",
            "taskId comes before tid"
        );
        assert_eq!(
            link(&[("task_id", ""), ("taskId", "t2")]),
            "t2",
            "an empty value falls through"
        );
        assert_eq!(link(&[("task_id", "  t1 \n")]), "t1");
        assert_eq!(link(&[("task_id", "   ")]), "");
    }

    #[test]
    fn the_bark_test_request_and_an_id_that_is_too_long_name_no_task() {
        for word in ["1", "true", "yes", " TRUE ", "Yes"] {
            assert_eq!(link(&[("aiia_test", word), ("task_id", "t1")]), "");
        }
        assert_eq!(link(&[("aiia_test", "0"), ("task_id", "t1")]), "t1");
        assert_eq!(link(&[("aiia_test", "no"), ("task_id", "t1")]), "t1");
        let exact = "a".repeat(200);
        assert_eq!(link(&[("task_id", &exact)]), exact);
        let over = "a".repeat(201);
        assert_eq!(link(&[("task_id", &over)]), "");
        // 100 astral characters are 200 UTF-16 units, and one more is 202.
        let astral = "😀".repeat(100);
        assert_eq!(link(&[("task_id", &astral)]), astral);
        let astral = "😀".repeat(101);
        assert_eq!(link(&[("task_id", &astral)]), "");
    }

    #[test]
    fn the_offset_is_rounded_to_whole_milliseconds() {
        assert_eq!(offset_ms(0.0), 0);
        assert_eq!(offset_ms(1.2344), 1234);
        assert_eq!(offset_ms(-0.5), -500);
        assert_eq!(offset_ms(f64::NAN), 0);
        assert_eq!(offset_ms(f64::INFINITY), 0);
    }
}

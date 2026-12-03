//! The text of a task that closed before it was sent, which the page offers back above the answer
//! box.
//!
//! These are the pure parts of `rememberUnsentText`, `unsentTextPreview` and `restoreUnsentText`
//! in `multi_task.js`. The page reads the box and the parked texts and passes them in. Nothing
//! here touches the page.

use crate::jscompat::{is_js_space, trim, trim_end};

/// The longest preview, in code points. A longer text is cut to one less and an ellipsis.
pub const PREVIEW_MAX: usize = 80;

/// What the page knows when a list closes some tasks.
#[derive(Clone, Copy)]
pub struct Closed<'a> {
    /// The ids that left the list.
    pub removed: &'a [String],
    /// The ids that the list now marks as completed. They are looked at after the removed ones.
    pub completed: &'a [String],
    /// The task on screen.
    pub active: Option<&'a str>,
    /// The text of the answer box, or `None` when the page has no box.
    pub box_text: Option<&'a str>,
    /// The text parked for a task that is not on screen.
    pub parked: &'a dyn Fn(&str) -> Option<String>,
}

/// `rememberUnsentText`: the text to offer, or `None` when no closed task has anything but white
/// space. The first text wins, unless a later one belongs to the task on screen and the first did
/// not. The box answers for the task on screen even when a text is parked for it too.
pub fn pick(closed: &Closed<'_>) -> Option<String> {
    let mut found: Option<String> = None;
    let mut found_on_screen = false;
    for id in closed.removed.iter().chain(closed.completed) {
        if id.is_empty() {
            continue;
        }
        let on_screen = closed.active == Some(id.as_str());
        let typed = match closed.box_text {
            Some(text) if on_screen => Some(text.to_owned()),
            _ => (closed.parked)(id),
        };
        let Some(typed) = typed else { continue };
        if trim(&typed).is_empty() {
            continue;
        }
        if found.is_none() || (on_screen && !found_on_screen) {
            found = Some(typed);
            found_on_screen = on_screen;
        }
    }
    found
}

/// `unsentTextPreview`: runs of white space become one space, the edges go, and a text of more
/// than 80 code points is cut to 79 and an ellipsis.
pub fn preview(text: &str) -> String {
    let mut collapsed = String::with_capacity(text.len());
    let mut in_space = false;
    for c in text.chars() {
        if is_js_space(c) {
            if !in_space {
                collapsed.push(' ');
            }
            in_space = true;
        } else {
            collapsed.push(c);
            in_space = false;
        }
    }
    let words = trim(&collapsed);
    if words.chars().count() > PREVIEW_MAX {
        let mut cut: String = words.chars().take(PREVIEW_MAX - 1).collect();
        cut.push('…');
        cut
    } else {
        words.to_owned()
    }
}

/// What the box holds after "restore": the offered text, behind what was typed since. A box with
/// nothing but white space takes the text alone. Otherwise the trailing white space of the box
/// goes and a blank line separates the two.
pub fn restored(current: &str, unsent: &str) -> String {
    if trim(current).is_empty() {
        unsent.to_owned()
    } else {
        format!("{}\n\n{unsent}", trim_end(current))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn ids(list: &[&str]) -> Vec<String> {
        list.iter().map(|id| (*id).to_owned()).collect()
    }

    fn none(_: &str) -> Option<String> {
        None
    }

    #[test]
    fn the_box_speaks_for_the_task_on_screen_and_not_the_parked_text() {
        let removed = ids(&["a"]);
        let parked = |id: &str| (id == "a").then(|| "parked".to_owned());
        let closed = Closed {
            removed: &removed,
            completed: &[],
            active: Some("a"),
            box_text: Some("on screen"),
            parked: &parked,
        };
        assert_eq!(pick(&closed).as_deref(), Some("on screen"));
    }

    #[test]
    fn a_task_in_the_background_gives_its_parked_text() {
        let removed = ids(&["a"]);
        let parked = |id: &str| (id == "a").then(|| "parked".to_owned());
        let closed = Closed {
            removed: &removed,
            completed: &[],
            active: Some("b"),
            box_text: Some("typing for b"),
            parked: &parked,
        };
        assert_eq!(pick(&closed).as_deref(), Some("parked"));
    }

    #[test]
    fn the_first_text_wins_but_the_task_on_screen_beats_it() {
        let removed = ids(&["c"]);
        let completed = ids(&["a"]);
        let parked = |id: &str| (id == "c").then(|| "background".to_owned());
        let closed = Closed {
            removed: &removed,
            completed: &completed,
            active: Some("a"),
            box_text: Some("on screen"),
            parked: &parked,
        };
        assert_eq!(pick(&closed).as_deref(), Some("on screen"));

        let both = ids(&["c", "d"]);
        let two = |id: &str| Some(format!("text of {id}"));
        let closed = Closed {
            removed: &both,
            completed: &[],
            active: None,
            box_text: None,
            parked: &two,
        };
        assert_eq!(pick(&closed).as_deref(), Some("text of c"));
    }

    #[test]
    fn white_space_and_empty_ids_keep_nothing() {
        let removed = ids(&["", "a"]);
        let blank = |_: &str| Some("  \n\t\u{a0}".to_owned());
        let closed = Closed {
            removed: &removed,
            completed: &[],
            active: Some("a"),
            box_text: Some(" \u{feff} "),
            parked: &blank,
        };
        assert_eq!(pick(&closed), None);
        let empty = Closed {
            removed: &[],
            completed: &[],
            active: None,
            box_text: None,
            parked: &none,
        };
        assert_eq!(pick(&empty), None);
    }

    #[test]
    fn a_preview_is_one_short_line() {
        assert_eq!(preview("  a \n\n b\t\tc  "), "a b c");
        let long = format!("<b>first</b>\n\n  second {}", "😀".repeat(100));
        let shown = preview(&long);
        assert!(shown.starts_with("<b>first</b> second 😀"));
        assert!(shown.ends_with('…'));
        assert_eq!(shown.chars().count(), 80);
        assert_eq!(preview(&"x".repeat(80)), "x".repeat(80));
        assert_eq!(preview(&"x".repeat(81)), format!("{}…", "x".repeat(79)));
    }

    #[test]
    fn restore_goes_after_what_was_typed_since() {
        assert_eq!(restored("", "old"), "old");
        assert_eq!(restored(" \n", "old"), "old");
        assert_eq!(restored("new start  \n", "old"), "new start\n\nold");
        assert_eq!(restored("  lead", "old"), "  lead\n\nold");
    }
}

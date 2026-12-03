//! The boxes of the predefined options and the placeholder of the answer box. Port of
//! `rememberTaskOptionSet`, `showRememberedOptionsOfActiveTask`, `updateOptionsDisplay` and
//! `updateFeedbackPlaceholder` in `multi_task.js`.
//!
//! A task may come with options and with a mark on the ones that the AI recommends. The page shows
//! them as boxes above the answer box. The boxes of one task are drawn once. A redraw with the
//! same options leaves them alone, so a tick that the reader made stays. A redraw for the same
//! task with other options keeps the ticks by place. A redraw for another task takes the saved
//! ticks of that task, or else the recommended boxes.
//!
//! [`update_options_display`] holds the whole decision and the order of the writes. The page layer
//! implements [`OptionsPage`] over the container, and a test implements it over a model.

use aiia_types::Task;

use crate::jscompat;
use crate::task_diff::is_open;

pub const CONTAINER_ID: &str = "options-container";
pub const SEPARATOR_ID: &str = "separator";
pub const ANSWER_ID: &str = "feedback-text";
/// The key of the placeholder that the answer box has when its task gave none.
pub const PLACEHOLDER_KEY: &str = "page.feedbackPlaceholder";

/// `JSON.stringify(list)` of a list of strings or of flags. A Rust string holds no lone
/// surrogate, and the escapes of `serde_json` are those of `JSON.stringify` for the rest.
fn json_text<T: serde::Serialize + ?Sized>(list: &T) -> String {
    serde_json::to_string(list).expect("a list of strings or flags is JSON")
}

/// The text that tells whether the boxes on screen are the ones asked for: the active task, the
/// options and the marks, joined by NUL. No active task reads `null`, as `String(null)` does.
pub fn signature(active: Option<&str>, options: &[String], defaults: &[bool]) -> String {
    format!(
        "{}\u{0}{}\u{0}{}",
        active.unwrap_or("null"),
        json_text(options),
        json_text(defaults)
    )
}

/// `rememberTaskOptionSet` keeps the options of a task only when the id is not empty and the list
/// has the task and it is open (`findOpenTaskById`: not completed). The rule for an open task is
/// that of [`is_open`].
pub fn remembers(task_id: &str, tasks: &[Task]) -> bool {
    !task_id.is_empty()
        && tasks
            .iter()
            .any(|task| task.task_id == task_id && is_open(task))
}

/// One box to draw.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct OptionBox<'a> {
    /// The value of the checkbox and the text of its label.
    pub value: &'a str,
    pub checked: bool,
    /// The AI recommended it. The countdown tells a suggestion that was left alone from an answer
    /// by this mark.
    pub recommended: bool,
}

/// `id` of the checkbox of the option at `index`, and the `for` of its label.
pub fn box_id(index: usize) -> String {
    format!("option-{index}")
}

/// What the options container shows and takes.
pub trait OptionsPage {
    /// `document.getElementById("options-container")` finds the container.
    fn has_container(&self) -> bool;
    /// `container.dataset.renderedSignature`, when it is set.
    fn rendered_signature(&self) -> Option<String>;
    /// `container.dataset.renderedTaskId`, or the empty text when it is not set.
    fn rendered_task(&self) -> String;
    /// The `checked` of each checkbox in the container, in order.
    fn box_states(&self) -> Vec<bool>;
    /// The container has a child node.
    fn has_children(&self) -> bool;
    /// Write `dataset.renderedSignature`, then `dataset.renderedTaskId`.
    fn mark(&self, signature: &str, task: &str);
    /// `container.innerHTML = ""`.
    fn clear(&self);
    /// Append a `div.option-item` that holds the checkbox `option-<index>` and its label.
    fn append_box(&self, index: usize, option: &OptionBox<'_>);
    /// Show the container and the separator (`hidden` off, `visible` on), or hide them.
    fn set_visible(&self, visible: bool);
}

/// What `updateOptionsDisplay` is asked to show.
#[derive(Debug, Clone, Copy)]
pub struct Want<'a> {
    /// The active task, or `None` when there is none.
    pub active: Option<&'a str>,
    pub options: &'a [String],
    /// Which options the AI recommends. It may be shorter or longer than `options`.
    pub defaults: &'a [bool],
    /// The ticks that were saved for the active task (`taskOptionsStates`). A saved list of no
    /// ticks is still a saved list.
    pub saved: Option<&'a [bool]>,
}

/// `updateOptionsDisplay(options, defaults)`. True when the boxes were drawn, false when it left
/// them alone.
pub fn update_options_display<P: OptionsPage>(page: &P, want: &Want<'_>) -> bool {
    if !page.has_container() {
        return false;
    }
    let signature = signature(want.active, want.options, want.defaults);
    let has_options = !want.options.is_empty();
    if page.rendered_signature().as_deref() == Some(signature.as_str())
        && (page.has_children() || !has_options)
    {
        return false;
    }

    let active = want.active.filter(|id| !id.is_empty());
    let task = active.unwrap_or("");
    let rendered = page.rendered_task();
    // Read the boxes on screen before they are cleared.
    let (ticks, keep): (Vec<bool>, bool) = match (active, want.saved) {
        (Some(_), Some(saved)) => (saved.to_vec(), true),
        _ if !task.is_empty() && task == rendered => {
            let boxes = page.box_states();
            let keep = !boxes.is_empty();
            (boxes, keep)
        }
        _ => (Vec::new(), false),
    };

    page.mark(&signature, task);
    page.clear();
    if has_options {
        for (index, value) in want.options.iter().enumerate() {
            let recommended = want.defaults.get(index) == Some(&true);
            let checked = if keep {
                ticks.get(index) == Some(&true)
            } else {
                recommended
            };
            page.append_box(
                index,
                &OptionBox {
                    value,
                    checked,
                    recommended,
                },
            );
        }
    }
    page.set_visible(has_options);
    true
}

/// `showRememberedOptionsOfActiveTask()`: right after the active task changed, before its details
/// arrive, show the options that were remembered for it, or none. The boxes that are already
/// those of the active task stay. True when the boxes were drawn.
pub fn show_remembered<P: OptionsPage>(
    page: &P,
    active: Option<&str>,
    known: Option<(&[String], &[bool])>,
    saved: Option<&[bool]>,
) -> bool {
    let Some(active) = active.filter(|id| !id.is_empty()) else {
        return false;
    };
    if page.has_container() && page.rendered_task() == active {
        return false;
    }
    let (options, defaults) = known.unwrap_or((&[], &[]));
    update_options_display(
        page,
        &Want {
            active: Some(active),
            options,
            defaults,
            saved,
        },
    )
}

/// The placeholder of the answer box.
pub trait PlaceholderPage {
    /// `document.getElementById("feedback-text")` finds the answer box.
    fn has_answer(&self) -> bool;
    /// `removeAttribute("data-i18n-placeholder")`: the text is the task's own, and a change of
    /// language must not replace it.
    fn clear_i18n_key(&self);
    /// `setAttribute("data-i18n-placeholder", key)`: a change of language translates it again.
    fn set_i18n_key(&self, key: &str);
    /// `setAttribute("placeholder", text)`.
    fn set_placeholder(&self, text: &str);
}

/// `updateFeedbackPlaceholder(placeholder)`. A placeholder that is not blank is the task's own.
/// Without one, the translated default goes in, and `default_text` gives it (`None` when there is
/// no translator or it gave no text). A default that is empty leaves the box as it is.
pub fn update_placeholder<P: PlaceholderPage>(
    page: &P,
    custom: Option<&str>,
    default_text: impl FnOnce() -> Option<String>,
) {
    if !page.has_answer() {
        return;
    }
    if let Some(text) = custom
        && !jscompat::trim(text).is_empty()
    {
        page.clear_i18n_key();
        page.set_placeholder(text);
        return;
    }
    if let Some(text) = default_text()
        && !text.is_empty()
    {
        page.set_i18n_key(PLACEHOLDER_KEY);
        page.set_placeholder(&text);
    }
}

#[cfg(test)]
mod tests {
    use aiia_types::TaskStatus;

    use super::*;

    fn task(id: &str, status: TaskStatus) -> Task {
        Task {
            task_id: id.to_owned(),
            status,
            ..Task::default()
        }
    }

    #[test]
    fn a_task_is_remembered_while_it_is_open() {
        let tasks = [
            task("pending", TaskStatus::Pending),
            task("active", TaskStatus::Active),
            task("done", TaskStatus::Completed),
            task("odd", TaskStatus::Unknown),
        ];
        assert!(remembers("pending", &tasks));
        assert!(remembers("active", &tasks));
        assert!(!remembers("done", &tasks));
        // A status that this build does not know is not completed, so the task is open.
        assert!(remembers("odd", &tasks));
    }

    #[test]
    fn a_task_that_is_not_in_the_list_or_has_no_id_is_not_remembered() {
        let tasks = [task("a", TaskStatus::Active)];
        assert!(!remembers("b", &tasks));
        assert!(!remembers("", &tasks));
        assert!(!remembers("", &[task("", TaskStatus::Active)]));
        assert!(!remembers("a", &[]));
    }
}

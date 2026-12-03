//! The `init` of slice S5: the widgets of the composer.
//!
//! The registry has one line per slice, and this is the function that line names. It starts the
//! widgets one after another. Each widget has its own module and its own `init`:
//!
//! * [`crate::options_view`]: the option boxes and the placeholder of the answer box.
//! * [`crate::options_dock`]: the tray of the option boxes, its grip and its pin button.
//! * [`crate::textarea_height`]: the height that the reader gave the answer box.
//! * [`crate::char_counter`]: the byte counter under the answer box.
//! * [`crate::code_paste`]: the insert-code button and its dialog.
//! * [`crate::slash_menu`]: the list of skills and commands that a slash opens.
//!
//! The file also holds the two exports that the browser test of the slice uses to stand in for the
//! slices that fill the task list and the saved ticks.

use leptos::prelude::Set;
use wasm_bindgen::prelude::*;

use crate::app_ctx::AppCtx;
use crate::boot;
use crate::state::{Task, TaskId};

pub fn init(ctx: &AppCtx) {
    crate::options_view::init(ctx);
    crate::options_dock::init(ctx);
    crate::textarea_height::init(ctx);
    crate::char_counter::init(ctx);
    crate::code_paste::init(ctx);
    crate::slash_menu::init(ctx);
}

/// Put a task list and an active task into the state of the page. `tasks_json` is a JSON list of
/// tasks as `GET /api/tasks` gives them, of which the page reads `task_id` and `status`. The
/// browser test calls it, because the slice that fills the list comes later. Gives `false` when the
/// page is not running or the list is not JSON of that kind.
#[wasm_bindgen]
pub fn set_task_state(tasks_json: &str, active: Option<String>) -> bool {
    let (Some(ctx), Ok(tasks)) = (
        boot::running_ctx(),
        serde_json::from_str::<Vec<Task>>(tasks_json),
    ) else {
        return false;
    };
    ctx.tasks.set(tasks);
    ctx.active.set(active.as_deref().map(TaskId::from));
    true
}

/// Save which option boxes of a task were ticked, as `saveComposerState` does. `ticks_json` is a
/// JSON list of flags. The browser test calls it. Gives `false` when the page is not running or
/// the list is not JSON of that kind.
#[wasm_bindgen]
pub fn save_option_ticks(id: &str, ticks_json: &str) -> bool {
    let (Some(ctx), Ok(ticks)) = (
        boot::running_ctx(),
        serde_json::from_str::<Vec<bool>>(ticks_json),
    ) else {
        return false;
    };
    ctx.with_task_local(&TaskId::from(id), |local| local.options_state = Some(ticks));
    true
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_exports_refuse_when_no_page_runs() {
        assert!(!set_task_state("[]", None));
        assert!(!save_option_ticks("t", "[true]"));
    }
}

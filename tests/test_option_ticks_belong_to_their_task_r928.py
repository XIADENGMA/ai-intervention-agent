"""选项勾选只能记在渲染该选项的任务名下。

切换任务时 ``activeTaskId`` 先变，详情未到之前屏幕仍是上一任务的复选框。此间保存会把
上一任务的勾选写入新任务；连续切换时更明显。

页面用 ``#options-container`` 的 ``data-rendered-task-id``，VS Code 面板用
``currentConfig.task_id``，与 ``saveComposerState`` 同一规则。
"""

from __future__ import annotations

import json
import re
import unittest

from tests.test_auto_submit_recommended_options_r715 import (
    _vscode_source,
    _web_source,
)
from tests.test_auto_submit_untouched_recommendation_r924 import _run_web
from tests.test_multi_task_poll_controller_lifecycle_r452 import (
    _node_available,
    _run_node,
)
from tests.test_multi_task_tab_active_sync_loop_r610 import _extract_function_body
from tests.test_vscode_task_local_cache_prune_r452 import _extract_function

# Task A's options are on screen; switchTask has already made B the active task.
SWITCHING_FROM_A_TO_B = """
const c = show('A', ['a0', 'a1'], [false, false]);
window.currentTasks = [{ task_id: 'A' }, { task_id: 'B' }];
activeTaskId = 'B';
box(c, 1).checked = true;
handleRealtimeOptionsAutosave({ target: box(c, 1), currentTarget: c });
"""


@unittest.skipUnless(_node_available(), "node runtime unavailable")
class TestWebTicksDuringASwitch(unittest.TestCase):
    def test_a_tick_on_the_previous_tasks_boxes_is_kept_for_that_task(self) -> None:
        result = _run_web(
            SWITCHING_FROM_A_TO_B
            + """
            report({ savedA: taskOptionsStates.A || null, savedB: taskOptionsStates.B || null });
            """
        )
        self.assertIsNone(result["savedB"])
        self.assertEqual(result["savedA"], {"option-0": False, "option-1": True})

    def test_the_next_task_shows_its_own_recommendation_and_its_countdown_sends_no_answer(
        self,
    ) -> None:
        result = _run_web(
            SWITCHING_FROM_A_TO_B
            + """
            updateOptionsDisplay(['b0', 'b1'], [true, false]);
            const shown = [0, 1].map((i) => box(c, i).checked);
            await autoSubmitTask('B');
            report({ shown });
            """
        )
        self.assertEqual(result["shown"], [True, False])
        self.assertEqual(
            result["submissions"],
            [{"taskId": "B", "text": "RESUBMIT", "options": []}],
        )

    def test_ticking_the_active_tasks_own_boxes_is_saved_as_before(self) -> None:
        result = _run_web(
            """
            const c = show('B', ['b0', 'b1'], [false, false]);
            box(c, 0).checked = true;
            handleRealtimeOptionsAutosave({ target: box(c, 0), currentTarget: c });
            report({ savedB: taskOptionsStates.B || null });
            """
        )
        self.assertEqual(result["savedB"], {"option-0": True, "option-1": False})

    def test_boxes_not_rendered_for_any_task_are_not_saved(self) -> None:
        result = _run_web(
            """
            const c = makeContainer(null, makeBoxes([['x', true]]));
            mount(c);
            activeTaskId = 'B';
            handleRealtimeOptionsAutosave({ target: { type: 'checkbox' }, currentTarget: c });
            report({ saved: Object.keys(taskOptionsStates) });
            """
        )
        self.assertEqual(result["saved"], [])


PANEL_PRELUDE = """
let activeTaskId = 'B';
let currentConfig = { task_id: 'A', predefined_options: ['a0', 'a1'] };
let taskOptionsStates = {};
let taskTextareaContents = {};
let taskImages = {};
let uploadedImages = [];
let persisted = 0;
function schedulePersistUiState() { persisted += 1; }
function normalizeTaskImages(list) { return Array.isArray(list) ? list.slice() : []; }
const boxes = [{ checked: false }, { checked: true }];
const textarea = { value: 'typed for B' };
const container = { querySelectorAll() { return boxes; } };
const document = {
  getElementById(id) {
    if (id === 'optionsContainer') return container;
    if (id === 'feedbackText') return textarea;
    return null;
  },
};
function report(extra) {
  process.stdout.write(JSON.stringify(Object.assign(
    { states: taskOptionsStates, texts: taskTextareaContents, persisted },
    extra || {},
  )));
}
"""


def _run_panel(case_js: str) -> dict:
    source = _vscode_source()
    parts = "\n\n".join(
        _extract_function(source, name)
        for name in (
            "taskWhoseOptionsAreOnScreen",
            "rememberOnScreenOptionStates",
            "saveLocalStateForTask",
        )
    )
    return json.loads(_run_node(PANEL_PRELUDE + "\n" + parts + "\n" + case_js))


@unittest.skipUnless(_node_available(), "node runtime unavailable")
class TestPanelTicksDuringASwitch(unittest.TestCase):
    def test_a_tick_while_the_next_config_is_on_its_way_is_kept_for_the_task_on_screen(
        self,
    ) -> None:
        result = _run_panel("rememberOnScreenOptionStates(); report();")
        self.assertEqual(result["states"], {"A": {"0": False, "1": True}})
        self.assertEqual(result["persisted"], 1)

    def test_switching_on_before_the_config_arrived_does_not_file_the_boxes_under_the_wrong_task(
        self,
    ) -> None:
        result = _run_panel("saveLocalStateForTask('B'); report();")
        self.assertEqual(result["states"], {})
        self.assertEqual(result["texts"], {"B": "typed for B"})

    def test_the_task_on_screen_still_saves_its_ticks(self) -> None:
        result = _run_panel("saveLocalStateForTask('A'); report();")
        self.assertEqual(result["states"], {"A": {"0": False, "1": True}})

    def test_a_task_without_options_never_takes_the_hidden_leftover_boxes(self) -> None:
        result = _run_panel(
            """
            currentConfig = { task_id: 'B', predefined_options: [] };
            rememberOnScreenOptionStates();
            saveLocalStateForTask('B');
            report();
            """
        )
        self.assertEqual(result["states"], {})
        self.assertEqual(result["persisted"], 0)

    def test_nothing_is_remembered_without_an_active_task(self) -> None:
        result = _run_panel(
            "activeTaskId = null; rememberOnScreenOptionStates(); report();"
        )
        self.assertEqual(result["states"], {})


class TestSourceContract(unittest.TestCase):
    def test_page_autosave_files_ticks_under_the_rendered_task(self) -> None:
        body = _extract_function_body(_web_source(), "handleRealtimeOptionsAutosave")
        self.assertIn("optionsContainer.dataset.renderedTaskId", body)
        self.assertIn("taskOptionsStates[ownerTaskId] = states;", body)
        self.assertNotIn("taskOptionsStates[activeTaskId]", body)

    def test_panel_never_files_on_screen_ticks_under_active_task_id(self) -> None:
        source = _vscode_source()
        self.assertNotIn("taskOptionsStates[activeTaskId]", source)
        self.assertRegex(
            source,
            r"optionsContainerEl\.addEventListener\('change', rememberOnScreenOptionStates\)",
        )
        save = _extract_function(source, "saveLocalStateForTask")
        self.assertRegex(
            save,
            re.compile(
                r"optionsContainer && taskWhoseOptionsAreOnScreen\(\) === taskId"
            ),
        )


if __name__ == "__main__":
    unittest.main()

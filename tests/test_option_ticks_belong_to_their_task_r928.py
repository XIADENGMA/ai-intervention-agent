"""R928 回归护栏：勾选只记在它所属的任务名下。

背景：

切换任务时，Web 页面的 ``switchTask`` 和 VS Code 面板的 ``switchToTask`` 都先把
``activeTaskId`` 指向下一个任务，再去取那个任务的详情；详情回来之前，屏幕上的复选框
还是上一个任务的（页面上最多是一次 ``loadTaskDetails`` 往返，面板上是激活请求加一次
刷新）。这段时间里点一下复选框：

- 页面的 ``handleRealtimeOptionsAutosave`` 和面板的 change 监听把上一个任务的勾选
  存到了新任务名下；
- 面板的 ``saveLocalStateForTask`` 在连续切换（A → B → C，B 的配置还没到）时也一样，
  把屏幕上 A 的勾选当成 B 的存下来。

新任务的选项渲染时会恢复这份错的勾选；倒计时到期，它和推荐不一样，于是一个用户
从没选过的选项作为回答发给了 AI（R924 之后「和推荐不同」就算用户作答）。

页面上的 ``saveComposerState`` 早就只在 ``renderedTaskId`` 对得上时才保存勾选；这次
让其余几处遵守同一条规则：屏幕上的复选框属于渲染它们的那个任务（页面看
``#options-container`` 的 ``data-rendered-task-id``，面板看 ``currentConfig.task_id``），
勾选只记在那个任务名下。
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

"""R924 回归护栏：AI 预勾、没人动过的推荐项不是用户的回答。

背景：

R715 把 v1.8.10 的「只提交用户碰过的选项」当成回归，改成「倒计时自动提交 = 手动提交」，
连 AI 用 ``{"label", "default": true}`` 预勾、用户没碰过的推荐项一起发回给 AI。用户不在
座位上时，AI 收到的是它自己的推荐，却以为是用户的选择：推荐「同意 / 应用」时，离开 4 分钟
就成了同意。R715 依据的那条 TODO 原话是「未输入、未选中选项，即使 ai 有推荐也返回超时
prompt」，说的正是这里要的行为。

契约（Web 页面与 VS Code 面板相同）：

- 倒计时到期时，勾选和 AI 推荐完全一致视为没有作答：没输入文字就发 ``resubmit_prompt``，
  输入了文字就只发文字，不带推荐项。
- 和推荐有任何不同（多勾、少勾、换一个）都是用户做的：发全部已勾选项（含推荐项）和文字；
  改到一个都不勾且没输入文字，仍然发 ``resubmit_prompt``。
- 没有推荐（``list[str]`` 形态）时，勾了就发，和以前一样。
- 判断不靠新的状态：Web 页面渲染时给推荐项的复选框写 ``data-recommended="true"``，
  VS Code 面板读 ``currentConfig.predefined_options_defaults``；同一任务重渲染、恢复保存的
  勾选之后，标记依然跟着推荐走。``GET /api/tasks`` 的列表不带选项，所以 Web 页面不能从
  ``window.currentTasks`` 里找推荐（本文件的任务对象按真实列表的样子只带 ``task_id``）。
- 手动点「提交」不受影响：勾着的推荐项照常发送。
"""

from __future__ import annotations

import json
import re
import unittest
from pathlib import Path

from tests.test_auto_submit_recommended_options_r715 import (
    WEB_PRELUDE,
    _run_vscode,
    _vscode_source,
    _web_source,
)
from tests.test_multi_task_poll_controller_lifecycle_r452 import (
    _node_available,
    _poll_harness,
    _run_node,
)
from tests.test_multi_task_tab_active_sync_loop_r610 import _extract_function_body
from tests.test_vscode_task_local_cache_prune_r452 import _extract_function

REPO_ROOT = Path(__file__).resolve().parents[1]
APP_JS = REPO_ROOT / "src" / "ai_intervention_agent" / "static" / "js" / "app.js"
DOCS = REPO_ROOT / "docs"

LIVE_DOM = """
// A container that keeps what ``updateOptionsDisplay`` really renders: each option is a row
// whose first child is the checkbox element the page script built.
function makeLiveContainer() {
  const rows = [];
  return {
    dataset: {},
    childNodes: rows,
    classList: { add() {}, remove() {} },
    set innerHTML(value) {
      rows.length = 0;
    },
    get innerHTML() {
      return '';
    },
    appendChild(row) {
      rows.push(row);
      return row;
    },
    querySelectorAll(selector) {
      if (selector !== 'input[type="checkbox"]') {
        throw new Error('unexpected selector: ' + selector);
      }
      return rows.map((row) => row.children[0]);
    },
  };
}

function box(container, index) {
  return container.querySelectorAll('input[type="checkbox"]')[index];
}

// The task list (GET /api/tasks) carries no options, so the task object holds only its id.
function show(taskId, options, defaults, textarea) {
  const container = makeLiveContainer();
  mount(container, textarea);
  activeTaskId = taskId;
  window.currentTasks = [{ task_id: taskId }];
  updateOptionsDisplay(options, defaults);
  return container;
}

function report(extra) {
  process.stdout.write(JSON.stringify(Object.assign({ submissions, promptsFetched }, extra || {})));
}
"""


def _run_web(case_js: str) -> dict:
    return json.loads(_run_node(_poll_harness(WEB_PRELUDE + LIVE_DOM + case_js)))


RESUBMIT_T1 = [{"taskId": "t1", "text": "RESUBMIT", "options": []}]


@unittest.skipUnless(_node_available(), "node runtime unavailable")
class TestWebCountdownWithRecommendation(unittest.TestCase):
    def test_render_marks_only_the_recommended_boxes(self) -> None:
        result = _run_web(
            """
            const c = show('t1', ['A', 'B', 'C'], [false, true, false]);
            report({
              marks: [0, 1, 2].map((i) => box(c, i).dataset.recommended || null),
              checked: [0, 1, 2].map((i) => box(c, i).checked),
            });
            """
        )
        self.assertEqual(result["marks"], [None, "true", None])
        self.assertEqual(result["checked"], [False, True, False])

    def test_untouched_recommendation_gets_the_resubmit_prompt(self) -> None:
        result = _run_web(
            """
            show('t1', ['A', 'B', 'C'], [false, true, false]);
            await autoSubmitTask('t1');
            report();
            """
        )
        self.assertEqual(result["submissions"], RESUBMIT_T1)
        self.assertEqual(result["promptsFetched"], 1)

    def test_every_option_recommended_and_untouched_is_still_no_answer(self) -> None:
        result = _run_web(
            """
            show('t1', ['A', 'B'], [true, true]);
            await autoSubmitTask('t1');
            report();
            """
        )
        self.assertEqual(result["submissions"], RESUBMIT_T1)

    def test_typed_text_goes_without_the_untouched_recommendation(self) -> None:
        result = _run_web(
            """
            show('t1', ['A', 'B'], [false, true], { value: 'later' });
            await autoSubmitTask('t1');
            report();
            """
        )
        self.assertEqual(
            result["submissions"], [{"taskId": "t1", "text": "later", "options": []}]
        )
        self.assertEqual(result["promptsFetched"], 0)

    def test_switching_the_choice_sends_the_reviewers_box(self) -> None:
        result = _run_web(
            """
            const c = show('t1', ['A', 'B', 'C'], [false, true, false]);
            box(c, 1).checked = false;
            box(c, 2).checked = true;
            await autoSubmitTask('t1');
            report();
            """
        )
        self.assertEqual(
            result["submissions"], [{"taskId": "t1", "text": "", "options": ["C"]}]
        )

    def test_adding_to_the_recommendation_sends_every_checked_box(self) -> None:
        result = _run_web(
            """
            const c = show('t1', ['A', 'B', 'C'], [false, true, false]);
            box(c, 0).checked = true;
            await autoSubmitTask('t1');
            report();
            """
        )
        self.assertEqual(
            result["submissions"],
            [{"taskId": "t1", "text": "", "options": ["A", "B"]}],
        )

    def test_unchecking_the_only_recommendation_gets_the_resubmit_prompt(
        self,
    ) -> None:
        result = _run_web(
            """
            const c = show('t1', ['A', 'B'], [false, true]);
            box(c, 1).checked = false;
            await autoSubmitTask('t1');
            report();
            """
        )
        self.assertEqual(result["submissions"], RESUBMIT_T1)

    def test_without_a_recommendation_a_checked_box_is_sent(self) -> None:
        result = _run_web(
            """
            const c = show('t1', ['A', 'B'], undefined);
            box(c, 1).checked = true;
            await autoSubmitTask('t1');
            report({ marks: [0, 1].map((i) => box(c, i).dataset.recommended || null) });
            """
        )
        self.assertEqual(result["marks"], [None, None])
        self.assertEqual(
            result["submissions"], [{"taskId": "t1", "text": "", "options": ["B"]}]
        )

    def test_without_a_recommendation_nothing_checked_gets_the_resubmit_prompt(
        self,
    ) -> None:
        result = _run_web(
            """
            show('t1', ['A', 'B'], []);
            await autoSubmitTask('t1');
            report();
            """
        )
        self.assertEqual(result["submissions"], RESUBMIT_T1)

    def test_a_rerender_of_the_same_task_keeps_the_marks_and_the_reviewers_box(
        self,
    ) -> None:
        result = _run_web(
            """
            const c = show('t1', ['A', 'B'], [false, true]);
            box(c, 0).checked = true;
            c.dataset.renderedSignature = '';
            updateOptionsDisplay(['A', 'B'], [false, true]);
            await autoSubmitTask('t1');
            report({
              marks: [0, 1].map((i) => box(c, i).dataset.recommended || null),
              checked: [0, 1].map((i) => box(c, i).checked),
            });
            """
        )
        self.assertEqual(result["marks"], [None, "true"])
        self.assertEqual(result["checked"], [True, True])
        self.assertEqual(
            result["submissions"],
            [{"taskId": "t1", "text": "", "options": ["A", "B"]}],
        )

    def test_a_rerender_of_an_untouched_task_is_still_no_answer(self) -> None:
        result = _run_web(
            """
            const c = show('t1', ['A', 'B'], [false, true]);
            c.dataset.renderedSignature = '';
            updateOptionsDisplay(['A', 'B'], [false, true]);
            await autoSubmitTask('t1');
            report();
            """
        )
        self.assertEqual(result["submissions"], RESUBMIT_T1)

    def test_a_returning_task_restored_to_the_recommendation_is_no_answer(
        self,
    ) -> None:
        result = _run_web(
            """
            taskOptionsStates = { t1: { 'option-0': false, 'option-1': true } };
            window.taskOptionsStates = taskOptionsStates;
            const c = show('t1', ['A', 'B'], [false, true]);
            await autoSubmitTask('t1');
            report({ checked: [0, 1].map((i) => box(c, i).checked) });
            """
        )
        self.assertEqual(result["checked"], [False, True])
        self.assertEqual(result["submissions"], RESUBMIT_T1)

    def test_a_returning_task_with_a_changed_saved_selection_sends_it(self) -> None:
        result = _run_web(
            """
            taskOptionsStates = { t1: { 'option-0': true } };
            window.taskOptionsStates = taskOptionsStates;
            const c = show('t1', ['A', 'B'], [false, true]);
            await autoSubmitTask('t1');
            report({
              marks: [0, 1].map((i) => box(c, i).dataset.recommended || null),
              checked: [0, 1].map((i) => box(c, i).checked),
            });
            """
        )
        self.assertEqual(result["marks"], [None, "true"])
        self.assertEqual(result["checked"], [True, False])
        self.assertEqual(
            result["submissions"], [{"taskId": "t1", "text": "", "options": ["A"]}]
        )


@unittest.skipUnless(_node_available(), "node runtime unavailable")
class TestVscodeCountdownWithRecommendation(unittest.TestCase):
    """The prelude's task recommends B: ``predefined_options_defaults: [false, true, false]``."""

    def _submissions(self, case_js: str) -> list:
        result = _run_vscode(
            case_js
            + "\nprocess.stdout.write(JSON.stringify({ submissions, promptsFetched }));"
        )
        return result["submissions"]

    def test_untouched_recommendation_gets_the_resubmit_prompt(self) -> None:
        self.assertEqual(
            self._submissions("boxes['option-1'].checked = true;\nawait autoSubmit();"),
            [{"text": "RESUBMIT", "options": [], "taskId": "t1"}],
        )

    def test_typed_text_goes_without_the_untouched_recommendation(self) -> None:
        self.assertEqual(
            self._submissions(
                "textarea.value = 'later';\n"
                "boxes['option-1'].checked = true;\n"
                "await autoSubmit();"
            ),
            [{"text": "later", "options": [], "taskId": "t1"}],
        )

    def test_switching_the_choice_sends_the_reviewers_box(self) -> None:
        self.assertEqual(
            self._submissions("boxes['option-2'].checked = true;\nawait autoSubmit();"),
            [{"text": "", "options": ["C"], "taskId": "t1"}],
        )

    def test_adding_to_the_recommendation_sends_every_checked_box(self) -> None:
        self.assertEqual(
            self._submissions(
                "boxes['option-0'].checked = true;\n"
                "boxes['option-1'].checked = true;\n"
                "await autoSubmit();"
            ),
            [{"text": "", "options": ["A", "B"], "taskId": "t1"}],
        )

    def test_without_a_recommendation_a_checked_box_is_sent(self) -> None:
        self.assertEqual(
            self._submissions(
                "currentConfig = { task_id: 't1', predefined_options: ['A', 'B', 'C'] };\n"
                "boxes['option-1'].checked = true;\n"
                "await autoSubmit();"
            ),
            [{"text": "", "options": ["B"], "taskId": "t1"}],
        )

    def test_without_a_recommendation_nothing_checked_gets_the_resubmit_prompt(
        self,
    ) -> None:
        self.assertEqual(
            self._submissions(
                "currentConfig.predefined_options_defaults = [];\nawait autoSubmit();"
            ),
            [{"text": "RESUBMIT", "options": [], "taskId": "t1"}],
        )


class TestManualSubmitIsUnchanged(unittest.TestCase):
    def test_manual_submit_still_sends_every_checked_box(self) -> None:
        body = _extract_function_body(
            APP_JS.read_text(encoding="utf-8"), "submitFeedback"
        )
        self.assertIn('input[type="checkbox"]:checked', body)
        self.assertNotIn("collectSelectedOptionsForTask", body)
        self.assertNotIn("recommended", body)

    def test_vscode_manual_submit_still_sends_every_checked_box(self) -> None:
        body = _extract_function(_vscode_source(), "submitFeedback")
        self.assertIn("checkbox.checked", body)
        self.assertNotIn("collectSelectedOptionsForAutoSubmit", body)
        self.assertNotIn("predefined_options_defaults", body)


class TestSourceContract(unittest.TestCase):
    def test_web_render_marks_the_recommended_boxes(self) -> None:
        body = _extract_function_body(_web_source(), "updateOptionsDisplay")
        self.assertRegex(body, r'checkbox\.dataset\.recommended\s*=\s*"true"')

    def test_web_collect_compares_with_the_mark(self) -> None:
        body = _extract_function_body(_web_source(), "collectSelectedOptionsForTask")
        self.assertIn("dataset.recommended", body)

    def test_vscode_collect_compares_with_the_recommendation(self) -> None:
        body = _extract_function(
            _vscode_source(), "collectSelectedOptionsForAutoSubmit"
        )
        self.assertIn("predefined_options_defaults", body)

    def test_no_interaction_state_came_back(self) -> None:
        for source in (_web_source(), _vscode_source()):
            self.assertNotIn("taskUserOptionInteracted", source)
            self.assertIsNone(re.search(r"optionsTouched|userTouchedOptions", source))


class TestDocsDescribeTheRule(unittest.TestCase):
    def test_architecture_sequence_diagrams(self) -> None:
        en = (DOCS / "architecture.md").read_text(encoding="utf-8")
        zh = (DOCS / "architecture.zh-CN.md").read_text(encoding="utf-8")
        self.assertIn("options the AI pre-checked and nobody touched are no answer", en)
        self.assertIn("AI 预勾而没人动过的选项不算回答", zh)
        self.assertNotIn("what the human typed or ticked", en)
        self.assertNotIn("人已输入/勾选的内容", zh)

    def test_mcp_tool_reference(self) -> None:
        en = (DOCS / "mcp_tools.md").read_text(encoding="utf-8")
        zh = (DOCS / "mcp_tools.zh-CN.md").read_text(encoding="utf-8")
        self.assertIn("A recommendation is not an answer", en)
        self.assertIn("推荐不等于回答", zh)
        # The comparison is with the recommendation: ticking a box and unticking it again counts
        # as untouched.
        self.assertIn("differ from the recommendation", en)
        self.assertIn("勾选和推荐不一样时", zh)

    def test_readmes(self) -> None:
        en = (REPO_ROOT / "README.md").read_text(encoding="utf-8")
        zh = (REPO_ROOT / "README.zh-CN.md").read_text(encoding="utf-8")
        self.assertNotIn(
            "your typed text and checked options are submitted at zero", en
        )
        self.assertNotIn("归零时优先提交已输入的文本与勾选项", zh)
        self.assertIn(
            "a recommendation you left alone is never sent as your answer", en
        )
        self.assertIn("你没动过的推荐项不会被当成你的回答", zh)


if __name__ == "__main__":
    unittest.main()

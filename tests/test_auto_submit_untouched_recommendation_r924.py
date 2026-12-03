"""倒计时自动提交时，AI 预勾且用户未改动的推荐项不算作答。

Web 页面与 VS Code 面板一致：

- 倒计时到期时，勾选与 AI 推荐完全一致视为未作答：无文字则发 ``resubmit_prompt``，
  有文字则只发文字，不带推荐项。
- 与推荐有任何不同（多勾、少勾、改项）视为用户作答：发送全部已勾选项与文字；
  全部取消且无文字时仍发 ``resubmit_prompt``。
- 无推荐（``list[str]``）时，勾选项照常发送。
- Web 给推荐复选框写 ``data-recommended="true"``；VS Code 读
  ``currentConfig.predefined_options_defaults``。重渲染或恢复勾选后标记仍跟推荐。
  ``GET /api/tasks`` 列表不含选项，Web 不能从 ``window.currentTasks`` 推断推荐。
- 手动点「提交」时，已勾推荐项照常发送。

After the cutover the Python product and the page scripts are gone. This file keeps the tests that read files that stay: the VS Code panel, the stylesheets, the locales and the guides.
"""

from __future__ import annotations

import unittest
from pathlib import Path

from tests.test_auto_submit_recommended_options_r715 import (
    _run_vscode,
    _vscode_source,
)
from tests.test_multi_task_poll_controller_lifecycle_r452 import (
    _node_available,
)
from tests.test_vscode_task_local_cache_prune_r452 import _extract_function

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


REPO_ROOT = Path(__file__).resolve().parents[1]
DOCS = REPO_ROOT / "docs"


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
    def test_vscode_manual_submit_still_sends_every_checked_box(self) -> None:
        body = _extract_function(_vscode_source(), "submitFeedback")
        self.assertIn("checkbox.checked", body)
        self.assertNotIn("collectSelectedOptionsForAutoSubmit", body)
        self.assertNotIn("predefined_options_defaults", body)


class TestSourceContract(unittest.TestCase):
    def test_vscode_collect_compares_with_the_recommendation(self) -> None:
        body = _extract_function(
            _vscode_source(), "collectSelectedOptionsForAutoSubmit"
        )
        self.assertIn("predefined_options_defaults", body)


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
            "A recommendation you left alone is never sent as your answer", en
        )
        self.assertIn("你没动过的推荐项不会被当成你的回答", zh)


if __name__ == "__main__":
    unittest.main()

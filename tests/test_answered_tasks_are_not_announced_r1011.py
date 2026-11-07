"""R1011 回归护栏：网页、VS Code 面板和扩展宿主都不通知一个第一次看到时就已经答完的问题。

背景：

一个问题可以在某个客户端读到它之前就被回答：用户在另一个客户端里答了，或者倒计时到了、自动
提交了。对读到它的客户端来说，这个任务第一次出现就是 ``completed``。R925、R926 只在断线之后的
第一份列表里把已完成的任务排除在通知之外；之后的每一份列表，三个客户端都把没见过的任务一律
当成新问题：

- 网页（``multi_task.js`` 的 ``updateTasksList``）：新增了几个任务就通知几个，已完成的也算；只有
  一个新增任务且它已完成时，通知里还会说出那个已经答完的问题的开头；
- 面板（``webview-ui.js`` 的 ``buildTaskTabsRenderState``）：只有断线之后的第一份列表排除已完成
  的任务（``openTasksOnly``），之后的列表里已完成的新任务也报给通知；
- 扩展宿主（``extension.ts`` 的 ``updateStatusBar``）：开始跟踪（``extTaskTrackingInitialized``）
  之后不看状态，真实的扩展宿主里复现过：一个已完成的任务出现，宿主调用了
  ``dispatchNewTaskNotification``。

用户点开通知，看到的是一个没有任何可答之处的问题；有声音时还会白响一次。

契约：

- 一个任务第一次出现在客户端的列表里就是 ``completed``：不通知，不计入通知里的条数，它的文字
  也不会成为通知的正文。三个客户端一致，没有「只有断线之后」的例外。
- 一个任务先是未完成、被通知过，之后才完成：只通知那一次，完成时不再通知。
- 其余不变：没见过的未完成任务照常通知，几个只报条数，第一份列表仍是基线。

扩展宿主这一条由 ``packages/vscode/test/host-first-question.test.js`` 在真实的扩展宿主里测，源码
形状由 R925 的测试钉住；这里测网页和面板，并钉住面板不再有「只在断线之后排除已完成」的参数
``openTasksOnly``。
"""

from __future__ import annotations

import re
import shutil
from pathlib import Path

import pytest

from tests.test_first_question_reaches_a_listening_page_r926 import _panel
from tests.test_new_task_notification_summary_r831 import (
    BACK,
    FRONT,
    NO_ACTIVE,
    _flow,
)

pytestmark = pytest.mark.skipif(
    shutil.which("node") is None, reason="node runtime unavailable"
)

REPO_ROOT = Path(__file__).resolve().parent.parent
WEBVIEW_UI_JS = REPO_ROOT / "packages" / "vscode" / "webview-ui.js"

OLD = "task('task-old', 'an old question')"
ANSWERED = "{ status: 'completed' }"
SETUPS = pytest.mark.parametrize(
    "setup", [FRONT, BACK, NO_ACTIVE], ids=["front", "back", "idle"]
)


def _announced(setup: str, tasks_js: str) -> list[tuple[int, str]]:
    got = _flow(
        f"""
        {setup}
        currentTasks = [{OLD}];
        updateTasksList({tasks_js});
        flush();
        out();
        """
    )
    return [(event["count"], event["summary"]) for event in got["events"]]


class TestThePage:
    @SETUPS
    def test_a_request_answered_before_the_page_saw_it_is_not_announced(
        self, setup: str
    ) -> None:
        got = _announced(
            setup, f"[{OLD}, task('done', 'answered elsewhere', {ANSWERED})]"
        )
        assert got == []

    @SETUPS
    def test_answered_requests_are_not_counted_and_do_not_lend_their_words(
        self, setup: str
    ) -> None:
        got = _announced(
            setup,
            f"[{OLD}, task('done-1', 'answered first', {ANSWERED}), "
            f"task('open', 'still waiting'), "
            f"task('done-2', 'answered last', {ANSWERED})]",
        )
        assert got == [(1, "still waiting")]

    @SETUPS
    def test_only_the_open_requests_are_counted(self, setup: str) -> None:
        got = _announced(
            setup,
            f"[{OLD}, task('a', 'one'), task('done', 'x', {ANSWERED}), task('b', 'two')]",
        )
        assert got == [(2, "")]

    @SETUPS
    def test_open_requests_alone_are_counted_as_before(self, setup: str) -> None:
        assert _announced(setup, f"[{OLD}, task('a', 'one'), task('b', 'two')]") == [
            (2, "")
        ]
        assert _announced(setup, f"[{OLD}, task('a', 'one')]") == [(1, "one")]

    @SETUPS
    def test_a_list_of_answered_requests_only_is_silent(self, setup: str) -> None:
        got = _announced(
            setup,
            f"[{OLD}, task('done-1', 'a', {ANSWERED}), task('done-2', 'b', {ANSWERED})]",
        )
        assert got == []

    def test_a_request_is_announced_once_and_not_again_when_it_is_answered(
        self,
    ) -> None:
        got = _flow(
            f"""
            {NO_ACTIVE}
            currentTasks = [{OLD}];
            updateTasksList([{OLD}, task('a', 'first words')]);
            updateTasksList([{OLD}, task('a', 'first words', {ANSWERED})]);
            flush();
            out();
            """
        )
        assert [(e["count"], e["summary"]) for e in got["events"]] == [
            (1, "first words")
        ]

    def test_open_requests_that_come_with_an_answered_one_still_gather_in_one_hint(
        self,
    ) -> None:
        got = _flow(
            f"""
            {FRONT}
            currentTasks = [{OLD}];
            updateTasksList([{OLD}, task('a', 'one')]);
            updateTasksList([{OLD}, task('a', 'one'), task('done', 'x', {ANSWERED})]);
            updateTasksList([{OLD}, task('a', 'one'), task('done', 'x', {ANSWERED}), task('b', 'two')]);
            flush();
            out();
            """
        )
        assert [(e["count"], e["summary"]) for e in got["events"]] == [(2, "")]


class TestThePanel:
    def test_a_request_answered_before_the_panel_saw_it_is_not_announced(self) -> None:
        assert (
            _panel("render([task('a')]);\nrender([task('a'), task('b', 'completed')]);")
            == []
        )

    def test_the_open_request_next_to_an_answered_one_is_announced(self) -> None:
        assert _panel(
            "render([task('a')]);\n"
            "render([task('a'), task('b', 'completed'), task('c')]);"
        ) == [["c"]]

    def test_open_requests_are_announced_as_before(self) -> None:
        assert _panel(
            "render([task('a')]);\nrender([task('a'), task('b'), task('c', 'active')]);"
        ) == [["b", "c"]]

    def test_a_request_is_announced_once_and_not_again_when_it_is_answered(
        self,
    ) -> None:
        assert _panel(
            "render([task('a')]);\n"
            "render([task('a'), task('b')]);\n"
            "render([task('a'), task('b', 'completed')]);"
        ) == [["b"]]

    def test_the_first_list_after_an_outage_is_as_it_was(self) -> None:
        assert _panel(
            "handleTasksPollFailure();\n"
            "render([task('a'), task('b', 'completed'), task('c')]);"
        ) == [["a", "c"]]

    def test_the_helper_has_no_mode_for_the_first_list_only(self) -> None:
        source = WEBVIEW_UI_JS.read_text(encoding="utf-8")
        assert "openTasksOnly" not in source
        assert re.search(
            r"function buildTaskTabsRenderState\(tasks, previousTaskIds, collectNewTaskData\) \{",
            source,
        )

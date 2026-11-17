"""回归：三端不通知第一次看到时已完成的问题。

任务可能在客户端首次拉列表前就被回答。此前网页、VS Code 面板和扩展宿主会把这种任务当新问题通知。

契约：

- 任务第一次在列表里就是 ``completed``：不通知，不计入条数，文字不进通知正文。
- 先未完成并通知过、之后再完成：只通知未完成那一次。
- 其余不变：没见过的未完成任务照常通知。

扩展宿主由 ``packages/vscode/test/host-first-question.test.js`` 覆盖；本文件测网页和面板，
并确认面板不再用 ``openTasksOnly`` 仅在断线后排除已完成任务。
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

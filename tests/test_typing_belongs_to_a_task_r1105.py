"""The typing marker belongs to the task it was made in, in the VS Code panel.

While somebody types, the panel keeps the countdown alive: when 15 s are left it asks the server
for 60 s more, and at zero it holds instead of sending the draft. "Somebody types" was one number, the
time of the last keystroke, and it was valid for 10 s whatever task was on screen. A person who typed an
answer and sent it saw the next task take 69 s instead of 10 s.

What is pinned now:

* The input listener of the panel records the task that is on screen together with the time, and it does
  so before it looks for a box, so a keystroke without a task is recorded as such.
* ``isUserActivelyTyping()`` is false while another task is on screen than the one that was typed in. It
  reads the task on screen when it is asked, and a person who goes back to the task within 10 s still has
  the hold they had earned.
* A keystroke made when no task was on screen has no owner and counts for the task that comes next.
* Both tick paths follow: the extension is not asked for, and the countdown is not held at zero, for a
  task that nobody typed in. The 10 s window, the trigger of 15 s and the extension are as before.

Pattern: C (runtime). The real functions of ``webview-ui.js`` run in Node.

The Rust cutover removed the Python code that this file tested. The page half is gone with the page
script. The record is docs/rust-rewrite/cutover/tests-done-b.tsv.
"""

from __future__ import annotations

from typing import Any

import pytest

from tests.test_panel_insert_code_tells_the_box_listeners_r1050 import (
    _run as _run_panel_listener,
)
from tests.test_typing_extension_keeps_the_task_alive_r883 import (
    _node_available,
    _vscode_case,
)

pytestmark = pytest.mark.skipif(
    not _node_available(), reason="node runtime unavailable"
)


def _listener_case(case_js: str) -> dict[str, Any]:
    result: dict[str, Any] = _run_panel_listener(case_js)
    return result


class TestThePanel:
    def test_a_keystroke_in_one_task_is_no_sign_of_life_in_the_next(self) -> None:
        out = _vscode_case(
            """
            activeTaskId = 't1';
            lastFeedbackTypingTaskId = 't1';
            typeNow();
            activeTaskId = 't2';
            const typingInNext = isUserActivelyTyping();
            maybeAutoExtendCountdownForTyping('t2', 10);
            await flush();
            const callsForNext = fetchCalls.length;
            activeTaskId = 't1';
            const typingBack = isUserActivelyTyping();
            maybeAutoExtendCountdownForTyping('t1', 10);
            await flush();
            process.stdout.write(JSON.stringify({
              typingInNext, callsForNext, typingBack, callsAfterBack: fetchCalls.length }));
            """
        )
        assert out == {
            "typingInNext": False,
            "callsForNext": 0,
            "typingBack": True,
            "callsAfterBack": 1,
        }

    def test_the_next_task_is_answered_at_zero_and_not_held(self) -> None:
        out = _vscode_case(
            """
            activeTaskId = 't1';
            lastFeedbackTypingTaskId = 't1';
            typeNow();
            activeTaskId = 't2';
            startCountdown(10, 't2', 0, fake / 1000);
            tickFn();
            await flush();
            process.stdout.write(JSON.stringify({ autoSubmitted, calls: fetchCalls.length }));
            """
        )
        assert out == {"autoSubmitted": ["t2"], "calls": 0}

    def test_the_task_that_was_typed_in_is_still_held_at_zero(self) -> None:
        out = _vscode_case(
            """
            activeTaskId = 't2';
            lastFeedbackTypingTaskId = 't2';
            typeNow();
            startCountdown(10, 't2', 0, fake / 1000);
            tickFn();
            await flush();
            process.stdout.write(JSON.stringify({ autoSubmitted, calls: fetchCalls.length }));
            """
        )
        assert out == {"autoSubmitted": [], "calls": 1}

    def test_a_marker_without_an_owner_still_counts_for_any_task(self) -> None:
        out = _vscode_case(
            """
            activeTaskId = null;
            lastFeedbackTypingTaskId = null;
            typeNow();
            const typingWithNoTask = isUserActivelyTyping();
            activeTaskId = 'any-task';
            process.stdout.write(JSON.stringify({
              typingWithNoTask, typing: isUserActivelyTyping() }));
            """
        )
        assert out == {"typingWithNoTask": True, "typing": True}

    def test_the_marker_of_a_task_that_went_away_does_not_hold_the_next(self) -> None:
        out = _vscode_case(
            """
            activeTaskId = 't1';
            lastFeedbackTypingTaskId = 't1';
            typeNow();
            activeTaskId = null;
            const typingWhenNoTask = isUserActivelyTyping();
            activeTaskId = 't3';
            process.stdout.write(JSON.stringify({
              typingWhenNoTask, typingOther: isUserActivelyTyping() }));
            """
        )
        assert out == {"typingWhenNoTask": False, "typingOther": False}

    def test_the_window_of_ten_seconds_is_as_before(self) -> None:
        out = _vscode_case(
            """
            activeTaskId = 't1';
            lastFeedbackTypingTaskId = 't1';
            typeNow();
            fake += TYPING_HOLD_IDLE_MS - 1;
            const justInside = isUserActivelyTyping();
            fake += 1;
            process.stdout.write(JSON.stringify({
              justInside, atTheEdge: isUserActivelyTyping() }));
            """
        )
        assert out == {"justInside": True, "atTheEdge": False}

    def test_the_real_listener_records_the_task_that_is_on_screen(self) -> None:
        out = _listener_case(
            """
            textarea.value = 'draft ';
            textarea.selectionStart = textarea.selectionEnd = 6;
            insertCodeBlockIntoFeedbackTextarea('code', '');
            const owner = lastFeedbackTypingTaskId;
            const inTask = isUserActivelyTyping();
            activeTaskId = 'task-b';
            const elsewhere = isUserActivelyTyping();
            activeTaskId = 'task-a';
            process.stdout.write(JSON.stringify({
              owner, inTask, elsewhere, back: isUserActivelyTyping() }));
            """
        )
        assert out == {
            "owner": "task-a",
            "inTask": True,
            "elsewhere": False,
            "back": True,
        }

    def test_the_real_listener_records_a_keystroke_with_no_task_as_such(self) -> None:
        out = _listener_case(
            """
            textarea.value = '';
            textarea.selectionStart = textarea.selectionEnd = 0;
            insertCodeBlockIntoFeedbackTextarea('code', '');
            const ownerBefore = lastFeedbackTypingTaskId;
            activeTaskId = null;
            textarea.value = '';
            textarea.selectionStart = textarea.selectionEnd = 0;
            insertCodeBlockIntoFeedbackTextarea('code', '');
            const owner = lastFeedbackTypingTaskId;
            activeTaskId = 'task-c';
            process.stdout.write(JSON.stringify({
              ownerBefore, owner, typingNext: isUserActivelyTyping() }));
            """
        )
        assert out == {"ownerBefore": "task-a", "owner": None, "typingNext": True}

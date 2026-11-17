"""The typing marker belongs to the task it was made in, on the page and in the panel.

What went wrong
---------------
While somebody types, the page keeps the countdown alive: when 15 s are left it asks the server
for 60 s more, and at zero it holds instead of sending the draft.  "Somebody types" was one number, the time
of the last keystroke (``lastFeedbackTypingAtMs``), and it was valid for 10 s whatever task was on screen.

It was seen in a real run of the prompt-switching loop with ``frontend_countdown = 10``: a person typed an answer and sent it, the
next task came up one second later, and its countdown of 10 s took 69 s (8 s, then an extension of 60 s).  The
keystrokes were in the task that was already answered; the new task was asked to stay alive for them.  The same
happens when the person types in one task and clicks the tab of another.  The default countdown is 240 s, whose
first tick is far above the 15 s of the trigger, so only short countdowns (the minimum is 10 s) were hit; for
those the hold at zero was wrong as well: the task that nobody typed in waited for up to 10 s more.

What is pinned now
------------------
* The keystroke handler of the page and the input listener of the panel record the task that is on screen
  together with the time, and they do it before they look for a box, so a keystroke without a task is recorded
  as such.
* ``isUserActivelyTyping()`` is false while another task is on screen than the one that was typed in.  It
  reads the task on screen when it is asked, so it needs no hook at the many places where the task changes,
  and a person who goes back to the task within 10 s still has the hold they had earned.
* A keystroke made when no task was on screen has no owner and counts for the task that comes next (the box is
  the one the next task shows).
* Both tick paths follow: the extension is not asked for, and the countdown is not held at zero, for a task
  that nobody typed in; the task that was typed in still is.
* The 10 s window, the trigger of 15 s and the extension itself are as before.

Pattern: C (runtime) - the real functions of ``multi_task.js`` and ``webview-ui.js`` run in Node.
"""

from __future__ import annotations

from typing import Any

import pytest

from tests.test_multi_task_poll_controller_lifecycle_r452 import _node_available
from tests.test_panel_insert_code_tells_the_box_listeners_r1050 import (
    _run as _run_panel_listener,
)
from tests.test_typing_extension_keeps_the_task_alive_r883 import (
    _vscode_case,
    _web_case,
)

pytestmark = pytest.mark.skipif(
    not _node_available(), reason="node runtime unavailable"
)

# a second task, as the page and the panel list it
NEXT_TASK = (
    "window.currentTasks.push({ task_id: 't2', auto_resubmit_timeout: 240,"
    " extends_used: 0, extends_max: 3 });"
)
TYPED = "handleRealtimeTextareaAutosave({ currentTarget: { value: 'an answer' } });"


def _listener_case(case_js: str) -> dict[str, Any]:
    result: dict[str, Any] = _run_panel_listener(case_js)
    return result


class TestThePage:
    def test_the_handler_records_the_task_that_is_on_screen(self) -> None:
        out = _web_case(
            f"""
            setUp(0);
            window.lastFeedbackTypingAtMs = 0;
            window.lastFeedbackTypingTaskId = null;
            {TYPED}
            process.stdout.write(JSON.stringify({{
              owner: window.lastFeedbackTypingTaskId,
              stamped: window.lastFeedbackTypingAtMs === fake,
              typing: isUserActivelyTyping(),
            }}));
            """
        )
        assert out == {"owner": "t1", "stamped": True, "typing": True}

    def test_a_keystroke_in_one_task_is_no_sign_of_life_in_the_next(self) -> None:
        out = _web_case(
            f"""
            setUp(0);
            {TYPED}
            {NEXT_TASK}
            activeTaskId = 't2';
            const typingInNext = isUserActivelyTyping();
            maybeAutoExtendCountdownForTyping('t2', 10);
            await flush();
            const callsForNext = fetchCalls.length;
            activeTaskId = 't1';
            const typingBack = isUserActivelyTyping();
            maybeAutoExtendCountdownForTyping('t1', 10);
            await flush();
            process.stdout.write(JSON.stringify({{
              typingInNext, callsForNext, typingBack, callsAfterBack: fetchCalls.length }}));
            """
        )
        assert out == {
            "typingInNext": False,
            "callsForNext": 0,
            "typingBack": True,
            "callsAfterBack": 1,
        }

    def test_the_next_task_is_answered_at_zero_and_not_held(self) -> None:
        out = _web_case(
            f"""
            setUp(0);
            {TYPED}
            {NEXT_TASK}
            activeTaskId = 't2';
            window.taskDeadlines['t2'] = fake / 1000;
            window.serverTimeOffset = 0;
            taskCountdowns['t2'] = {{
              remaining: 0, timeout: 10, timer: TASK_COUNTDOWN_SHARED_TIMER_SENTINEL }};
            tickTaskCountdown('t2');
            await flush();
            process.stdout.write(JSON.stringify({{ autoSubmitted, calls: fetchCalls.length }}));
            """
        )
        assert out == {"autoSubmitted": ["t2"], "calls": 0}

    def test_the_task_that_was_typed_in_is_still_held_at_zero(self) -> None:
        out = _web_case(
            f"""
            setUp(0);
            {NEXT_TASK}
            activeTaskId = 't2';
            {TYPED}
            window.taskDeadlines['t2'] = fake / 1000;
            window.serverTimeOffset = 0;
            taskCountdowns['t2'] = {{
              remaining: 0, timeout: 10, timer: TASK_COUNTDOWN_SHARED_TIMER_SENTINEL }};
            tickTaskCountdown('t2');
            await flush();
            process.stdout.write(JSON.stringify({{ autoSubmitted, calls: fetchCalls.length }}));
            """
        )
        assert out == {"autoSubmitted": [], "calls": 1}

    def test_a_keystroke_with_no_task_on_screen_counts_for_the_next_task(self) -> None:
        out = _web_case(
            f"""
            setUp(0);
            {TYPED}
            const ownerBefore = window.lastFeedbackTypingTaskId;
            activeTaskId = null;
            {TYPED}
            const owner = window.lastFeedbackTypingTaskId;
            const typingWithNoTask = isUserActivelyTyping();
            activeTaskId = 't2';
            process.stdout.write(JSON.stringify({{
              ownerBefore, owner, typingWithNoTask, typingNext: isUserActivelyTyping() }}));
            """
        )
        assert out == {
            "ownerBefore": "t1",
            "owner": None,
            "typingWithNoTask": True,
            "typingNext": True,
        }

    def test_the_marker_of_a_task_that_went_away_does_not_hold_the_next(self) -> None:
        out = _web_case(
            f"""
            setUp(0);
            {TYPED}
            activeTaskId = null;
            const typingWhenNoTask = isUserActivelyTyping();
            activeTaskId = 't3';
            process.stdout.write(JSON.stringify({{
              typingWhenNoTask, typingOther: isUserActivelyTyping() }}));
            """
        )
        assert out == {"typingWhenNoTask": False, "typingOther": False}

    def test_the_window_of_ten_seconds_is_as_before(self) -> None:
        out = _web_case(
            f"""
            setUp(0);
            {TYPED}
            fake += TYPING_HOLD_IDLE_MS - 1;
            const justInside = isUserActivelyTyping();
            fake += 1;
            process.stdout.write(JSON.stringify({{
              justInside, atTheEdge: isUserActivelyTyping() }}));
            """
        )
        assert out == {"justInside": True, "atTheEdge": False}

    def test_a_marker_without_an_owner_still_counts_for_any_task(self) -> None:
        # The typing-hold code only sets the time and nothing else.
        out = _web_case(
            """
            setUp(0);
            window.lastFeedbackTypingTaskId = null;
            typeNow();
            activeTaskId = 'any-task';
            process.stdout.write(JSON.stringify({ typing: isUserActivelyTyping() }));
            """
        )
        assert out == {"typing": True}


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

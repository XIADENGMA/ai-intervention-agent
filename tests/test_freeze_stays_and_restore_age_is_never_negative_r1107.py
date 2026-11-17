"""A frozen task stays frozen when the settings change, and a restored task never gets
more time than its timeout because the clock of the machine was set back.

1. ``POST /api/tasks/<id>/freeze`` (``Task.freeze_deadline``) turns the countdown of a task off for
   good. The task keeps ``auto_resubmit_timeout_explicit = False`` when it was created without a
   timeout of its own, and ``update_auto_resubmit_timeout_for_all`` (the settings hot reload) gives
   every task of that kind the new default. So a task frozen on purpose got a countdown again at
   the next change of ``feedback.auto_resubmit_timeout``, one that counts from the creation of the
   task and was often over already: the page then sent the answer at once. A freeze is a value set
   for this one task, which is what the flag means, so it sets the flag.
2. ``TaskQueue._restore`` puts the age of a task into the monotonic clock as
   ``monotonic() - (now - created_at)``. When the wall clock went back between the save and the
   restore, ``created_at`` is later than ``now``, the age is negative, and the task got its timeout
   plus the size of the jump (a clock set back by one hour gave 3 600 s extra). The age cannot be
   less than nothing.
"""

from __future__ import annotations

import json
import logging
import tempfile
import time
import unittest
from datetime import UTC, datetime, timedelta
from pathlib import Path

from ai_intervention_agent.task_queue import Task, TaskQueue


class TestAFrozenTaskStaysFrozen(unittest.TestCase):
    def _queue(self, persist: Path | None = None) -> TaskQueue:
        queue = TaskQueue(persist_path=str(persist) if persist else None)
        self.addCleanup(queue.stop_cleanup)
        return queue

    def test_freezing_marks_the_value_as_this_task_own(self) -> None:
        task = Task(task_id="t", prompt="p", auto_resubmit_timeout=240)
        self.assertFalse(task.auto_resubmit_timeout_explicit)
        self.assertEqual(task.freeze_deadline(), (True, None))
        self.assertTrue(task.auto_resubmit_timeout_explicit)
        self.assertEqual(task.auto_resubmit_timeout, 0)

    def test_a_refused_freeze_changes_nothing(self) -> None:
        # Created while the countdown was off for everybody: nothing to freeze, and the task still
        # follows the settings when the countdown is switched on again.
        off = Task(task_id="off", prompt="p", auto_resubmit_timeout=0)
        self.assertEqual(off.freeze_deadline(), (False, "already_frozen"))
        self.assertFalse(off.auto_resubmit_timeout_explicit)
        done = Task(
            task_id="done", prompt="p", auto_resubmit_timeout=240, status="completed"
        )
        self.assertEqual(done.freeze_deadline(), (False, "task_completed"))
        self.assertFalse(done.auto_resubmit_timeout_explicit)

    def test_a_new_default_does_not_give_a_frozen_task_its_countdown_back(self) -> None:
        queue = self._queue()
        queue.add_task("frozen", "p", auto_resubmit_timeout=240)
        queue.add_task("follows", "p", auto_resubmit_timeout=240)
        self.assertEqual(queue.freeze_task_deadline("frozen")[:2], (True, None))

        updated = queue.update_auto_resubmit_timeout_for_all(120)

        frozen, follows = queue.get_task("frozen"), queue.get_task("follows")
        assert frozen is not None and follows is not None
        self.assertEqual(frozen.auto_resubmit_timeout, 0)
        self.assertEqual(frozen.get_remaining_time(), 0)
        self.assertFalse(frozen.is_expired())
        self.assertEqual(follows.auto_resubmit_timeout, 120)
        self.assertEqual(
            updated, 1, "only the task that follows the settings was changed"
        )

    def test_switching_the_countdown_off_and_on_does_not_wake_it_either(self) -> None:
        queue = self._queue()
        queue.add_task("frozen", "p", auto_resubmit_timeout=240)
        queue.add_task("follows", "p", auto_resubmit_timeout=240)
        queue.freeze_task_deadline("frozen")

        queue.update_auto_resubmit_timeout_for_all(0)
        queue.update_auto_resubmit_timeout_for_all(300)

        frozen, follows = queue.get_task("frozen"), queue.get_task("follows")
        assert frozen is not None and follows is not None
        self.assertEqual(frozen.auto_resubmit_timeout, 0)
        self.assertEqual(follows.auto_resubmit_timeout, 300)

    def test_it_stays_frozen_after_a_restart_and_a_later_change(self) -> None:
        with tempfile.TemporaryDirectory() as tmp:
            path = Path(tmp) / "tasks.json"
            first = self._queue(path)
            first.add_task("frozen", "p", auto_resubmit_timeout=240)
            first.freeze_task_deadline("frozen")
            first.stop_cleanup()

            second = self._queue(path)
            frozen = second.get_task("frozen")
            assert frozen is not None
            self.assertEqual(frozen.auto_resubmit_timeout, 0)
            self.assertTrue(frozen.auto_resubmit_timeout_explicit)
            self.assertEqual(second.update_auto_resubmit_timeout_for_all(90), 0)
            self.assertEqual(frozen.auto_resubmit_timeout, 0)

    def test_a_task_that_was_never_frozen_still_follows_the_settings(self) -> None:
        queue = self._queue()
        queue.add_task("plain", "p", auto_resubmit_timeout=240)
        queue.add_task(
            "own", "p", auto_resubmit_timeout=3600, auto_resubmit_timeout_explicit=True
        )
        self.assertEqual(queue.update_auto_resubmit_timeout_for_all(60), 1)
        plain, own = queue.get_task("plain"), queue.get_task("own")
        assert plain is not None and own is not None
        self.assertEqual(plain.auto_resubmit_timeout, 60)
        self.assertEqual(own.auto_resubmit_timeout, 3600)


class TestARestoredTaskNeverGetsMoreThanItsTimeout(unittest.TestCase):
    TIMEOUT = 240

    def _restore(self, created_at: datetime, *, saved_at: datetime | None = None):
        tmp = tempfile.TemporaryDirectory()
        self.addCleanup(tmp.cleanup)
        path = Path(tmp.name) / "tasks.json"
        path.write_text(
            json.dumps(
                {
                    "version": 1,
                    "saved_at": (saved_at or datetime.now(UTC)).isoformat(),
                    "active_task_id": None,
                    "tasks": [
                        {
                            "task_id": "t",
                            "prompt": "p",
                            "predefined_options": [],
                            "auto_resubmit_timeout": self.TIMEOUT,
                            "created_at": created_at.isoformat(),
                            "status": "pending",
                        }
                    ],
                }
            ),
            encoding="utf-8",
        )
        queue = TaskQueue(persist_path=str(path))
        self.addCleanup(queue.stop_cleanup)
        task = queue.get_task("t")
        assert task is not None
        return task

    def test_a_task_dated_in_the_future_gets_its_timeout_and_no_more(self) -> None:
        task = self._restore(datetime.now(UTC) + timedelta(hours=1))
        remaining = task.get_remaining_time()
        self.assertLessEqual(
            remaining, self.TIMEOUT, "the clock jump became extra time"
        )
        self.assertGreaterEqual(remaining, self.TIMEOUT - 5)
        self.assertLessEqual(
            task.get_deadline_monotonic() - time.monotonic(), self.TIMEOUT
        )

    def test_a_task_dated_a_day_ahead_is_the_same(self) -> None:
        task = self._restore(datetime.now(UTC) + timedelta(days=1))
        self.assertLessEqual(task.get_remaining_time(), self.TIMEOUT)

    def test_a_task_of_one_minute_ago_has_the_rest_of_its_time(self) -> None:
        task = self._restore(datetime.now(UTC) - timedelta(seconds=60))
        remaining = task.get_remaining_time()
        self.assertLessEqual(remaining, self.TIMEOUT - 59)
        self.assertGreaterEqual(remaining, self.TIMEOUT - 65)

    def test_a_task_older_than_its_timeout_is_over(self) -> None:
        task = self._restore(datetime.now(UTC) - timedelta(seconds=self.TIMEOUT + 100))
        self.assertEqual(task.get_remaining_time(), 0)
        self.assertTrue(task.is_expired())

    def test_a_file_saved_in_the_future_is_not_said_to_be_saved_before_zero_seconds(
        self,
    ) -> None:
        with self.assertLogs(
            "ai_intervention_agent.task_queue", level=logging.INFO
        ) as logs:
            self._restore(
                datetime.now(UTC) - timedelta(seconds=5),
                saved_at=datetime.now(UTC) + timedelta(hours=1),
            )
        restored = [line for line in logs.output if "恢复了" in line]
        self.assertEqual(len(restored), 1, logs.output)
        self.assertIn("保存于 0s 前", restored[0])


if __name__ == "__main__":
    unittest.main()

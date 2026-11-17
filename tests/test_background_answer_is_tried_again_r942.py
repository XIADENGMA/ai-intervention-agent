"""网页后台任务回答未送达时，下一次任务列表应重试提交。

倒计时归零会调用 ``autoSubmitTask``。若 5xx 或请求未达服务端，任务仍在列表中；
原先 ``updateTasksList`` 只给缺条目或当前 active 且无 timer 的任务补倒计时，
后台任务失败一次后不再提交。

现在每次拉列表都会检查已结束倒计时：服务端剩余为 0 则再提交（间隔至少 30 秒）；
他端延长过则重建倒计时。``auto_resubmit_timeout <= 0`` 的任务仍不处理。
"""

from __future__ import annotations

import unittest

from tests.test_countdown_sends_the_tasks_own_images_r936 import _run_page
from tests.test_multi_task_poll_controller_lifecycle_r452 import _node_available

SETUP = """
async function flush() { for (let i = 0; i < 50; i += 1) await Promise.resolve(); }
function task(id, status, remaining, total) {
  return { task_id: id, status, auto_resubmit_timeout: total === undefined ? 240 : total, remaining_time: remaining };
}
updateTasksList([task('A', 'pending', 100), task('B', 'active', 200)]);
// A's countdown ended and its answer did not go through: the entry stays, without a timer
taskCountdowns['A'].timer = null;
"""


def _page(case_js: str) -> dict:
    return _run_page(SETUP + case_js)


@unittest.skipUnless(_node_available(), "node runtime unavailable")
class TestAnEndedBackgroundCountdown(unittest.TestCase):
    def test_an_answer_that_did_not_go_through_is_tried_again(self) -> None:
        result = _page(
            """
            autoSubmitAttempted['A'] = Date.now() - 31 * 1000;
            updateTasksList([task('A', 'pending', 0), task('B', 'active', 190)]);
            await flush();
            report();
            """
        )
        self.assertEqual(
            result["submissions"],
            [{"taskId": "A", "text": "RESUBMIT", "options": [], "images": []}],
        )

    def test_attempts_are_still_at_least_the_retry_interval_apart(self) -> None:
        result = _page(
            """
            autoSubmitAttempted['A'] = Date.now() - 5 * 1000;
            updateTasksList([task('A', 'pending', 0), task('B', 'active', 190)]);
            await flush();
            report();
            """
        )
        self.assertEqual(result["submissions"], [])

    def test_a_deadline_extended_elsewhere_starts_the_countdown_again(self) -> None:
        result = _page(
            """
            updateTasksList([task('A', 'pending', 50), task('B', 'active', 190)]);
            await flush();
            const entry = taskCountdowns['A'];
            report({ running: entry.timer === TASK_COUNTDOWN_SHARED_TIMER_SENTINEL, remaining: entry.remaining });
            """
        )
        self.assertEqual(result["submissions"], [])
        self.assertEqual((result["running"], result["remaining"]), (True, 50))

    def test_control_a_frozen_countdown_is_left_alone(self) -> None:
        result = _page(
            """
            updateTasksList([task('A', 'pending', 0, 0), task('B', 'active', 190)]);
            await flush();
            report({ entry: taskCountdowns['A'] || null });
            """
        )
        self.assertEqual(result["submissions"], [])
        self.assertIsNone(result["entry"])

    def test_control_the_task_on_screen_is_tried_again_as_before(self) -> None:
        result = _page(
            """
            taskCountdowns['B'].timer = null;
            updateTasksList([task('A', 'pending', 100), task('B', 'active', 0)]);
            await flush();
            report();
            """
        )
        self.assertEqual([s["taskId"] for s in result["submissions"]], ["B"])


if __name__ == "__main__":
    unittest.main()

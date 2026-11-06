"""R942 回归护栏：网页上后台任务的回答没发出去，下一次任务列表会再试一次。

背景：

- R938 让后台任务的倒计时归零就提交。倒计时走完后条目留着、``timer`` 置空；提交被拒绝（5xx）
  或者请求没到服务端（服务暂时不在）时，任务还在列表里，可 ``updateTasksList`` 只给两种倒计时
  补救：没有条目的，以及服务端当前任务的（``status === "active" && !timer``）。后台任务走完的
  倒计时没人再看，回答一次失败就不再提交，要等它成了当前任务、用户切过去，或者后端超时。
  面板那边下一次任务列表会重新建标签倒计时，30 秒后自然重试。

现在走完的倒计时每次任务列表都看一眼，后台任务也一样：服务端说剩余时间已经是 0，就再
``autoSubmitTask``（两次尝试至少隔 30 秒）；别的客户端延长过（剩余时间大于 0），就重新开始倒计时。
冻结或关闭倒计时的任务（``auto_resubmit_timeout <= 0``）照旧不碰。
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

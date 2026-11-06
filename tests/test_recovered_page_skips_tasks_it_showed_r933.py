"""R933 回归护栏：离线页重新加载出来的网页，只通知断开之前这个标签页没显示过的任务。

背景：

R926 让离线页在服务恢复时写下 ``aiia:offline-recovered-at`` 再重新加载，网页读到这个标记，就把
第一份列表里没完成的任务全部当成新任务通知。可重新加载之前，这个标签页往往已经显示过其中一些：

- 只是网络断了一下，服务没重启：列表里的任务和断开前一模一样，全部又通知一遍；
- Web UI 重启后从快照恢复了原来的任务（R825），这些任务用户早就看过，也被当成新的。

扩展宿主不会这样：它记得见过哪些任务（``extKnownTaskIds``），重启后回来的旧任务不通知（R925）；
面板在拿到过列表之后照常和上一份比对。网页重新加载会丢掉内存里的一切，所以把每份列表的任务
id 记在 ``sessionStorage``（``aiia:seen-task-ids``，跟着标签页走，重新加载还在）；恢复后的第一份
列表只通知不在里面的、没完成的任务。读不到这份记录（新开的标签页、存储不可用、内容坏了）时和
以前一样全部通知；没有恢复标记时这份记录什么都不影响。
"""

from __future__ import annotations

import json
import re
import unittest

from tests.test_first_question_reaches_a_listening_page_r926 import (
    MARK,
    _counts,
    _first_list,
)
from tests.test_multi_task_poll_controller_lifecycle_r452 import (
    MULTI_TASK_JS,
    _node_available,
)
from tests.test_multi_task_tab_active_sync_loop_r610 import _extract_function_body

SEEN = "aiia:seen-task-ids"


def _recovered(seen: object, tasks_js: str) -> dict:
    seen_js = (
        f"store['{SEEN}'] = {json.dumps(seen if isinstance(seen, str) else json.dumps(seen))};"
        if seen is not None
        else ""
    )
    return _first_list(
        f"""
        {seen_js}
        store['{MARK}'] = String(Date.now() - 2000);
        updateTasksList({tasks_js});
        flush();
        out({{ seenAfter: store['{SEEN}'] }});
        """
    )


@unittest.skipUnless(_node_available(), "node runtime unavailable")
class TestARecoveredPage(unittest.TestCase):
    def test_a_task_the_tab_showed_before_the_outage_is_not_announced_again(
        self,
    ) -> None:
        result = _recovered(
            ["old"],
            "[task('old', 'asked before'), task('new', 'asked during the outage')]",
        )
        self.assertEqual(_counts(result), [(1, "asked during the outage")])

    def test_when_every_task_was_shown_before_nothing_is_announced(self) -> None:
        result = _recovered(["a", "b"], "[task('a', 'first'), task('b', 'second')]")
        self.assertEqual(result["events"], [])

    def test_without_a_record_every_open_task_is_announced_as_before(self) -> None:
        result = _recovered(None, "[task('a', 'first'), task('b', 'second')]")
        self.assertEqual(_counts(result), [(2, "")])

    def test_an_unreadable_record_announces_every_open_task(self) -> None:
        for broken in ("not json", '{"a": 1}'):
            with self.subTest(record=broken):
                result = _recovered(broken, "[task('a', 'first'), task('b', 'second')]")
                self.assertEqual(_counts(result), [(2, "")])

    def test_completed_tasks_are_still_never_announced(self) -> None:
        result = _recovered(
            ["old"],
            "[task('done', 'answered', { status: 'completed' }), task('new', 'still waiting')]",
        )
        self.assertEqual(_counts(result), [(1, "still waiting")])


@unittest.skipUnless(_node_available(), "node runtime unavailable")
class TestTheRecord(unittest.TestCase):
    def test_every_list_the_page_shows_is_remembered(self) -> None:
        result = _first_list(
            f"""
            updateTasksList([task('a', 'first'), task('b', 'second')]);
            const afterFirst = store['{SEEN}'];
            updateTasksList([task('b', 'second'), task('c', 'third')]);
            flush();
            out({{ afterFirst, afterSecond: store['{SEEN}'] }});
            """
        )
        self.assertEqual(json.loads(result["afterFirst"]), ["a", "b"])
        self.assertEqual(json.loads(result["afterSecond"]), ["b", "c"])

    def test_the_record_written_by_the_recovered_page_is_its_own_first_list(
        self,
    ) -> None:
        result = _recovered(
            ["old"], "[task('old', 'asked before'), task('new', 'asked during')]"
        )
        self.assertEqual(json.loads(result["seenAfter"]), ["old", "new"])

    def test_without_the_mark_the_record_changes_nothing(self) -> None:
        result = _first_list(
            f"""
            store['{SEEN}'] = JSON.stringify(['x']);
            updateTasksList([task('a', 'baseline')]);
            updateTasksList([task('a', 'baseline'), task('x', 'arrived later')]);
            flush();
            out();
            """
        )
        self.assertEqual(_counts(result), [(1, "arrived later")])

    def test_storage_that_refuses_writes_changes_nothing(self) -> None:
        result = _first_list(
            """
            storageBroken = true;
            updateTasksList([task('a', 'baseline')]);
            updateTasksList([task('a', 'baseline'), task('b', 'arrived later')]);
            flush();
            out();
            """
        )
        self.assertEqual(_counts(result), [(1, "arrived later")])


class TestSourceContract(unittest.TestCase):
    def test_the_record_is_read_before_the_list_overwrites_it(self) -> None:
        body = _extract_function_body(
            MULTI_TASK_JS.read_text(encoding="utf-8"), "updateTasksList"
        )
        read = body.find("_readSeenTaskIds()")
        write = body.find("_rememberSeenTaskIds(tasks)")
        early_return = body.find("return;")
        self.assertGreater(read, -1)
        self.assertGreater(write, read)
        self.assertTrue(early_return == -1 or write < early_return)
        self.assertRegex(
            body,
            re.compile(r"announceInitialSnapshot \? _readSeenTaskIds\(\) : null"),
        )


if __name__ == "__main__":
    unittest.main()

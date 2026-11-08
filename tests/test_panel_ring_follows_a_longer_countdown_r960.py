"""R960 回归护栏：倒计时被延长后，面板标签页上的圆环按新的总时长画。

背景：面板只在标签页圆环上显示倒计时，圆环画的是“剩余 / 总时长”。总时长在
``startTabCountdown`` 里记一次（``tabCountdownTimers[id].totalSeconds``），之后只要状态还在
就不再更新。用户在面板或另一个窗口里打字时，倒计时快到点会被延长 60 秒（R883，服务端把
``auto_resubmit_timeout`` 加 60），截止时间随后同步过来，总时长却还是旧的：30 秒的倒计时在
剩 10 秒时被延长，剩余变成 70、总时长仍是 30，圆环按 233% 画——实际看到的是圆环不动、
接着变空、再从另一侧涨满。页面（``multi_task.js``）在每次刷新和每次延长时都同步总时长，
面板没有。

现在 ``setTabCountdownTotal`` 在三处让圆环跟上任务：刷新时（``updateTabCountdowns``，以及
任务列表变化后重建标签页的 ``renderTaskTabs``），以及面板自己的打字延长成功时（同时更新
``allTasks`` 里的任务）。总时长不是正数时不动（那是冻结，不在这里处理）。
"""

from __future__ import annotations

import json
import textwrap
import unittest

from tests.test_auto_submit_recommended_options_r715 import _vscode_source
from tests.test_multi_task_poll_controller_lifecycle_r452 import (
    _node_available,
    _run_node,
)
from tests.test_vscode_task_local_cache_prune_r452 import _extract_function

PANEL_FUNCTIONS = (
    "getTaskIdString",
    "escapeHtml",
    "computeRemainingForTask",
    "hasTabCountdownTimers",
    "stopSharedTabCountdownTickerIfIdle",
    "_getOrCacheTabCountdownDom",
    "computeTabCountdownRemaining",
    "renderTabCountdown",
    "tickTabCountdown",
    "startTabCountdown",
    "setTabCountdownTotal",
    "updateTabCountdowns",
    "buildTaskTabsRenderState",
    "paintTabActive",
    "focusedTaskTabId",
    "restoreTaskTabFocus",
    "renderTaskTabs",
    "maybeAutoExtendCountdownForTyping",
)

PRELUDE = """
const elements = {};
function makeElement(id) {
  const el = {
    id: id || '', attrs: {}, children: [], dataset: {}, title: '', textContent: '', innerHTML: '',
    className: '',
    classList: { add() {}, remove() {}, toggle() {}, contains() { return false } },
    setAttribute(k, v) { this.attrs[k] = v },
    appendChild(child) { this.children.push(child); return child },
    addEventListener() {},
    querySelectorAll() { return [] },
    querySelector() { return null },
    remove() {},
  };
  if (id) elements[id] = el;
  return el;
}
const document = {
  hidden: false,
  contains(node) { return !!node && !!elements[node.id] },
  getElementById(id) { return elements[id] || makeElement(id) },
  createElement() { return makeElement('') },
};
let now = 1000;
function getAdjustedNowSeconds() { return now }
function t(_key, params) { return String(params && params.seconds) }
function log() {}
function notifyNewTasks() {}
function reconcileActiveTaskId() { return false }
function showTabs() {}
function hideTabs() {}
function clearAllTabCountdowns() {}
function pruneTaskLocalState() { return false }
function schedulePersistUiState() {}
function switchToTask() {}
function ensureSharedTabCountdownTicker() { tabCountdownTickerTimer = 1 }
function answerTaskWhoseTabCountdownEnded() {}
function isUserActivelyTyping() { return true }
let tabCountdownTimers = {};
let tabCountdownRemaining = {};
let tabCountdownTickerTimer = null;
let taskDeadlines = {};
let allTasks = [];
let activeTaskId = 'a';
let lastTasksHash = '';
let lastTaskIds = new Set();
let hasInitializedTaskIdTracking = true;
let serverUnreachableBeforeTracking = false;
let typingAutoExtendInFlight = false;
let typingAutoExtendBlockedTasks = {};
let typingAutoExtendNextAtMs = 0;
const TYPING_HOLD_TRIGGER_S = 15;
const TYPING_EXTEND_MIN_GAP_MS = 6000;
const SERVER_URL = '';
let lastCountdownTaskId = 'a';
let remainingSeconds = 10;
let fetchReply = null;
function fetch() {
  return Promise.resolve({ ok: !!(fetchReply && fetchReply.success), json: () => Promise.resolve(fetchReply) });
}
function ringShare(id) {
  const state = tabCountdownTimers[id];
  const offset = Number(elements['tab-countdown-progress-' + id].attrs['stroke-dashoffset']);
  return Math.round((1 - offset / state.circumference) * 1000) / 1000;
}
function task(id, total) { return { task_id: id, status: 'pending', auto_resubmit_timeout: total } }
// a 30 s countdown with 10 s left, its ring running
function startThirtySecondTask() {
  tabCountdownTimers = {};
  allTasks = [task('a', 30)];
  taskDeadlines.a = now + 10;
  startTabCountdown('a', 30, 10);
}
"""


def _run(case_js: str) -> dict:
    source = _vscode_source()
    parts = "\n\n".join(_extract_function(source, name) for name in PANEL_FUNCTIONS)
    script = "\n".join(
        (
            PRELUDE,
            parts,
            "(async () => {",
            textwrap.dedent(case_js),
            "})().catch((error) => { console.error(error && error.stack || String(error)); process.exit(1); });",
        )
    )
    return json.loads(_run_node(script))


@unittest.skipUnless(_node_available(), "node runtime unavailable")
class TestTheRingFollowsTheTask(unittest.TestCase):
    def test_a_refresh_with_a_longer_countdown_redraws_the_ring_against_it(
        self,
    ) -> None:
        out = _run(
            """
            startThirtySecondTask();
            const before = ringShare('a');
            // another window extended the task for typing: 70 s left of 90
            taskDeadlines.a = now + 70;
            updateTabCountdowns([task('a', 90)]);
            tickTabCountdown('a');
            process.stdout.write(JSON.stringify({ before, after: ringShare('a'), total: tabCountdownTimers.a.totalSeconds }));
            """
        )
        self.assertEqual(out, {"before": 0.333, "after": 0.778, "total": 90})

    def test_a_typing_extension_here_redraws_the_ring_against_the_new_total(
        self,
    ) -> None:
        out = _run(
            """
            startThirtySecondTask();
            fetchReply = { success: true, new_remaining_time: 70, new_auto_resubmit_timeout: 90 };
            maybeAutoExtendCountdownForTyping('a', 10);
            await new Promise((resolve) => setTimeout(resolve, 20));
            tickTabCountdown('a');
            process.stdout.write(JSON.stringify({
              share: ringShare('a'),
              total: tabCountdownTimers.a.totalSeconds,
              taskTotal: allTasks[0].auto_resubmit_timeout,
              taskRemaining: allTasks[0].remaining_time,
            }));
            """
        )
        self.assertEqual(
            out, {"share": 0.778, "total": 90, "taskTotal": 90, "taskRemaining": 70}
        )

    def test_a_rebuilt_tab_row_keeps_the_new_total(self) -> None:
        out = _run(
            """
            startThirtySecondTask();
            // a second task arrives with the refresh that brings the longer countdown, so the tabs are built again
            taskDeadlines.a = now + 70;
            taskDeadlines.b = now + 240;
            allTasks = [task('a', 90), task('b', 240)];
            renderTaskTabs();
            tickTabCountdown('a');
            process.stdout.write(JSON.stringify({ share: ringShare('a'), total: tabCountdownTimers.a.totalSeconds, tabs: Object.keys(tabCountdownTimers).sort() }));
            """
        )
        self.assertEqual(out, {"share": 0.778, "total": 90, "tabs": ["a", "b"]})


@unittest.skipUnless(_node_available(), "node runtime unavailable")
class TestControls(unittest.TestCase):
    def test_a_refresh_without_a_change_leaves_the_ring_as_it_was(self) -> None:
        out = _run(
            """
            startThirtySecondTask();
            now += 2;
            updateTabCountdowns([task('a', 30)]);
            tickTabCountdown('a');
            process.stdout.write(JSON.stringify({ share: ringShare('a'), total: tabCountdownTimers.a.totalSeconds }));
            """
        )
        self.assertEqual(out, {"share": 0.267, "total": 30})

    def test_a_refused_typing_extension_changes_nothing(self) -> None:
        out = _run(
            """
            startThirtySecondTask();
            fetchReply = { success: false, code: 'extends_limit_reached' };
            maybeAutoExtendCountdownForTyping('a', 10);
            await new Promise((resolve) => setTimeout(resolve, 20));
            tickTabCountdown('a');
            process.stdout.write(JSON.stringify({ share: ringShare('a'), total: tabCountdownTimers.a.totalSeconds, taskTotal: allTasks[0].auto_resubmit_timeout }));
            """
        )
        self.assertEqual(out, {"share": 0.333, "total": 30, "taskTotal": 30})

    def test_a_total_that_is_no_positive_number_is_ignored(self) -> None:
        out = _run(
            """
            startThirtySecondTask();
            const seen = [];
            for (const value of [0, -5, NaN, undefined, '90']) {
              setTabCountdownTotal('a', value);
              seen.push(tabCountdownTimers.a.totalSeconds);
            }
            setTabCountdownTotal('missing', 90);
            process.stdout.write(JSON.stringify({ seen, missing: 'missing' in tabCountdownTimers }));
            """
        )
        self.assertEqual(out, {"seen": [30, 30, 30, 30, 30], "missing": False})


if __name__ == "__main__":
    unittest.main()

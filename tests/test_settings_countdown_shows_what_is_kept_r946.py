"""R946 回归护栏：网页设置里的倒计时输入框显示服务端真正保存的值。

背景：

- 服务端 ``/api/update-feedback-config`` 把 0 当作关闭倒计时，别的值夹进
  ``[AUTO_RESUBMIT_TIMEOUT_MIN, AUTO_RESUBMIT_TIMEOUT_MAX]``（10–3600 秒），成功的回答里不带保存后
  的值。网页 ``settings-manager.js`` 只在 ``0 <= val <= 3600`` 时保存、并且原样保存：填 5，服务端存
  10、倒计时按 10 秒走，输入框却一直写着 5（要等下次打开设置读回来）；填 99999 或 -5、或者不是数字，
  什么都不保存，输入框照旧显示填进去的内容。VS Code 面板的设置（R900）早就按服务端的规则先把值
  规范化再显示和保存。

现在网页的 ``_normalizeFeedbackCountdown`` 用同样的规则：0 是 0，别的取整后夹进 10–3600；输入框改成
保存的值；不是数字时恢复成上次的值、不保存。负数原先和服务端一样变成 10，与文档“非正数关闭倒计时”
不一致；R972 起服务端和两个前端都把不是正数的值当作 0（关闭）。
"""

from __future__ import annotations

import json
import re
import unittest
from pathlib import Path

from ai_intervention_agent.server_config import (
    AUTO_RESUBMIT_TIMEOUT_MAX,
    AUTO_RESUBMIT_TIMEOUT_MIN,
)
from tests.test_settings_manager_backend_sync_queue_r452 import (
    _node_available,
    _run_node,
    _settings_manager_harness,
)

SETTINGS_MANAGER_JS = (
    Path(__file__).resolve().parents[1]
    / "src/ai_intervention_agent/static/js/settings-manager.js"
)

TYPE_AND_LEAVE = """
const elements = {};
function element(id) {
  if (!elements[id]) {
    elements[id] = {
      id, value: '', checked: false, textContent: '', innerHTML: '', style: {}, dataset: {},
      listeners: {},
      classList: { add() {}, remove() {}, contains() { return false; }, toggle() {} },
      addEventListener(type, fn) { (this.listeners[type] = this.listeners[type] || []).push(fn); },
      removeEventListener() {},
      querySelector() { return null; },
      querySelectorAll() { return []; },
      setAttribute() {},
      removeAttribute() {},
      focus() {},
    };
  }
  return elements[id];
}
sandbox.document.getElementById = (id) => element(id);
const manager = exported.settingsManager;
manager.feedbackConfig = { frontend_countdown: 120 };
manager.initEventListeners();
const input = element('feedback-countdown');
const results = [];
for (const typed of TYPED) {
  manager._pendingDebouncedFeedbackConfigUpdates = null;
  input.value = typed;
  for (const fn of input.listeners.change || []) fn({ target: input });
  const queued = manager._pendingDebouncedFeedbackConfigUpdates;
  results.push([input.value, queued ? queued.frontend_countdown : null]);
}
process.stdout.write(JSON.stringify(results));
"""


def _type(*typed: str) -> list:
    return json.loads(
        _run_node(
            _settings_manager_harness(
                TYPE_AND_LEAVE.replace("TYPED", json.dumps(list(typed)))
            )
        )
    )


@unittest.skipUnless(_node_available(), "node runtime unavailable")
class TestTheCountdownField(unittest.TestCase):
    def test_a_value_outside_the_range_shows_and_saves_what_the_server_keeps(
        self,
    ) -> None:
        self.assertEqual(
            _type("5", "99999", "45.6", "-5"),
            [["10", 10], ["3600", 3600], ["46", 46], ["0", 0]],
        )

    def test_no_number_goes_back_to_the_last_value_and_saves_nothing(self) -> None:
        self.assertEqual(_type("abc", ""), [["120", None], ["120", None]])

    def test_control_zero_and_a_value_in_range_are_kept_as_they_are(self) -> None:
        self.assertEqual(_type("0", "300"), [["0", 0], ["300", 300]])


class TestTheRangeIsTheServers(unittest.TestCase):
    def test_both_bounds_match_the_server_constants(self) -> None:
        source = SETTINGS_MANAGER_JS.read_text(encoding="utf-8")
        low = re.search(r"const FEEDBACK_COUNTDOWN_MIN = (\d+);", source)
        high = re.search(r"const FEEDBACK_COUNTDOWN_MAX = (\d+);", source)
        assert low is not None and high is not None
        self.assertEqual(int(low.group(1)), AUTO_RESUBMIT_TIMEOUT_MIN)
        self.assertEqual(int(high.group(1)), AUTO_RESUBMIT_TIMEOUT_MAX)


if __name__ == "__main__":
    unittest.main()

"""网页设置倒计时输入框显示服务端保存的值。

``/api/update-feedback-config``：0 关闭倒计时，其它整数夹在 10–3600 秒。

以前网页客户端校验过宽，输入框显示值与保存值不一致。现在 ``_normalizeFeedbackCountdown``
与服务端一致；非正数视为 0（关闭）。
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

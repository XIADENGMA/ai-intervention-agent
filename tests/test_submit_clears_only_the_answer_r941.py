"""R941 回归护栏：网页手动提交成功后只清空答题的勾选，设置面板的开关不动。

背景：

- ``app.js`` 的 ``submitFeedback`` 成功后要清空表单：文字、图片、选项的勾选。取勾选用的是
  ``document.querySelectorAll('input[type="checkbox"]')``，整页的复选框都在里面，设置面板的开关
  （通知、网页通知、自动申请权限、声音、静音、移动端优化、振动、Bark）也是复选框。真实浏览器里：
  提交前开关是 ``11110110``，提交后全变成 ``00000000``；打开设置面板时显示全关，要等设置读回来
  ``updateUI`` 才改对；读取期间改了别的设置（``_refreshSettingsForOpen`` 返回 false）就一直错下去。
  保存的设置没变（每个开关在自己的 change 事件里保存），错的是看到的。

现在只取选项区（``#options-container``）里的复选框，和前面收集勾选时用的是同一个容器。
"""

from __future__ import annotations

import importlib.util
import json
import shutil
from collections.abc import Callable
from pathlib import Path

import pytest

REPO_ROOT = Path(__file__).resolve().parent.parent
APP_SUBMIT_HARNESS = REPO_ROOT / "tests" / "test_app_submit_feedback_stale_task_r452.py"


def _load_submit_harness() -> tuple[Callable[[str], str], Callable[[str], str]]:
    spec = importlib.util.spec_from_file_location(
        "app_submit_feedback_stale_task_harness_r941", APP_SUBMIT_HARNESS
    )
    assert spec is not None and spec.loader is not None
    module = importlib.util.module_from_spec(spec)
    spec.loader.exec_module(module)
    return module._submit_harness, module._run_node


PAGE = """
const textarea = makeTextarea('Done');
const submitButton = makeSubmitButton('Submit', false);
const optionA = makeCheckbox('option-0', true, 'A');
const optionB = makeCheckbox('option-1', false, 'B');
// the settings panel: notifications on, sound muted, Bark off
const notifications = makeCheckbox('notification-enabled', true, 'on');
const soundMute = makeCheckbox('sound-mute', true, 'on');
const bark = makeCheckbox('bark-notification-enabled', false, 'on');
currentCheckboxes = [optionA, optionB];
elements['feedback-text'] = textarea;
elements['submit-btn'] = submitButton;
elements['options-container'] = makeOptionsContainer(currentCheckboxes);
document.querySelectorAll = function querySelectorAll(selector) {
  if (selector === 'input[type="checkbox"]') return [optionA, optionB, notifications, soundMute, bark];
  return [];
};
fetchWithTimeout = async () => ({ ok: true, json: async () => ({ message: 'submitted' }) });
"""

REPORT = """
process.stdout.write(JSON.stringify({
  options: [optionA.checked, optionB.checked],
  settings: [notifications.checked, soundMute.checked, bark.checked],
}));
"""


@pytest.mark.skipif(shutil.which("node") is None, reason="node runtime unavailable")
def test_a_submit_clears_the_answer_and_leaves_the_settings_toggles() -> None:
    submit_harness, run_node = _load_submit_harness()
    script = submit_harness(
        PAGE + "window.activeTaskId = 'task-a';\nawait submitFeedback();\n" + REPORT
    )
    assert json.loads(run_node(script)) == {
        "options": [False, False],
        "settings": [True, True, False],
    }


@pytest.mark.skipif(shutil.which("node") is None, reason="node runtime unavailable")
def test_control_a_submit_for_a_task_that_left_the_screen_clears_nothing() -> None:
    submit_harness, run_node = _load_submit_harness()
    script = submit_harness(
        PAGE
        + """
        window.activeTaskId = 'task-a';
        const realFetch = fetchWithTimeout;
        fetchWithTimeout = async (...args) => { window.activeTaskId = 'task-b'; return realFetch(...args); };
        await submitFeedback();
        """
        + REPORT
    )
    assert json.loads(run_node(script)) == {
        "options": [True, False],
        "settings": [True, True, False],
    }

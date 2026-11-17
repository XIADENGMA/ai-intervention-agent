"""After a successful manual submit, clear only answer checkboxes in ``#options-container``, not settings toggles.

``submitFeedback`` used ``querySelectorAll('input[type="checkbox"]')``, which also reset settings
panel switches. Scoped clearing matches how options are collected for submit.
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

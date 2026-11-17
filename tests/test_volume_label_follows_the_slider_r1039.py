"""设置页音量标签在拖动滑块时实时更新，保存仍在松手时进行。

``#sound-volume`` 旁的百分比只在 ``change`` 时更新会滞后：拖动过程中数字不变。
``input`` 在拖动时持续触发，用来更新显示；持久化与服务端请求仍只在 ``change`` 里做。

Node 里跑 ``settings-manager.js`` 与页面加载的 ``settings-manager.min.js``，行为须一致。
"""

from __future__ import annotations

import json
import unittest
from pathlib import Path
from typing import Any

from tests.test_settings_manager_backend_sync_queue_r452 import (
    SETTINGS_MANAGER_JS,
    _node_available,
    _run_node,
    _settings_manager_harness,
)

REPO_ROOT = Path(__file__).resolve().parents[1]
STATIC_JS = REPO_ROOT / "src" / "ai_intervention_agent" / "static" / "js"
MINIFIED_JS = STATIC_JS / "settings-manager.min.js"

_PRELUDE = """
        const listeners = {};
        const slider = { id: 'sound-volume', value: '80' };
        const label = { textContent: '80%' };
        sandbox.document.addEventListener = (type, fn) => {
          (listeners[type] = listeners[type] || []).push(fn);
        };
        sandbox.document.getElementById = (id) => (id === 'sound-volume' ? slider : null);
        sandbox.document.querySelector = (selector) => (selector === '.volume-value' ? label : null);

        const manager = new exported.SettingsManager();
        manager.settings = { ...manager.defaultSettings };
        const initialVolume = manager.settings.soundVolume;
        manager.initEventListeners();

        const fire = (type, value) => {
          slider.value = String(value);
          for (const handler of listeners[type] || []) handler({ target: slider });
        };
        const state = () => ({
          label: label.textContent,
          stored: sandbox.__localStorageWrites.length,
          posted: sandbox.__fetchCalls.length,
          volume: manager.settings.soundVolume,
          initial: initialVolume,
        });
"""


def _run(case_js: str, *, minified: bool = False) -> Any:
    script = _settings_manager_harness(_PRELUDE + case_js)
    if minified:
        script = script.replace(str(SETTINGS_MANAGER_JS), str(MINIFIED_JS))
    return json.loads(_run_node(script))


@unittest.skipUnless(_node_available(), "node runtime unavailable")
class TestTheVolumeNumberFollowsTheSlider(unittest.TestCase):
    def _both(self, case_js: str) -> list[tuple[str, Any]]:
        return [
            ("source", _run(case_js)),
            ("minified", _run(case_js, minified=True)),
        ]

    def test_the_number_changes_while_the_slider_is_dragged(self) -> None:
        for name, out in self._both(
            "fire('input', 35); process.stdout.write(JSON.stringify(state()));"
        ):
            with self.subTest(file=name):
                self.assertEqual(out["label"], "35%")

    def test_a_drag_stores_and_sends_nothing_until_it_is_let_go(self) -> None:
        for name, out in self._both(
            "for (const v of [70, 60, 50, 40, 30]) fire('input', v);"
            " process.stdout.write(JSON.stringify(state()));"
        ):
            with self.subTest(file=name):
                self.assertEqual(out["label"], "30%")
                self.assertEqual((out["stored"], out["posted"]), (0, 0))
                self.assertEqual(out["volume"], out["initial"])

    def test_letting_go_stores_and_sends_the_final_value_once(self) -> None:
        for name, out in self._both(
            "for (const v of [70, 60, 50, 40, 30]) fire('input', v);"
            " fire('change', 30);"
            " process.stdout.write(JSON.stringify(state()));"
        ):
            with self.subTest(file=name):
                self.assertEqual(out["label"], "30%")
                self.assertEqual((out["stored"], out["posted"]), (1, 1))
                self.assertEqual(out["volume"], 30)

    def test_a_key_press_on_the_slider_still_works(self) -> None:
        # An arrow key fires ``input`` and then ``change``: one step, one save.
        for name, out in self._both(
            "fire('input', 81); fire('change', 81);"
            " process.stdout.write(JSON.stringify(state()));"
        ):
            with self.subTest(file=name):
                self.assertEqual(out["label"], "81%")
                self.assertEqual((out["stored"], out["posted"]), (1, 1))
                self.assertEqual(out["volume"], 81)

    def test_other_fields_do_not_touch_the_number(self) -> None:
        for name, out in self._both(
            "for (const handler of listeners.input || [])"
            " handler({ target: { id: 'bark-url', value: 'x' } });"
            " process.stdout.write(JSON.stringify(state()));"
        ):
            with self.subTest(file=name):
                self.assertEqual(out["label"], "80%")


if __name__ == "__main__":
    unittest.main()

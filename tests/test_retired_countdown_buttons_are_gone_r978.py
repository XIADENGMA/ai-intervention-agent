"""+60s and freeze countdown buttons are removed; extend/freeze APIs remain.

Web and VS Code must not ship button markup, styles, handlers, or i18n keys for those controls.
``POST .../extend`` and ``.../freeze`` stay for typing-driven extend and API callers.
"""

from __future__ import annotations

import json
import shutil
import textwrap
import unittest
from pathlib import Path

from tests.test_multi_task_refresh_state_r527 import _run_node
from tests.test_typing_extension_keeps_the_task_alive_r883 import _web_case

REPO_ROOT = Path(__file__).resolve().parents[1]
SRC = REPO_ROOT / "src" / "ai_intervention_agent"
WEB_UI_HTML = SRC / "templates" / "web_ui.html"
MAIN_CSS = SRC / "static" / "css" / "main.css"
MULTI_TASK_JS = SRC / "static" / "js" / "multi_task.js"
WEB_LOCALES = SRC / "static" / "locales"
TASK_ROUTES = SRC / "web_ui_routes" / "task.py"
VSCODE = REPO_ROOT / "packages" / "vscode"
LANGUAGES = ("en", "zh-CN", "zh-TW")

PAGE_NAMES = (
    "countdown-extend-btn",
    "countdown-freeze-btn",
    "extendCountdown",
    "freezeCountdown",
    "updateCountdownExtendButton",
    "updateFreezeCountdownButton",
    "handleExtendCountdownClick",
    "handleFreezeCountdownClick",
    "__aiiaExtendBtnBound",
    "__aiiaFreezeBtnBound",
    "activeTaskForControls",
)
PANEL_NAMES = (
    "countdownControls",
    "countdownExtendBtn",
    "countdownFreezeBtn",
    "countdown-ctrl-btn",
    "updateCountdownControls",
    "handleCountdownExtendClick",
    "handleCountdownFreezeClick",
    "findActiveTaskFromAllTasks",
    "ui.countdown.extend",
    "ui.countdown.freeze",
)


def _node_available() -> bool:
    return shutil.which("node") is not None


def _read(path: Path) -> str:
    return path.read_text(encoding="utf-8")


class TestThePage(unittest.TestCase):
    def test_the_template_the_stylesheet_and_the_script_have_no_button_code(
        self,
    ) -> None:
        for path in (WEB_UI_HTML, MAIN_CSS, MULTI_TASK_JS):
            source = _read(path)
            for name in PAGE_NAMES:
                with self.subTest(file=path.name, name=name):
                    self.assertNotIn(name, source)

    def test_the_locales_have_no_button_text(self) -> None:
        for language in LANGUAGES:
            page = json.loads(_read(WEB_LOCALES / f"{language}.json"))["page"]
            with self.subTest(language=language):
                self.assertNotIn("extendCountdown", page)
                self.assertNotIn("freezeCountdown", page)

    @unittest.skipUnless(_node_available(), "node runtime unavailable")
    def test_the_refresh_state_has_no_field_for_the_buttons(self) -> None:
        script = textwrap.dedent(
            f"""
            const fs = require('fs');
            const vm = require('vm');
            const source = fs.readFileSync({json.dumps(str(MULTI_TASK_JS))}, 'utf8');
            const context = {{
              console: {{ log() {{}}, warn() {{}}, error() {{}}, debug() {{}} }},
              setTimeout() {{ return 1; }}, clearTimeout() {{}},
              setInterval() {{ return 1; }}, clearInterval() {{}},
              URL, URLSearchParams, Math, Date,
              window: {{ location: {{ href: 'http://localhost/', search: '' }}, addEventListener() {{}} }},
              document: {{
                addEventListener() {{}}, getElementById() {{ return null; }},
                querySelectorAll() {{ return []; }}, hidden: false, readyState: 'complete',
              }},
              navigator: {{}},
            }};
            context.window.window = context.window;
            context.window.document = context.document;
            vm.createContext(context);
            vm.runInContext(source, context, {{ filename: 'multi_task.js' }});
            const state = context._buildTaskRefreshState(
              [{{ task_id: 'a', status: 'active' }}, {{ task_id: 'b', status: 'pending' }}], 'b');
            process.stdout.write(JSON.stringify({{ keys: Object.keys(state).sort() }}));
            """
        )
        self.assertEqual(
            _run_node(script)["keys"],
            [
                "completedTaskIds",
                "hasActiveTasks",
                "nextActiveTaskId",
                "serverActiveTask",
            ],
        )


class TestThePanel(unittest.TestCase):
    def test_the_template_the_script_and_the_stylesheet_have_no_control_code(
        self,
    ) -> None:
        for name in ("webview.ts", "webview-ui.js", "webview.css"):
            source = _read(VSCODE / name)
            for needle in PANEL_NAMES:
                with self.subTest(file=name, name=needle):
                    self.assertNotIn(needle, source)
        self.assertNotIn(".countdown-controls", _read(VSCODE / "webview.css"))

    def test_the_locales_and_the_key_list_have_no_control_text(self) -> None:
        for language in LANGUAGES:
            countdown = json.loads(_read(VSCODE / "locales" / f"{language}.json"))[
                "ui"
            ]["countdown"]
            with self.subTest(language=language):
                self.assertEqual(set(countdown), {"remaining"})
        keys = _read(VSCODE / "i18n-keys.d.ts")
        self.assertNotIn("ui.countdown.extend", keys)
        self.assertNotIn("ui.countdown.freeze", keys)
        self.assertIn('"ui.countdown.remaining"', keys)


class TestWhatStays(unittest.TestCase):
    def test_the_routes_are_still_there(self) -> None:
        routes = _read(TASK_ROUTES)
        self.assertIn('"/api/tasks/<task_id>/extend", methods=["POST"]', routes)
        self.assertIn('"/api/tasks/<task_id>/freeze", methods=["POST"]', routes)

    @unittest.skipUnless(_node_available(), "node runtime unavailable")
    def test_a_granted_typing_extension_is_written_back_on_the_page(self) -> None:
        out = _web_case(
            """
            setUp(0);
            startTick(10);
            maybeAutoExtendCountdownForTyping('t1', 10);
            await flush();
            const task = window.currentTasks[0];
            process.stdout.write(JSON.stringify({
              calls: fetchCalls.length,
              deadline: Math.round((window.taskDeadlines['t1'] - fake / 1000) * 1000) / 1000,
              remaining: taskCountdowns['t1'].remaining,
              timeout: taskCountdowns['t1'].timeout,
              taskTimeout: task.auto_resubmit_timeout,
              taskRemaining: task.remaining_time,
            }));
            """
        )
        self.assertEqual(
            out,
            {
                "calls": 1,
                "deadline": 75,
                "remaining": 75,
                "timeout": 300,
                "taskTimeout": 300,
                "taskRemaining": 75,
            },
        )


if __name__ == "__main__":
    unittest.main()

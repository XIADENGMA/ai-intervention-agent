"""R978 回归护栏：+60s 和冻结按钮的代码已经删掉，服务端接口和输入即延长还在。

背景：R699 / R700 按用户决策让网页和 VS Code 面板上的 +60s、冻结按钮从界面上消失，做法只是
CSS ``display: none``：标记、脚本、样式和文案都还在，每次刷新任务列表仍在计算按钮的状态。
用户选定（决定 2）把它们删掉；``POST /api/tasks/<id>/extend`` 和 ``/freeze`` 留给输入即延长
（``reason: "typing"``，两端发出的请求由 R883 锁定）和 API 调用方。

锁定：
- 网页：模板里没有这两个按钮，``main.css`` 没有它们的规则，``multi_task.js`` 不再定义或调用它们的
  函数、不再引用它们的 id 和文案，刷新状态（``_buildTaskRefreshState``，在 Node 里运行）只剩 4 个
  字段，三种语言文件没有 ``page.extendCountdown`` / ``page.freezeCountdown``；
- 面板：模板（``webview.ts``）没有 ``#countdownControls``，``webview-ui.js`` 不再定义或调用那些函数，
  ``webview.css`` 没有它们的规则，三种语言文件和 ``i18n-keys.d.ts`` 没有 ``ui.countdown.extend*`` /
  ``freeze*``；
- 还在的：两个路由；网页上一次获准的输入延长仍把新的截止时间、倒计时和任务的超时写回（在 Node 里
  运行真实的 ``multi_task.js``；对照，旧代码同样通过）。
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

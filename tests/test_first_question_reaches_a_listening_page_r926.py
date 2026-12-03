"""首个 ``interactive_feedback`` 触发的任务在 Web 与 VS Code 面板都要被通知到。

Web UI 随 MCP 在第一次提问时启动，离线页、后台标签与慢重连曾让第一份列表被当作
已读基线。契约：后台仍建 SSE / 探测；离线恢复写 ``aiia:offline-recovered-at`` 后
第一份未完成任务可通知；面板在首次读列表曾失败时同样通知；从未连上时 SSE 退避
5 s，曾连上再断仍为 30 s。

After the cutover the Python product and the page scripts are gone. This file keeps the tests that read files that stay: the page template, the stylesheets, the locales, the guides and the VS Code panel.
"""

from __future__ import annotations

import json
import re
import textwrap
import unittest
from pathlib import Path

from tests.test_multi_task_poll_controller_lifecycle_r452 import _run_node

REPO_ROOT = Path(__file__).resolve().parents[1]
OFFLINE_HTML = (
    REPO_ROOT / "src" / "ai_intervention_agent" / "templates" / "offline.html"
)
WEBVIEW_UI_JS = REPO_ROOT / "packages" / "vscode" / "webview-ui.js"


# --------------------------------------------------------------------------------------
# D. The VS Code panel announces the first list after the server could not be reached


def _extract(source: str, marker: str) -> str:
    start = source.index(marker)
    depth = 0
    for index in range(source.index("{", start), len(source)):
        if source[index] == "{":
            depth += 1
        elif source[index] == "}":
            depth -= 1
            if depth == 0:
                return source[start : index + 1]
    raise AssertionError(f"could not extract {marker}")


PANEL_PRELUDE = """
let allTasks = [];
let lastTaskIds = new Set();
let hasInitializedTaskIdTracking = false;
let serverUnreachableBeforeTracking = false;
let activeTaskId = null;
let lastTasksHash = '';
let currentConfig = null;
const notified = [];
function notifyNewTasks(data) { notified.push(data.map((item) => item.id)); }
function getTaskIdString(task) { return task && task.task_id ? String(task.task_id) : ''; }
function reconcileActiveTaskId() { return false; }
function hideTabs() {}
function clearAllTabCountdowns() {}
function pruneTaskLocalState() { return false; }
function schedulePersistUiState() {}
function log() {}
function updateServerStatus() {}
function showNoContent() {}
const document = { getElementById() { return null; } };
const task = (id, status) => ({ task_id: id, status: status || 'pending', prompt: id });
const render = (tasks) => { allTasks = tasks; renderTaskTabs(); };
"""


def _panel(case_js: str) -> list:
    source = WEBVIEW_UI_JS.read_text(encoding="utf-8")
    parts = "\n".join(
        _extract(source, marker)
        for marker in (
            "function buildTaskTabsRenderState(",
            "function renderTaskTabs()",
            "function handleTasksPollFailure()",
        )
    )
    script = (
        PANEL_PRELUDE
        + parts
        + "\n"
        + textwrap.dedent(case_js)
        + "\nprocess.stdout.write(JSON.stringify(notified));"
    )
    return json.loads(_run_node(script))


# --------------------------------------------------------------------------------------
# E. The sources agree


class TestTheSourcesAgree(unittest.TestCase):
    def test_the_offline_page_probes_every_five_seconds_and_marks_before_reloading(
        self,
    ) -> None:
        html = OFFLINE_HTML.read_text(encoding="utf-8")
        self.assertRegex(html, r"BACKOFF_MAX_MS\s*=\s*5000")
        success = html[html.index("if (ok) {") : html.index("scheduleReload(600)")]
        self.assertIn("markRecovered()", success)

    def test_installed_service_workers_fetch_the_new_offline_page(self) -> None:
        # worker 仅在脚本变更时重装；旧 v2 缓存的 offline 页不含 hidden 探测
        static = REPO_ROOT / "src" / "ai_intervention_agent" / "static" / "js"
        for name in (
            "notification-service-worker.js",
            "notification-service-worker.min.js",
        ):
            text = (static / name).read_text(encoding="utf-8")
            match = re.search(r"OFFLINE_CACHE_NAME\s*=\s*'aiia-offline-v(\d+)'", text)
            self.assertIsNotNone(match, name)
            assert match is not None
            self.assertGreaterEqual(int(match.group(1)), 3, name)

    def test_the_architecture_guides_describe_it(self) -> None:
        en = (REPO_ROOT / "docs" / "architecture.md").read_text(encoding="utf-8")
        zh = (REPO_ROOT / "docs" / "architecture.zh-CN.md").read_text(encoding="utf-8")
        self.assertIn("up to 5s while the server<br/>cannot be reached", en)
        self.assertIn("连不上服务时最长 5s", zh)
        self.assertIn("**The first question.**", en)
        self.assertIn("**第一个提问。**", zh)
        self.assertIn("sessionStorage", en)
        self.assertIn("sessionStorage", zh)


if __name__ == "__main__":
    unittest.main()

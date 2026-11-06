"""R926 回归护栏：Web UI 被第一个问题拉起来时，网页和插件面板要及时通知这个问题。

背景：

MCP 服务在第一次调用 ``interactive_feedback`` 时才启动 Web UI 子进程，它随 MCP 服务一起退出；
所以每个会话的第一个问题，总是在网页和插件面板还连不上服务的时候到来。四处让它被漏掉：

1. 网页：服务不在时浏览器显示离线页（``offline.html``），服务回来后离线页重新加载页面；
   重新加载后的第一份任务列表被当成「用户已经看过的」，里面的任务一律不通知，而第一个问题
   就在这份列表里。
2. 网页在后台标签页时：SSE 断开后重连的定时器发现 ``document.hidden`` 就放弃，轮询也停了；
   页面在后台加载时 ``startTasksPolling`` 直接返回，连 SSE 都不建，可见性监听也没装；离线页在
   后台完全不探测服务。后台标签页在用户切回去之前收不到任何新任务，和 1f1eadcc「后台保持
   SSE 以便弹系统通知」的设计相矛盾。
3. 插件面板：第一次成功拿到的列表同样被当成基线，面板启动后一直连不上服务时，第一个问题
   被吞掉。
4. 重连太慢：SSE 重连退避到 30 s，离线页探测退避到 60 s。

契约：

- 网页的 SSE 重连在后台照常进行；定时器在 ``onerror`` 事件里设置，Chrome 只做 1 s 对齐，
  不会按嵌套定时器限到每分钟一次。
- 页面在后台加载时也建立 SSE（不重复建立），并装好可见性监听；轮询等页面回到前台再开始。
  从往返缓存恢复到后台、网络恢复时同样只重新打开 SSE。在后台加入标签页组的跟随者，
  还没读过列表时读一次（leader 的流只带之后发生的事）。
- 离线页在后台照常探测，间隔固定 5 s；探测成功时先写 ``sessionStorage`` 标记
  ``aiia:offline-recovered-at``，再重新加载。用户点「重试」不写标记。
- 网页读到新鲜（60 s 内）的标记时，第一份列表里没完成的任务按新任务通知；标记读一次就删，
  过期、来自未来或存储不可用都不通知；没有标记时第一份列表照旧不通知。这次通知先等
  app.js 应用完用户的通知设置，最多等 3 s。
- 面板在第一次读到列表之前有过一次失败（连不上服务），第一份列表里没完成的任务按新任务
  通知；没有失败过时照旧当作基线；之后的列表照常比对；面板隐藏时忘掉这次失败（隐藏期间
  由扩展宿主通知）。面板从没读到过通知设置时，先读一次再决定怎么通知（关掉的横幅不会弹）。
- SSE 重连的最长间隔：一次都没连上的尝试（服务连不上）是 5 s；连上过又断开的流（R821）
  仍是 30 s。「断开」状态在退避达到 5 s 时出现。
"""

from __future__ import annotations

import json
import re
import subprocess
import textwrap
import unittest
from pathlib import Path

from tests.test_new_task_notification_summary_r831 import _flow
from tests.test_offline_reconnect_lifecycle_r452 import (
    _node_available,
    _offline_harness,
    _run_node,
)
from tests.test_sse_reconnect_backoff_r821 import PRELUDE

REPO_ROOT = Path(__file__).resolve().parents[1]
MULTI_TASK_JS = (
    REPO_ROOT / "src" / "ai_intervention_agent" / "static" / "js" / "multi_task.js"
)
OFFLINE_HTML = (
    REPO_ROOT / "src" / "ai_intervention_agent" / "templates" / "offline.html"
)
WEBVIEW_UI_JS = REPO_ROOT / "packages" / "vscode" / "webview-ui.js"

MARK = "aiia:offline-recovered-at"


# --------------------------------------------------------------------------------------
# A. The page keeps listening while hidden


HIDDEN_PAGE = r"""
const code = fs.readFileSync(__SOURCE__, 'utf8');

function makePage(hidden, withChannel, failingFetch) {
  sources.length = 0;
  timers.length = 0;
  const listeners = {};
  const windowListeners = {};
  let fetches = 0;
  const sandbox = Object.assign({}, common);
  // the page logs to the console; stdout carries only the result
  sandbox.console = { log() {}, debug() {}, info() {}, warn() {}, error() {} };
  sandbox.window = sandbox;
  sandbox.navigator = {};
  sandbox.addEventListener = function (type, fn) {
    (windowListeners[type] = windowListeners[type] || []).push(fn);
  };
  sandbox.fetch = async () => {
    fetches += 1;
    if (failingFetch) return { ok: false, status: 503, json: async () => ({}) };
    return { ok: true, status: 200, json: async () => ({ success: true, tasks: [], stats: {} }) };
  };
  if (withChannel) {
    sandbox.BroadcastChannel = function BroadcastChannel() {
      this.postMessage = function () {};
      this.close = function () {};
    };
  }
  sandbox.document = {
    hidden,
    addEventListener(type, fn) { (listeners[type] = listeners[type] || []).push(fn); },
    getElementById() { return null; },
    querySelector() { return null; },
    querySelectorAll() { return []; },
    body: { contains() { return true; } },
    documentElement: { setAttribute() {} },
  };
  vm.createContext(sandbox);
  vm.runInContext(code, sandbox);
  return { sandbox, listeners, windowListeners, fetches: () => fetches };
}

const settle = async () => { for (let i = 0; i < 20; i += 1) await Promise.resolve(); };

(async () => {
const out = {};
{
  // a hidden page that joins a tab group before it has read any list reads it once
  const page = makePage(true, true);
  page.sandbox._connectSSE();
  const leader = { data: { kind: 'leader', leaderId: 'tab-0', clientId: 'tab-0' } };
  page.sandbox._onSseSharedMessage(leader);
  await settle();
  out.followerFetchesAfterJoining = page.fetches();
  page.sandbox._onSseSharedMessage(leader);
  await settle();
  out.followerFetchesAfterHeartbeat = page.fetches();
}
{
  // a failed read is not retried on every heartbeat of the same leader (R837)
  const page = makePage(true, true, true);
  page.sandbox._connectSSE();
  const leader = { data: { kind: 'leader', leaderId: 'tab-0', clientId: 'tab-0' } };
  for (let i = 0; i < 3; i += 1) {
    page.sandbox._onSseSharedMessage(leader);
    await settle();
  }
  out.followerFetchesAfterFailedRead = page.fetches();
}
{
  // a page restored hidden from the back/forward cache listens again
  const page = makePage(true, false);
  page.sandbox.startTasksPolling();
  page.sandbox._disconnectSSE();
  const before = sources.length;
  for (const fn of page.windowListeners.pageshow || []) fn({ persisted: true });
  out.pageshowReopened = sources.length - before;
}
{
  // a hidden page whose stream drops reconnects when the back-off is over
  const { sandbox } = makePage(true);
  sandbox._connectSSE();
  newest().onerror();
  const timer = timers[sandbox._sseReconnectTimer - 1];
  out.reconnectDelay = timer.delay;
  timer.fn();
  out.sourcesAfterReconnect = sources.length;
  out.reconnectReplacedTheOldSource = sources[0].closed === true || sources.length === 2;
}
{
  // a page that starts hidden listens, schedules no poll, and starts polling once shown
  const { sandbox, listeners } = makePage(true);
  sandbox.startTasksPolling();
  sandbox.startTasksPolling();
  out.hiddenBootSources = sources.length;
  out.hiddenBootPollTimer = sandbox.tasksPollingTimer;
  out.hiddenBootVisibilityListeners = (listeners.visibilitychange || []).length;
  sandbox.document.hidden = false;
  listeners.visibilitychange[0]();
  out.shownPollTimer = sandbox.tasksPollingTimer !== null;
}
{
  // a page that starts in front is unchanged: a stream and a poll
  const { sandbox } = makePage(false);
  sandbox.startTasksPolling();
  out.frontBootSources = sources.length;
  out.frontBootPollTimer = sandbox.tasksPollingTimer !== null;
}
process.stdout.write(JSON.stringify(out));
})().catch((err) => { console.error(err && err.stack ? err.stack : err); process.exit(1); });
"""


def _hidden_page_results() -> dict:
    script = PRELUDE + HIDDEN_PAGE.replace("__SOURCE__", json.dumps(str(MULTI_TASK_JS)))
    completed = subprocess.run(
        ["node", "-e", script], capture_output=True, check=False, text=True, timeout=60
    )
    assert completed.returncode == 0, (completed.stdout, completed.stderr)
    return json.loads(completed.stdout)


@unittest.skipUnless(_node_available(), "node runtime unavailable")
class TestTheHiddenPageListens(unittest.TestCase):
    @classmethod
    def setUpClass(cls) -> None:
        cls.result = _hidden_page_results()

    def test_a_hidden_page_reconnects_its_stream(self) -> None:
        self.assertEqual(self.result["reconnectDelay"], 1000)
        self.assertEqual(self.result["sourcesAfterReconnect"], 2)

    def test_a_page_that_starts_hidden_opens_one_stream_and_no_poll(self) -> None:
        self.assertEqual(self.result["hiddenBootSources"], 1)
        self.assertIsNone(self.result["hiddenBootPollTimer"])

    def test_a_page_that_starts_hidden_still_learns_when_it_is_shown(self) -> None:
        self.assertEqual(self.result["hiddenBootVisibilityListeners"], 1)
        self.assertTrue(self.result["shownPollTimer"])

    def test_a_page_that_starts_in_front_is_unchanged(self) -> None:
        self.assertEqual(self.result["frontBootSources"], 1)
        self.assertTrue(self.result["frontBootPollTimer"])

    def test_a_hidden_follower_reads_the_list_once_when_it_joins(self) -> None:
        self.assertEqual(self.result["followerFetchesAfterJoining"], 1)
        self.assertEqual(self.result["followerFetchesAfterHeartbeat"], 1)

    def test_a_failed_read_is_not_repeated_on_every_heartbeat(self) -> None:
        self.assertEqual(self.result["followerFetchesAfterFailedRead"], 1)

    def test_a_page_restored_hidden_from_the_cache_listens_again(self) -> None:
        self.assertEqual(self.result["pageshowReopened"], 1)


# --------------------------------------------------------------------------------------
# B. The first list of a page the offline page reloaded is announced


STORAGE = """
const store = {};
let storageBroken = false;
globalThis.sessionStorage = {
  getItem(key) { if (storageBroken) throw new Error('denied'); return key in store ? store[key] : null; },
  setItem(key, value) { if (storageBroken) throw new Error('denied'); store[key] = String(value); },
  removeItem(key) { if (storageBroken) throw new Error('denied'); delete store[key]; },
};
const FRESH_PAGE = "document.hidden = true; activeTaskId = null; hasLoadedTaskSnapshot = false; currentTasks = [];";
"""


def _first_list(case_js: str) -> dict:
    return _flow(STORAGE + "eval(FRESH_PAGE);\n" + textwrap.dedent(case_js))


def _counts(result: dict) -> list:
    return [(event["count"], event["summary"]) for event in result["events"]]


@unittest.skipUnless(_node_available(), "node runtime unavailable")
class TestTheFirstListAfterRecovery(unittest.TestCase):
    def test_a_fresh_mark_announces_the_open_task(self) -> None:
        result = _first_list(
            f"""
            store['{MARK}'] = String(Date.now() - 2000);
            updateTasksList([task('a', 'first words')]);
            flush();
            out({{ markLeft: '{MARK}' in store }});
            """
        )
        self.assertEqual(_counts(result), [(1, "first words")])
        self.assertFalse(result["markLeft"])

    def test_completed_tasks_of_the_first_list_are_not_announced(self) -> None:
        result = _first_list(
            f"""
            store['{MARK}'] = String(Date.now() - 2000);
            updateTasksList([
              task('done', 'answered', {{ status: 'completed' }}),
              task('open', 'still waiting'),
            ]);
            flush();
            out();
            """
        )
        self.assertEqual(_counts(result), [(1, "still waiting")])

    def test_a_first_list_of_completed_tasks_only_is_silent(self) -> None:
        result = _first_list(
            f"""
            store['{MARK}'] = String(Date.now() - 2000);
            updateTasksList([task('done', 'answered', {{ status: 'completed' }})]);
            flush();
            out();
            """
        )
        self.assertEqual(result["events"], [])

    def test_without_a_mark_the_first_list_stays_silent(self) -> None:
        result = _first_list(
            """
            updateTasksList([task('a', 'first words')]);
            flush();
            out();
            """
        )
        self.assertEqual(result["events"], [])

    def test_a_stale_mark_is_dropped_and_announces_nothing(self) -> None:
        result = _first_list(
            f"""
            store['{MARK}'] = String(Date.now() - 61000);
            updateTasksList([task('a', 'first words')]);
            flush();
            out({{ markLeft: '{MARK}' in store }});
            """
        )
        self.assertEqual(result["events"], [])
        self.assertFalse(result["markLeft"])

    def test_a_mark_from_the_future_or_not_a_number_announces_nothing(self) -> None:
        for value in ("String(Date.now() + 5000)", "'garbage'"):
            result = _first_list(
                f"""
                store['{MARK}'] = {value};
                updateTasksList([task('a', 'first words')]);
                flush();
                out();
                """
            )
            self.assertEqual(result["events"], [], value)

    def test_the_mark_is_read_once(self) -> None:
        result = _first_list(
            f"""
            store['{MARK}'] = String(Date.now() - 2000);
            updateTasksList([task('a', 'first words')]);
            flush();
            store['{MARK}'] = String(Date.now());
            updateTasksList([task('a', 'first words'), task('b', 'second question')]);
            flush();
            out({{ markLeft: '{MARK}' in store }});
            """
        )
        # the second list is compared with the first as usual; the new mark is not read
        self.assertEqual(_counts(result), [(1, "first words"), (1, "second question")])
        self.assertTrue(result["markLeft"])

    def test_the_announcement_waits_for_the_notification_settings(self) -> None:
        result = _first_list(
            f"""
            let applySettings;
            window.__aiiaNotificationSettingsApplied = new Promise((resolve) => {{
              applySettings = resolve;
            }});
            store['{MARK}'] = String(Date.now() - 2000);
            updateTasksList([task('a', 'first words')]);
            for (let i = 0; i < 10; i += 1) await Promise.resolve();
            const beforeSettings = events.length;
            applySettings();
            for (let i = 0; i < 10; i += 1) await Promise.resolve();
            out({{ beforeSettings }});
            """
        )
        self.assertEqual(result["beforeSettings"], 0)
        self.assertEqual(_counts(result), [(1, "first words")])

    def test_settings_that_never_arrive_hold_the_announcement_three_seconds_at_most(
        self,
    ) -> None:
        result = _first_list(
            f"""
            window.__aiiaNotificationSettingsApplied = new Promise(() => {{}});
            store['{MARK}'] = String(Date.now() - 2000);
            updateTasksList([task('a', 'first words')]);
            for (let i = 0; i < 10; i += 1) await Promise.resolve();
            const beforeTimer = events.length;
            const timer = __timeouts.find((t) => !t.cleared && t.delay === 3000);
            timer.cleared = true;
            timer.fn();
            out({{ beforeTimer }});
            """
        )
        self.assertEqual(result["beforeTimer"], 0)
        self.assertEqual(_counts(result), [(1, "first words")])

    def test_storage_that_throws_announces_nothing_and_breaks_nothing(self) -> None:
        result = _first_list(
            """
            storageBroken = true;
            updateTasksList([task('a', 'first words')]);
            flush();
            updateTasksList([task('a', 'first words'), task('b', 'second question')]);
            flush();
            out();
            """
        )
        self.assertEqual(_counts(result), [(1, "second question")])


# --------------------------------------------------------------------------------------
# C. The offline page probes in the background and marks the recovery


def _offline(case_js: str) -> dict:
    prologue = """
    const store = {};
    let storageBroken = false;
    sandbox.sessionStorage = {
      getItem(key) { return key in store ? store[key] : null; },
      setItem(key, value) { if (storageBroken) throw new Error('denied'); store[key] = String(value); },
      removeItem(key) { delete store[key]; },
    };
    const hide = () => {
      sandbox.__document.hidden = true;
      sandbox.__document.visibilityState = 'hidden';
      sandbox.__documentListeners.visibilitychange[0]();
    };
    """
    return json.loads(_run_node(_offline_harness(prologue + case_js)))


@unittest.skipUnless(_node_available(), "node runtime unavailable")
class TestTheOfflinePage(unittest.TestCase):
    def test_a_hidden_probe_that_succeeds_marks_the_recovery_then_reloads(self) -> None:
        result = _offline(
            f"""
            hide();
            sandbox.__state.fetchMode = 'success';
            const before = Date.now();
            sandbox.__fireNextTimerByDelay(5000);
            await sandbox.__flushMicrotasks();
            const mark = Number(store['{MARK}']);
            const reloadsBeforeTimer = sandbox.__state.reloads;
            sandbox.__fireNextTimerByDelay(600);
            process.stdout.write(JSON.stringify({{
              fetchCalls: sandbox.__state.fetchCalls,
              markIsNow: mark >= before && mark <= Date.now(),
              reloadsBeforeTimer,
              reloads: sandbox.__state.reloads,
            }}));
            """
        )
        self.assertEqual(
            result,
            {"fetchCalls": 1, "markIsNow": True, "reloadsBeforeTimer": 0, "reloads": 1},
        )

    def test_failed_probes_keep_a_five_second_pace(self) -> None:
        result = _offline(
            """
            hide();
            const delays = [];
            for (let i = 0; i < 5; i += 1) {
              const timer = sandbox.__activeTimers()[0];
              delays.push(timer.delay);
              sandbox.__fireTimer(timer.id);
              await sandbox.__flushMicrotasks();
            }
            process.stdout.write(JSON.stringify({ delays, fetchCalls: sandbox.__state.fetchCalls }));
            """
        )
        self.assertEqual(result, {"delays": [5000] * 5, "fetchCalls": 5})

    def test_the_retry_button_reloads_without_a_mark(self) -> None:
        result = _offline(
            f"""
            sandbox.__buttonListeners.click[0]();
            process.stdout.write(JSON.stringify({{
              reloads: sandbox.__state.reloads,
              marked: '{MARK}' in store,
            }}));
            """
        )
        self.assertEqual(result, {"reloads": 1, "marked": False})

    def test_storage_that_throws_still_reloads(self) -> None:
        result = _offline(
            """
            storageBroken = true;
            sandbox.__state.fetchMode = 'success';
            sandbox.__fireNextTimerByDelay(5000);
            await sandbox.__flushMicrotasks();
            sandbox.__fireNextTimerByDelay(600);
            process.stdout.write(JSON.stringify({ reloads: sandbox.__state.reloads }));
            """
        )
        self.assertEqual(result, {"reloads": 1})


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


@unittest.skipUnless(_node_available(), "node runtime unavailable")
class TestThePanelsFirstList(unittest.TestCase):
    def test_after_a_failed_poll_the_open_tasks_of_the_first_list_are_announced(
        self,
    ) -> None:
        self.assertEqual(
            _panel(
                "handleTasksPollFailure();\nrender([task('a'), task('b', 'completed')]);"
            ),
            [["a"]],
        )

    def test_without_a_failed_poll_the_first_list_is_the_baseline(self) -> None:
        self.assertEqual(_panel("render([task('a')]);"), [])

    def test_later_lists_are_compared_as_usual(self) -> None:
        self.assertEqual(
            _panel(
                "handleTasksPollFailure();\n"
                "render([task('a')]);\n"
                "render([task('a'), task('c')]);"
            ),
            [["a"], ["c"]],
        )

    def test_a_failure_after_the_first_list_does_not_announce_known_tasks(
        self,
    ) -> None:
        self.assertEqual(
            _panel(
                "render([task('a')]);\n"
                "handleTasksPollFailure();\n"
                "render([task('a')]);\n"
                "render([task('a'), task('d')]);"
            ),
            [["d"]],
        )

    def test_a_first_list_of_completed_tasks_only_is_silent(self) -> None:
        self.assertEqual(
            _panel("handleTasksPollFailure();\nrender([task('x', 'completed')]);"),
            [],
        )


@unittest.skipUnless(_node_available(), "node runtime unavailable")
class TestThePanelWhileHidden(unittest.TestCase):
    def test_hiding_the_panel_forgets_the_failed_poll(self) -> None:
        # While the panel is hidden the extension host announces new tasks; the panel's first
        # list after it is shown again must not announce them a second time.
        source = WEBVIEW_UI_JS.read_text(encoding="utf-8")
        handler = _extract(source, "function installPollingVisibilityHandler()")
        script = (
            """
            let pollingVisibilityHandlerInstalled = false;
            let serverUnreachableBeforeTracking = true;
            const listeners = {};
            const document = { hidden: false, addEventListener(type, fn) { listeners[type] = fn; } };
            const calls = [];
            function stopPolling() { calls.push('stop'); }
            function startPolling() { calls.push('start'); }
            """
            + handler
            + """
            installPollingVisibilityHandler();
            document.hidden = true;
            listeners.visibilitychange();
            const afterHide = serverUnreachableBeforeTracking;
            serverUnreachableBeforeTracking = true;
            document.hidden = false;
            listeners.visibilitychange();
            process.stdout.write(JSON.stringify({
              afterHide, afterShow: serverUnreachableBeforeTracking, calls,
            }));
            """
        )
        self.assertEqual(
            json.loads(_run_node(script)),
            {"afterHide": False, "afterShow": True, "calls": ["stop", "start"]},
        )


NOTIFY_CORE_JS = REPO_ROOT / "packages" / "vscode" / "webview-notify-core.js"


def _notify_core(case_js: str) -> dict:
    prologue = textwrap.dedent(
        """
        const fs = require('fs');
        const vm = require('vm');
        const posted = [];
        let fetches = 0;
        let respond = null;
        globalThis.__AIIA_VSCODE_API = { postMessage(message) { posted.push(message); } };
        globalThis.document = {
          getElementById(id) {
            if (id !== 'aiia-config') return null;
            return { getAttribute(name) { return name === 'data-server-url' ? 'http://127.0.0.1:1' : null; } };
          },
        };
        globalThis.fetch = async () => { fetches += 1; return respond(); };
        vm.runInThisContext(fs.readFileSync(__SOURCE__, 'utf8'));
        const core = globalThis.AIIAWebviewNotifyCore;
        const notified = () => posted.filter((m) => m.type === 'notify').map((m) => m.event.types);
        const settings = (config) => () => ({
          ok: true, status: 200, json: async () => ({ status: 'success', config }),
        });
        (async () => {
        """
    ).replace("__SOURCE__", json.dumps(str(NOTIFY_CORE_JS)))
    script = (
        prologue
        + textwrap.dedent(case_js)
        + "\nprocess.stdout.write(JSON.stringify({ notified: notified(), fetches }));"
        + "\n})().catch((e) => { console.error(e && e.stack ? e.stack : e); process.exit(1); });"
    )
    return json.loads(_run_node(script))


@unittest.skipUnless(_node_available(), "node runtime unavailable")
class TestThePanelNotifiesByTheUsersSettings(unittest.TestCase):
    """The panel's first read of the settings fails while the server is down (R926's case)."""

    def test_settings_never_read_are_read_before_announcing(self) -> None:
        result = _notify_core(
            """
            respond = settings({ enabled: false });
            await core.showNewTaskNotification([{ id: 't-1', prompt: 'first question' }]);
            """
        )
        self.assertEqual(result, {"notified": [], "fetches": 1})

    def test_a_banner_turned_off_stays_off(self) -> None:
        result = _notify_core(
            """
            respond = settings({ enabled: true, macos_native_enabled: false });
            await core.showNewTaskNotification([{ id: 't-1', prompt: 'first question' }]);
            """
        )
        self.assertEqual(result, {"notified": [["vscode"]], "fetches": 1})

    def test_settings_that_cannot_be_read_fall_back_to_the_defaults(self) -> None:
        result = _notify_core(
            """
            respond = () => { throw new TypeError('fetch failed'); };
            await core.showNewTaskNotification([{ id: 't-1', prompt: 'first question' }]);
            """
        )
        self.assertEqual(
            result, {"notified": [["vscode", "macos_native"]], "fetches": 1}
        )

    def test_settings_already_read_do_not_wait_for_the_refresh(self) -> None:
        result = _notify_core(
            """
            core.setCachedNotificationSettings({ enabled: true, macosNativeEnabled: false });
            respond = settings({ enabled: false });
            await core.showNewTaskNotification([{ id: 't-1', prompt: 'first question' }]);
            """
        )
        self.assertEqual(result, {"notified": [["vscode"]], "fetches": 1})


# --------------------------------------------------------------------------------------
# E. The sources agree


class TestTheSourcesAgree(unittest.TestCase):
    def test_page_and_panel_retry_an_unreachable_server_within_five_seconds(
        self,
    ) -> None:
        page = MULTI_TASK_JS.read_text(encoding="utf-8")
        panel = WEBVIEW_UI_JS.read_text(encoding="utf-8")
        for name, source in (("page", page), ("panel", panel)):
            self.assertRegex(source, r"SSE_RECONNECT_MAX_MS\s*=\s*5000", name)
            self.assertRegex(
                source, r"SSE_RECONNECT_MAX_AFTER_DROP_MS\s*=\s*30000", name
            )
            self.assertRegex(
                source,
                r"streamOpened\s*\?\s*SSE_RECONNECT_MAX_AFTER_DROP_MS\s*:\s*SSE_RECONNECT_MAX_MS",
                name,
            )
            self.assertNotIn("Math.min(30000, _sseReconnectDelay", source, name)
        self.assertIn("SSE_STATUS_DISCONNECTED_DELAY_MS = SSE_RECONNECT_MAX_MS", page)

    def test_the_offline_page_probes_every_five_seconds_and_marks_before_reloading(
        self,
    ) -> None:
        html = OFFLINE_HTML.read_text(encoding="utf-8")
        self.assertRegex(html, r"BACKOFF_MAX_MS\s*=\s*5000")
        success = html[html.index("if (ok) {") : html.index("scheduleReload(600)")]
        self.assertIn("markRecovered()", success)

    def test_the_page_and_the_offline_page_use_the_same_mark(self) -> None:
        page = MULTI_TASK_JS.read_text(encoding="utf-8")
        html = OFFLINE_HTML.read_text(encoding="utf-8")
        self.assertIn(f'OFFLINE_RECOVERY_MARK_KEY = "{MARK}"', page)
        self.assertIn(f'"{MARK}"', html)

    def test_installed_service_workers_fetch_the_new_offline_page(self) -> None:
        # An installed worker re-installs, and only then caches offline.html again, when its
        # script changes; v2 holds the offline page from before R926 (no probing while hidden).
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
        self.assertIn("**第一个问题。**", zh)
        self.assertIn("sessionStorage", en)
        self.assertIn("sessionStorage", zh)

    def test_the_hidden_reconnect_guard_is_gone(self) -> None:
        page = MULTI_TASK_JS.read_text(encoding="utf-8")
        start = page.index("_sseReconnectTimer = setTimeout(function () {")
        callback = page[start : page.index("}, _sseReconnectDelay);", start)]
        self.assertIsNone(re.search(r"document\.hidden", callback))


if __name__ == "__main__":
    unittest.main()

"""R22.3 · Web 前端 ``initMultiTaskSupport`` 冷启关键路径并行化的不变量与运行时验证。

背景
----
``static/js/multi_task.js::initMultiTaskSupport`` 是 Web UI 启动后任务面板
的初始化入口（被 ``app.js::initializeApp`` 在 ``loadConfig().then(...)``
内异步调用），R22.3 之前的代码形如：

    await fetchFeedbackPromptsFresh()  // GET /api/get-feedback-prompts
    await refreshTasksList()           // GET /api/tasks

这两个 endpoint 互相独立——前者只回写 ``window.feedbackPrompts`` 与设置面板
``config-file-path`` 输入框，后者只回写任务列表 UI——但被串行 ``await``
等于把两次独立的网络往返叠加成 ``2× RTT``。在典型 LAN/loopback 链路 RTT
单次 ~5-15 ms 的场景，这是 ~10-30 ms 的纯阻塞延迟，落在用户感知最敏感的
"页面已加载但任务区还在转圈"窗口里。

R22.3 修复：把两个 await 合并成 ``await Promise.all([..., ...])``，让两个
fetch 在同一个事件循环 tick 内并行下发，关键路径压到 ``max(RTT_a, RTT_b)``。

本测试覆盖三个层面：

1.  **源码不变量**：``initMultiTaskSupport`` 函数体里包含 ``Promise.all([...])``
    且其中显式引用了 ``fetchFeedbackPromptsFresh`` / ``refreshTasksList``，
    禁止再次出现旧的 ``await fetchFeedbackPromptsFresh(); await refreshTasksList();``
    串行写法。
2.  **文档契约**：函数体附近的注释 / docstring 提到 ``R22.3`` 与 ``Promise.all``
    设计要点，便于 ``git grep R22.3`` 定位上下文。
3.  **运行时行为**（仅当本机有 ``node``）：在 Node sandbox 里把两个目标函数
    替换成可控的 stub，确认 ``initMultiTaskSupport`` 真的并发触发它们而不是
    顺序触发。
"""

from __future__ import annotations

import json
import os
import re
import shutil
import subprocess
import tempfile
import textwrap
import unittest
from pathlib import Path
from typing import Any, cast

REPO_ROOT = Path(__file__).resolve().parent.parent
MULTI_TASK_PATH = (
    REPO_ROOT / "src" / "ai_intervention_agent" / "static" / "js" / "multi_task.js"
)


def _strip_js_comments(source: str) -> str:
    """剥离 JS 单行/块注释，避免静态扫描误命中文档字面量（BUG5 修复后必备）。"""
    out: list[str] = []
    i = 0
    n = len(source)
    in_string: str | None = None
    in_line = False
    in_block = False
    while i < n:
        ch = source[i]
        nxt = source[i + 1] if i + 1 < n else ""
        if in_line:
            if ch == "\n":
                in_line = False
                out.append(ch)
        elif in_block:
            if ch == "*" and nxt == "/":
                in_block = False
                i += 1
        elif in_string is not None:
            out.append(ch)
            if ch == "\\":
                if i + 1 < n:
                    out.append(source[i + 1])
                    i += 1
            elif ch == in_string:
                in_string = None
        else:
            if ch == "/" and nxt == "/":
                in_line = True
                i += 1
            elif ch == "/" and nxt == "*":
                in_block = True
                i += 1
            elif ch in ('"', "'", "`"):
                in_string = ch
                out.append(ch)
            else:
                out.append(ch)
        i += 1
    return "".join(out)


def _node_available() -> bool:
    return shutil.which("node") is not None


def _read_source() -> str:
    assert MULTI_TASK_PATH.is_file(), f"multi_task.js 缺失: {MULTI_TASK_PATH}"
    return MULTI_TASK_PATH.read_text(encoding="utf-8")


def _extract_init_function(source: str) -> str:
    """提取 ``async function initMultiTaskSupport() { ... }`` 的函数体（含大括号）。

    采用括号配对扫描，避免简单正则在 docstring 内出现 ``}`` 时误匹配。
    """
    marker = "async function initMultiTaskSupport()"
    start = source.find(marker)
    assert start >= 0, "找不到 initMultiTaskSupport 定义"
    brace_open = source.find("{", start)
    assert brace_open >= 0, "initMultiTaskSupport 缺少 ``{``"

    depth = 0
    in_str: str | None = None
    in_template = False
    in_line_comment = False
    in_block_comment = False
    i = brace_open
    while i < len(source):
        ch = source[i]
        nxt = source[i + 1] if i + 1 < len(source) else ""
        prev = source[i - 1] if i > 0 else ""

        if in_line_comment:
            if ch == "\n":
                in_line_comment = False
            i += 1
            continue
        if in_block_comment:
            if ch == "*" and nxt == "/":
                in_block_comment = False
                i += 2
                continue
            i += 1
            continue
        if in_str is not None:
            if ch == "\\":
                i += 2
                continue
            if ch == in_str:
                in_str = None
            i += 1
            continue
        if in_template:
            if ch == "\\":
                i += 2
                continue
            if ch == "`":
                in_template = False
            i += 1
            continue

        if ch == "/" and nxt == "/":
            in_line_comment = True
            i += 2
            continue
        if ch == "/" and nxt == "*":
            in_block_comment = True
            i += 2
            continue
        if ch in ('"', "'"):
            in_str = ch
            i += 1
            continue
        if ch == "`":
            in_template = True
            i += 1
            continue

        if ch == "{":
            depth += 1
        elif ch == "}":
            depth -= 1
            if depth == 0:
                return source[brace_open : i + 1]
        i += 1

    raise AssertionError("initMultiTaskSupport 函数体没有正确闭合")


# ---------------------------------------------------------------------------
# 1. 源码不变量
# ---------------------------------------------------------------------------


class TestSourceInvariants(unittest.TestCase):
    """``initMultiTaskSupport`` 内部必须用 ``Promise.all`` 并行两个独立 fetch。"""

    @classmethod
    def setUpClass(cls) -> None:
        cls.source = _read_source()
        cls.init_body = _extract_init_function(cls.source)

    def test_init_function_exists(self) -> None:
        self.assertIn("async function initMultiTaskSupport()", self.source)

    def test_init_body_contains_promise_all(self) -> None:
        # BUG5 之后实际代码是 Promise.allSettled；旧断言 "Promise.all(" 是
        # 靠注释里的字面示例碰巧通过的（注释清理后暴露），改为族匹配。
        self.assertRegex(
            self.init_body,
            r"Promise\.(?:all|allSettled)\s*\(",
            "initMultiTaskSupport 必须使用 Promise.all/allSettled 并行两个独立 fetch",
        )

    def test_promise_all_includes_both_targets(self) -> None:
        """``Promise.all([...])`` / ``Promise.allSettled([...])`` 数组里必须同时引用两个目标函数。

        BUG5 修复将 ``Promise.all`` 升级为 ``Promise.allSettled`` 以提供容错
        （任一 reject 不阻塞另一个）。R22.3 的"并行 fetch"契约不变，但
        允许同名族（all / allSettled）。

        BUG5 注释里出现 ``Promise.all([...])`` 字面（解释历史代码问题），
        需先剥离注释再做 regex search 才能避免误命中。
        """
        clean = _strip_js_comments(self.init_body)
        match = re.search(
            r"Promise\.(?:all|allSettled)\s*\(\s*\[(?P<inner>[\s\S]*?)\]\s*\)",
            clean,
        )
        self.assertIsNotNone(
            match, "找不到 Promise.all([...]) 或 Promise.allSettled([...]) 调用"
        )
        assert match is not None
        inner = match.group("inner")
        self.assertIn(
            "fetchFeedbackPromptsFresh",
            inner,
            "Promise.all/allSettled 数组必须包含 fetchFeedbackPromptsFresh()",
        )
        self.assertIn(
            "refreshTasksList",
            inner,
            "Promise.all/allSettled 数组必须包含 refreshTasksList()",
        )

    def test_no_legacy_serial_awaits(self) -> None:
        """禁止再次出现串行 ``await fetchFeedbackPromptsFresh(...); await refreshTasksList(...)``。"""
        # 把空白与潜在分号统一压扁，再扫一段窗口
        flattened = re.sub(r"\s+", " ", self.init_body)
        legacy_pattern = re.compile(
            r"await\s+fetchFeedbackPromptsFresh\(\s*\)\s*;?\s*"
            r"(?!.*Promise\.all)await\s+refreshTasksList\(\s*\)"
        )
        self.assertIsNone(
            legacy_pattern.search(flattened),
            "initMultiTaskSupport 中仍存在旧的串行 await 写法",
        )

    def test_promise_all_is_awaited(self) -> None:
        """``Promise.all([...])`` / ``Promise.allSettled([...])`` 必须被 ``await``。

        BUG5 升级后允许 allSettled；无论哪种都必须 await，否则后续
        ``startTasksPolling`` 会与 fire-and-forget 的 fetch 交错。
        """
        self.assertRegex(
            self.init_body,
            r"await\s+Promise\.(?:all|allSettled)\s*\(",
            "Promise.all/allSettled 必须被 await，否则 fire-and-forget 会与后续语句交错",
        )

    def test_start_tasks_polling_after_promise_all(self) -> None:
        """``startTasksPolling()`` 必须出现在 ``await Promise.all(...)`` 之后。"""
        # BUG5：allSettled 含子串 "Promise.all"，find 命中前者即可
        all_idx = self.init_body.find("Promise.all")
        polling_idx = self.init_body.find("startTasksPolling()")
        self.assertGreater(all_idx, -1, "找不到 Promise.all/allSettled 调用位置")
        self.assertGreater(polling_idx, -1, "找不到 startTasksPolling 调用")
        self.assertGreater(
            polling_idx,
            all_idx,
            "startTasksPolling 必须在 Promise.all/allSettled 之后调用，否则两者关系反转",
        )

    def test_only_one_promise_all_in_init(self) -> None:
        """``initMultiTaskSupport`` 函数体内只应有一次 ``await Promise.{all,allSettled}(`` 真实调用。

        BUG5 把 Promise.all 替换成了 Promise.allSettled；本测试改成只数实际 await
        调用次数，并忽略注释中的对比说明（注释里会出现多次 "Promise.all" 字样）。
        """
        # 只数实际 await 触发，不数注释（``await`` 前缀让我们能精确定位真实调用）。
        count = len(
            re.findall(r"await\s+Promise\.(?:all|allSettled)\s*\(", self.init_body)
        )
        self.assertEqual(
            count,
            1,
            f"initMultiTaskSupport 内只允许一次 await Promise.{{all,allSettled}}(...) 调用，"
            f"实际 {count} 次；如需新增请同步更新这条不变量与 docstring",
        )


# ---------------------------------------------------------------------------
# 2. 文档契约
# ---------------------------------------------------------------------------


class TestDocstringContract(unittest.TestCase):
    """R22.3 溯源改由本测试文件承载（源码注释已按维护者决策清理）。
    并行化契约由 TestSourceInvariants 的代码级断言锁定。"""

    @classmethod
    def setUpClass(cls) -> None:
        cls.init_body = _extract_init_function(_read_source())

    def test_init_body_parallelizes_fetches(self) -> None:
        """代码级契约：并行族调用存在（替代旧的注释关键词检查）。"""
        self.assertRegex(
            self.init_body,
            r"Promise\.(?:all|allSettled)\s*\(",
        )


# ---------------------------------------------------------------------------
# 3. 运行时行为（仅在本机有 node 时跑）
# ---------------------------------------------------------------------------


class TestRuntimeBehavior(unittest.TestCase):
    """用 Node 子进程把两个目标函数替换成 stub，确认它们被并发触发。"""

    @classmethod
    def setUpClass(cls) -> None:
        if not _node_available():
            raise unittest.SkipTest("本机未安装 node，跳过运行时验证")

    def _run_node_harness(self) -> dict[str, Any]:
        """构造一个 minimal harness：

        - 用正则从 multi_task.js 抽出 initMultiTaskSupport 函数源码
        - 在 Node 沙箱里 stub 掉
          ``fetchFeedbackPromptsFresh`` / ``refreshTasksList`` /
          ``startTasksPolling`` / ``console`` / ``setInterval`` / ``document`` 等
        - 记录两个 stub 被调用的相对时序
        """
        src = _read_source()
        init_body = _extract_init_function(src)

        # 把 init_body 做成可执行函数源
        # （我们只需要函数体本身，不要外面的 ``async function ...() ``）
        # init_body 形如 ``{ ... }``，直接拼成 ``async function harness() <init_body>``
        async_fn_src = f"async function harness() {init_body}"

        with tempfile.TemporaryDirectory() as td:
            harness_path = Path(td) / "harness.js"
            harness_src = textwrap.dedent(
                """
                'use strict';

                const calls = [];
                let p1Resolve, p2Resolve;

                async function fetchFeedbackPromptsFresh() {
                  const t = Date.now();
                  calls.push({ fn: 'fetchFeedbackPromptsFresh', enter: t });
                  return new Promise((resolve) => {
                    p1Resolve = () => {
                      calls.push({ fn: 'fetchFeedbackPromptsFresh', exit: Date.now() });
                      resolve('ok-1');
                    };
                  });
                }

                async function refreshTasksList() {
                  const t = Date.now();
                  calls.push({ fn: 'refreshTasksList', enter: t });
                  return new Promise((resolve) => {
                    p2Resolve = () => {
                      calls.push({ fn: 'refreshTasksList', exit: Date.now() });
                      resolve('ok-2');
                    };
                  });
                }

                function startTasksPolling() {
                  calls.push({ fn: 'startTasksPolling', enter: Date.now() });
                }

                // R123：``initMultiTaskSupport`` 在 R22.3 之后又新增了一处
                // ``startTasksHealthCheck()`` 调用（取代了原来的裸
                // ``setInterval(..., 30000)``）。R22.3 的 harness 只关心
                // ``Promise.all([fetchFeedbackPromptsFresh, refreshTasksList])``
                // 是否被并行派发，而不关心健康检查 timer 的语义，因此这里
                // 提供一个 no-op stub，避免 ``ReferenceError`` 把整个 harness
                // 打挂。``startTasksHealthCheck`` 的运行时不变量由
                // ``test_tasks_health_check_lifecycle_r123.py`` 单独覆盖。
                function startTasksHealthCheck() {
                  calls.push({ fn: 'startTasksHealthCheck', enter: Date.now() });
                }
                function stopTasksHealthCheck() {
                  calls.push({ fn: 'stopTasksHealthCheck', enter: Date.now() });
                }
                function setupRealtimeAutosaveListeners() {
                  return { textarea: null, optionsContainer: null };
                }
                // R981：init 绑定“未发送文字”提示条的按钮，与并行派发无关
                function bindUnsentTextBar() {}
                // R1030：init 一开头播报“Bark 测试通知已打开”（只有页面由测试通知打开时才有动作），
                // 与并行派发无关；它的行为由 test_bark_test_page_says_it_opened_r1030.py 覆盖
                function announceBarkTestOpened() {}

                // 兼容 init body 内可能引用的浏览器 API
                // 把 console 静默掉：init body 里 ``console.log('Initializing…')``
                // 会污染 stdout，让父进程拿不到干净 JSON。warn / error 也吞掉，
                // 因为 multi_task.js 在 stub 化之后某些 fallback 路径会 warn 出来。
                globalThis.console = { log: () => {}, warn: () => {}, error: () => {}, info: () => {}, debug: () => {} };

                // R218 (Cycle 11): multi_task.js 内 console.log → _debugLog
                // (定义在文件顶部, harness 只 inject init body 不带 helper)。
                // 提供 no-op stub 让 init body 内的 _debugLog 引用不抛
                // ReferenceError。_debugLog 的真正语义 (window.AIIA_DEBUG
                // gate + console.debug 委派 + typeof guard) 由
                // ``test_multi_task_sse_console_noise.py::
                // test_debug_log_handles_missing_console_without_reference_error``
                // 单独覆盖。
                globalThis._debugLog = () => {};
                globalThis.setInterval = () => 0;
                globalThis.document = {
                  hidden: false,
                  getElementById: () => null,
                  addEventListener: () => undefined,
                };
                globalThis.window = globalThis;

                __ASYNC_FN_SRC__

                (async () => {
                  const harnessPromise = harness();
                  // 两个 stub 应都进入了 enter 状态
                  await new Promise((r) => setTimeout(r, 50));

                  // 两个 stub 同时 resolve（顺序无关）
                  if (typeof p1Resolve === 'function') p1Resolve();
                  if (typeof p2Resolve === 'function') p2Resolve();

                  await harnessPromise;
                  process.stdout.write(JSON.stringify(calls));
                })();
                """
            ).replace("__ASYNC_FN_SRC__", async_fn_src)
            harness_path.write_text(harness_src, encoding="utf-8")
            proc = subprocess.run(
                ["node", str(harness_path)],
                capture_output=True,
                text=True,
                timeout=15,
                check=False,
                env={**os.environ, "NO_COLOR": "1"},
            )
            if proc.returncode != 0:
                raise RuntimeError(
                    "node 退出码 "
                    f"{proc.returncode}\nstdout={proc.stdout!r}\nstderr={proc.stderr!r}"
                )
            stdout = proc.stdout.strip()
            if not stdout:
                raise RuntimeError(
                    "node harness 输出为空；stderr="
                    f"{proc.stderr!r}\nstdout={proc.stdout!r}"
                )
            return {
                "calls": json.loads(stdout),
                "stderr": proc.stderr,
            }

    def test_both_stubs_dispatched_before_either_resolves(self) -> None:
        """两个 stub 必须都进入 ``enter`` 阶段后再有任何 ``exit``（即并发派发）。"""
        result = self._run_node_harness()
        calls: list[dict[str, Any]] = cast(list[dict[str, Any]], result["calls"])

        enters: list[dict[str, Any]] = [c for c in calls if "enter" in c]
        exits: list[dict[str, Any]] = [c for c in calls if "exit" in c]

        prompt_enter: dict[str, Any] | None = next(
            (c for c in enters if c.get("fn") == "fetchFeedbackPromptsFresh"), None
        )
        tasks_enter: dict[str, Any] | None = next(
            (c for c in enters if c.get("fn") == "refreshTasksList"), None
        )
        self.assertIsNotNone(
            prompt_enter, f"fetchFeedbackPromptsFresh 未被调用: {calls}"
        )
        self.assertIsNotNone(tasks_enter, f"refreshTasksList 未被调用: {calls}")
        self.assertGreater(len(exits), 0, f"两个 stub 都应该 exit: {calls}")
        assert prompt_enter is not None  # for type-narrowing
        assert tasks_enter is not None

        # exits 必须发生在两个 enters 都完成之后 —— 这是并行的强信号
        # （串行实现会先等第一个 exit 才让第二个 enter）
        first_exit_idx: int = calls.index(exits[0])
        first_prompt_enter_idx: int = calls.index(prompt_enter)
        first_tasks_enter_idx: int = calls.index(tasks_enter)
        self.assertLess(
            first_prompt_enter_idx,
            first_exit_idx,
            "fetchFeedbackPromptsFresh 必须在任何 exit 之前 enter（并行的必要条件）",
        )
        self.assertLess(
            first_tasks_enter_idx,
            first_exit_idx,
            "refreshTasksList 必须在任何 exit 之前 enter（并行的必要条件）",
        )

    def test_start_polling_after_both_resolved(self) -> None:
        """``startTasksPolling`` 必须发生在两个 fetch 全部 ``exit`` 之后。"""
        result = self._run_node_harness()
        calls: list[dict[str, Any]] = cast(list[dict[str, Any]], result["calls"])

        polling_idx: int | None = next(
            (i for i, c in enumerate(calls) if c.get("fn") == "startTasksPolling"),
            None,
        )
        self.assertIsNotNone(polling_idx, f"startTasksPolling 未被调用: {calls}")
        assert polling_idx is not None  # type-narrowing
        exit_indices: list[int] = [i for i, c in enumerate(calls) if "exit" in c]
        self.assertEqual(len(exit_indices), 2, f"应该有恰好两个 exit 事件: {calls}")
        for ex in exit_indices:
            self.assertLess(
                ex,
                polling_idx,
                "startTasksPolling 必须在两个 fetch 都完成后才执行",
            )


if __name__ == "__main__":
    unittest.main()

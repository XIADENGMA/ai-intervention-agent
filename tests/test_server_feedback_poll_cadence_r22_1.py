"""``wait_for_task_completion`` 自适应任务轮询间隔。

SSE 已连接时 ``_poll_fallback`` 用 30 s 兜底；未连接时用 2 s。
``_sse_listener`` 在进入 stream 主循环后 set ``sse_connected``，
退出路径 clear。间隔与 ``multi_task.js`` 的 ``TASKS_POLL_*_MS`` 对齐。
"""

from __future__ import annotations

import asyncio
import inspect
import re
import time
import unittest
from collections.abc import AsyncIterator
from pathlib import Path
from unittest.mock import AsyncMock, MagicMock, patch

import ai_intervention_agent.server_feedback as server_feedback

REPO_ROOT = Path(__file__).resolve().parent.parent
SERVER_FEEDBACK_PATH = (
    REPO_ROOT / "src" / "ai_intervention_agent" / "server_feedback.py"
)
MULTI_TASK_JS_PATH = (
    REPO_ROOT / "src" / "ai_intervention_agent" / "static" / "js" / "multi_task.js"
)


def _read_server_feedback_source() -> str:
    return SERVER_FEEDBACK_PATH.read_text(encoding="utf-8")


def _read_multi_task_js_source() -> str:
    return MULTI_TASK_JS_PATH.read_text(encoding="utf-8")


def _extract_function_source(module_source: str, func_name: str) -> str:
    """用正则取出顶层 ``async def`` / ``def`` 函数的源码文本（含嵌套闭包）。

    ``wait_for_task_completion`` 里有 ``_fetch_result`` / ``_sse_listener`` /
    ``_poll_fallback`` 等嵌套闭包。它们的源码随父函数一起取出，
    源码测试才能在文本里找到内部的 set / clear 调用。
    """
    pattern = (
        rf"((?:async\s+)?def\s+{re.escape(func_name)}\s*\([^)]*\)[^:]*:.*?)"
        r"(?=\nasync\s+def\s|\ndef\s|\nclass\s|\Z)"
    )
    match = re.search(pattern, module_source, re.DOTALL)
    assert match is not None, f"未能在源码中找到函数 {func_name}"
    return match.group(1)


def _extract_nested_closure(parent_body: str, closure_name: str) -> str:
    """从父函数体中提取 nested closure 源码（``async def closure_name``）。

    nested closure 的边界是下一个同级 ``async def`` / ``def`` 或函数末尾
    （以缩进减少为信号）。
    """
    lines = parent_body.split("\n")
    closure_start = None
    closure_indent: int | None = None
    closure_lines: list[str] = []
    sig_pat = re.compile(rf"^(\s*)(?:async\s+)?def\s+{re.escape(closure_name)}\s*\(")

    for idx, line in enumerate(lines):
        if closure_start is None:
            m = sig_pat.match(line)
            if m:
                closure_start = idx
                closure_indent = len(m.group(1))
                closure_lines.append(line)
        else:
            assert closure_indent is not None
            if line.strip() == "":
                closure_lines.append(line)
                continue
            line_indent = len(line) - len(line.lstrip())
            if line_indent <= closure_indent:
                break
            closure_lines.append(line)

    assert closure_start is not None, f"未能在父函数中找到嵌套闭包 {closure_name}"
    return "\n".join(closure_lines)


# Section 1：常量层


class TestConstantsExist(unittest.TestCase):
    """``_POLL_INTERVAL_FAST_S`` / ``_POLL_INTERVAL_SAFETY_NET_S`` 必须存在。

    没有这两个常量，``_poll_fallback`` 里就只能写魔法数字，调整节奏要改多处；
    放在模块顶部，测试和文档也能直接引用。
    """

    def test_fast_constant_defined(self) -> None:
        self.assertTrue(hasattr(server_feedback, "_POLL_INTERVAL_FAST_S"))

    def test_safety_net_constant_defined(self) -> None:
        self.assertTrue(hasattr(server_feedback, "_POLL_INTERVAL_SAFETY_NET_S"))

    def test_fast_constant_is_2_seconds(self) -> None:
        """与前端 ``TASKS_POLL_BASE_MS = 2000`` 对齐。"""
        self.assertEqual(server_feedback._POLL_INTERVAL_FAST_S, 2.0)

    def test_safety_net_constant_is_30_seconds(self) -> None:
        """与前端 ``TASKS_POLL_SSE_FALLBACK_MS = 30000`` 对齐。"""
        self.assertEqual(server_feedback._POLL_INTERVAL_SAFETY_NET_S, 30.0)

    def test_safety_net_strictly_larger_than_fast(self) -> None:
        """safety_net 间隔必须严格大于 fast 间隔。"""
        self.assertGreater(
            server_feedback._POLL_INTERVAL_SAFETY_NET_S,
            server_feedback._POLL_INTERVAL_FAST_S,
        )

    def test_fast_constant_is_float(self) -> None:
        """间隔用 float（与 ``asyncio.wait_for`` 的 timeout 参数一致）。"""
        self.assertIsInstance(server_feedback._POLL_INTERVAL_FAST_S, float)

    def test_safety_net_constant_is_float(self) -> None:
        self.assertIsInstance(server_feedback._POLL_INTERVAL_SAFETY_NET_S, float)


# Section 2：源码不变量


class TestSourceInvariants(unittest.TestCase):
    """``_sse_listener`` set/clear ``sse_connected``；``_poll_fallback`` 按此选间隔。"""

    def setUp(self) -> None:
        self.source = _read_server_feedback_source()
        self.wait_func_body = _extract_function_source(
            self.source, "wait_for_task_completion"
        )
        self.sse_listener_body = _extract_nested_closure(
            self.wait_func_body, "_sse_listener"
        )
        self.poll_fallback_body = _extract_nested_closure(
            self.wait_func_body, "_poll_fallback"
        )

    # --- sse_connected 事件层 ---

    def test_wait_func_declares_sse_connected_event(self) -> None:
        """``wait_for_task_completion`` 必须声明 ``sse_connected = asyncio.Event()``。"""
        self.assertRegex(
            self.wait_func_body,
            r"sse_connected\s*=\s*asyncio\.Event\(\)",
            "缺少 sse_connected 事件声明",
        )

    def test_wait_func_declares_sse_connected_before_closures(self) -> None:
        """``sse_connected`` 必须在 ``_sse_listener`` / ``_poll_fallback`` 闭包之前
        声明，否则 nested 闭包看不到它（Python 闭包按词法作用域）。"""
        body = self.wait_func_body
        sse_idx = body.find("sse_connected = asyncio.Event(")
        listener_idx = body.find("def _sse_listener(")
        poll_idx = body.find("def _poll_fallback(")
        self.assertGreater(sse_idx, 0)
        self.assertGreater(listener_idx, sse_idx)
        self.assertGreater(poll_idx, sse_idx)

    # --- _sse_listener 维护 sse_connected ---

    def test_sse_listener_sets_sse_connected_inside_stream(self) -> None:
        """SSE 进入 stream 主循环前必须 set ``sse_connected``。

        set 在 stream 之外（例如 listener 入口）会误报“已连接”：
        SSE 还没连上，poll 已经改成 30 s 一次，首个事件最多晚 30 s。
        set 必须紧跟在 ``stream_client.stream(...)`` 之后、主循环之前。

        用字符串位置而不是正则：``stream(...)`` 的参数跨多行且带嵌套括号，
        ``[^)]*`` 会提前停下。
        """
        body = self.sse_listener_body
        stream_idx = body.find("stream_client.stream(")
        async_for_idx = body.find("async for line in resp.aiter_lines")
        self.assertGreaterEqual(
            stream_idx, 0, "sse_listener 必须用 stream_client.stream(...)"
        )
        self.assertGreater(
            async_for_idx,
            stream_idx,
            "sse_listener 必须有 async for ... aiter_lines 主循环",
        )
        between = body[stream_idx:async_for_idx]
        self.assertIn(
            "sse_connected.set()",
            between,
            "sse_connected.set() 必须在 stream_client.stream(...) 与 async for 主循环之间",
        )

    def test_sse_listener_clears_sse_connected_in_finally(self) -> None:
        """所有退出路径（正常完成、cancel、异常）都必须 clear ``sse_connected``，
        否则 listener 退出后 poll 仍按 30s 节奏，再也回不到 2s 紧密兜底。"""
        # 简单 grep：finally 块里出现 sse_connected.clear()
        self.assertRegex(
            self.sse_listener_body,
            r"finally:\s*[\r\n]+\s*sse_connected\.clear\(\)",
            "_sse_listener 必须在 finally 中 clear sse_connected",
        )

    def test_sse_listener_does_not_leak_sse_connected_outside_listener(self) -> None:
        """``sse_connected`` 仅在 ``_sse_listener`` 内修改；外部任何
        set/clear 都会破坏"SSE 是否在 stream 主循环"的语义。"""
        # 排除 listener 内部，统计 sse_connected.set() / clear() 出现次数
        # 这里更严格：在 wait_func_body 中减去 listener_body 的部分，剩下不应有
        outside = self.wait_func_body.replace(self.sse_listener_body, "")
        self.assertNotIn("sse_connected.set()", outside, "外部不得 set sse_connected")
        self.assertNotIn(
            "sse_connected.clear()", outside, "外部不得 clear sse_connected"
        )

    # --- _poll_fallback 读取 sse_connected ---

    def test_poll_fallback_reads_sse_connected(self) -> None:
        """``_poll_fallback`` 必须读 ``sse_connected.is_set()`` 决定 interval。"""
        self.assertIn(
            "sse_connected.is_set()",
            self.poll_fallback_body,
            "_poll_fallback 必须读 sse_connected.is_set() 来选 interval",
        )

    def test_poll_fallback_uses_safety_net_constant(self) -> None:
        """``_poll_fallback`` 必须引用 ``_POLL_INTERVAL_SAFETY_NET_S`` 常量
        而不是写死 30 / 30.0。"""
        self.assertIn(
            "_POLL_INTERVAL_SAFETY_NET_S",
            self.poll_fallback_body,
            "_poll_fallback 必须引用 _POLL_INTERVAL_SAFETY_NET_S 常量",
        )

    def test_poll_fallback_uses_fast_constant(self) -> None:
        """同上，必须引用 ``_POLL_INTERVAL_FAST_S`` 常量。"""
        self.assertIn(
            "_POLL_INTERVAL_FAST_S",
            self.poll_fallback_body,
            "_poll_fallback 必须引用 _POLL_INTERVAL_FAST_S 常量",
        )

    def test_poll_fallback_no_hardcoded_2s_interval(self) -> None:
        """``_poll_fallback`` 不得写死 ``_INTERVAL = 2.0`` 这样的局部常量。"""
        self.assertNotRegex(
            self.poll_fallback_body,
            r"_INTERVAL\s*=\s*2\.0",
            "_poll_fallback 不应写死 _INTERVAL = 2.0",
        )

    def test_poll_fallback_picks_safety_net_only_when_connected(self) -> None:
        """间隔表达式必须是 ``safety_net if sse_connected.is_set() else fast``。

        两个分支写反时，这条会失败；行为测试见 ``TestPollIntervalFollowsTheSseState``。
        """
        self.assertRegex(
            self.poll_fallback_body,
            r"interval\s*=\s*\(?\s*_POLL_INTERVAL_SAFETY_NET_S\s+"
            r"if\s+sse_connected\.is_set\(\)\s+"
            r"else\s+_POLL_INTERVAL_FAST_S",
            "interval = ... 必须是 safety_net if sse_connected.is_set() else fast",
        )

    # --- set / clear 各一处 ---

    def test_sse_connected_set_appears_exactly_once(self) -> None:
        """``sse_connected.set()`` 在整个 ``wait_for_task_completion`` 函数体内
        应当只出现一次（在 listener 内部 stream 进入主循环前）。多余的 set
        会让 poll 提前进入 30s 节奏。"""
        count = self.wait_func_body.count("sse_connected.set()")
        self.assertEqual(
            count, 1, f"sse_connected.set() 应只出现 1 次，实际 {count} 次"
        )

    def test_sse_connected_clear_appears_exactly_once(self) -> None:
        """同上，clear 也只在 listener finally 中出现一次。"""
        count = self.wait_func_body.count("sse_connected.clear()")
        self.assertEqual(
            count, 1, f"sse_connected.clear() 应只出现 1 次，实际 {count} 次"
        )


# Section 3：运行时行为


class TestPollFallbackBehaviorWithoutSSE(unittest.TestCase):
    """SSE 未连接时 ``_poll_fallback`` 按 2 s 节奏拉取，完成与 404 都能正确收场。"""

    def _mock_async_client(self, *, get_side_effect=None, get_return_value=None):
        client = MagicMock()
        if get_side_effect is not None:
            client.get = AsyncMock(side_effect=get_side_effect)
        else:
            client.get = AsyncMock(return_value=get_return_value)
        client.post = AsyncMock()
        # stream 须抛错以模拟 SSE 不可用，否则 MagicMock 会误入 listener 主体。
        client.stream = MagicMock(side_effect=RuntimeError("SSE blocked in test"))
        return client

    @patch("ai_intervention_agent.service_manager.get_web_ui_config")
    @patch("ai_intervention_agent.service_manager.get_async_client")
    def test_completion_via_poll_when_sse_is_blocked(
        self, mock_get_client, mock_get_cfg
    ):
        """SSE 永远不连接，poll 第二次拉到 completed → 返回结果，共两次 GET。"""
        from ai_intervention_agent.service_manager import WebUIConfig

        cfg = WebUIConfig(
            host="127.0.0.1",
            port=8088,
            language="auto",
            timeout=5,
            max_retries=0,
            retry_delay=0.1,
            external_base_url="",
        )
        mock_get_cfg.return_value = (cfg, 60)

        # 第一次 GET 返回 200 + 任务还在 active；第二次返回 200 + completed
        in_progress = MagicMock()
        in_progress.status_code = 200
        in_progress.json.return_value = {
            "success": True,
            "task": {"status": "active", "result": None},
        }
        completed = MagicMock()
        completed.status_code = 200
        completed.json.return_value = {
            "success": True,
            "task": {
                "status": "completed",
                "result": {"user_input": "ok-from-poll"},
            },
        }
        client = self._mock_async_client(
            get_side_effect=[in_progress, completed, completed]
        )
        mock_get_client.return_value = client

        with (
            patch("ai_intervention_agent.server_config.BACKEND_MIN", 1),
            patch.object(server_feedback, "_POLL_INTERVAL_FAST_S", 0.05),
        ):
            result = asyncio.run(
                server_feedback.wait_for_task_completion("t-poll", timeout=5)
            )

        self.assertEqual(result.get("user_input"), "ok-from-poll")
        self.assertEqual(client.get.call_count, 2)

    @patch("ai_intervention_agent.service_manager.get_web_ui_config")
    @patch("ai_intervention_agent.service_manager.get_async_client")
    def test_wait_path_reuses_config_and_async_client(
        self, mock_get_client, mock_get_cfg
    ):
        """一次 wait 只读配置一次；各请求点即时 ``get_async_client``。"""
        from ai_intervention_agent.service_manager import WebUIConfig

        cfg = WebUIConfig(
            host="127.0.0.1",
            port=8088,
            language="auto",
            timeout=5,
            max_retries=0,
            retry_delay=0.1,
            external_base_url="",
        )
        mock_get_cfg.return_value = (cfg, 60)

        completed = MagicMock()
        completed.status_code = 200
        completed.json.return_value = {
            "success": True,
            "task": {
                "status": "completed",
                "result": {"user_input": "reuse-ok"},
            },
        }
        mock_get_client.return_value = self._mock_async_client(
            get_return_value=completed
        )

        result = asyncio.run(
            server_feedback.wait_for_task_completion("t-reuse", timeout=5)
        )

        self.assertEqual(result.get("user_input"), "reuse-ok")
        self.assertEqual(
            mock_get_cfg.call_count,
            1,
            "同一次 wait 不应在每次 _fetch_result 里重复加载 Web UI 配置",
        )
        self.assertGreaterEqual(
            mock_get_client.call_count,
            1,
            "每个请求点应即时调用 get_async_client（未关闭时仍返回同一个 "
            "pooled singleton，连接池复用语义不变）",
        )

    @patch("ai_intervention_agent.service_manager.get_web_ui_config")
    @patch("ai_intervention_agent.service_manager.get_async_client")
    def test_404_returns_resubmit(self, mock_get_client, mock_get_cfg):
        """``_fetch_result`` 收到 404 → 立即返回 resubmit_response，只拉一次。"""
        from ai_intervention_agent.service_manager import WebUIConfig

        cfg = WebUIConfig(
            host="127.0.0.1",
            port=8088,
            language="auto",
            timeout=5,
            max_retries=0,
            retry_delay=0.1,
            external_base_url="",
        )
        mock_get_cfg.return_value = (cfg, 60)

        gone = MagicMock()
        gone.status_code = 404
        client = self._mock_async_client(get_return_value=gone)
        mock_get_client.return_value = client

        with patch("ai_intervention_agent.server_config.BACKEND_MIN", 1):
            result = asyncio.run(
                server_feedback.wait_for_task_completion("t-404", timeout=5)
            )

        from ai_intervention_agent import server_config

        self.assertEqual(result, server_config._make_resubmit_response(as_mcp=False))
        self.assertEqual(client.get.call_count, 1)


# Section 4：文档契约


class TestWaitDocstring(unittest.TestCase):
    """docstring 必须提到 sse_connected / 30 s / 2 s，让未来维护者
    读源码就能理解设计意图。"""

    def setUp(self) -> None:
        self.wait_doc = server_feedback.wait_for_task_completion.__doc__ or ""
        self.module_source = _read_server_feedback_source()

    def test_wait_func_docstring_mentions_sse_connected(self) -> None:
        # 不强制大小写，因为 docstring 里可能 inline code 或叙述
        self.assertRegex(
            self.wait_doc, r"sse_connected", "docstring 应提到 sse_connected"
        )

    def test_wait_func_docstring_mentions_30s(self) -> None:
        self.assertRegex(self.wait_doc, r"30\s*s|30 秒")

    def test_wait_func_docstring_mentions_2s(self) -> None:
        self.assertRegex(self.wait_doc, r"2\s*s|2 秒")


# Section 5：前后端常量一致性


class TestFrontendBackendConstantAlignment(unittest.TestCase):
    """后端轮询常量与 ``multi_task.js`` 的 ``TASKS_POLL_*_MS`` 一致。"""

    @classmethod
    def setUpClass(cls) -> None:
        cls.js_source = _read_multi_task_js_source()

    def _extract_js_const_ms(self, name: str) -> int:
        """从 ``var FOO = 1234`` 形态的 JS 源码抓出整数常量。"""
        match = re.search(
            rf"\b{re.escape(name)}\s*=\s*(\d+)",
            self.js_source,
        )
        assert match is not None, f"未在 multi_task.js 中找到常量 {name}"
        return int(match.group(1))

    def test_fast_interval_matches_frontend(self) -> None:
        """``_POLL_INTERVAL_FAST_S * 1000 == TASKS_POLL_BASE_MS``。"""
        ms = self._extract_js_const_ms("TASKS_POLL_BASE_MS")
        self.assertEqual(
            int(server_feedback._POLL_INTERVAL_FAST_S * 1000),
            ms,
            "后端 _POLL_INTERVAL_FAST_S 必须与前端 TASKS_POLL_BASE_MS 同步",
        )

    def test_safety_net_matches_frontend(self) -> None:
        """``_POLL_INTERVAL_SAFETY_NET_S * 1000 == TASKS_POLL_SSE_FALLBACK_MS``。"""
        ms = self._extract_js_const_ms("TASKS_POLL_SSE_FALLBACK_MS")
        self.assertEqual(
            int(server_feedback._POLL_INTERVAL_SAFETY_NET_S * 1000),
            ms,
            "后端 _POLL_INTERVAL_SAFETY_NET_S 必须与前端 TASKS_POLL_SSE_FALLBACK_MS 同步",
        )


# Section 6：间隔随 SSE 状态变化（行为）


class _HangingStream:
    """假的 SSE 响应：连上之后一直不发任何一行。"""

    async def __aenter__(self) -> _HangingStream:
        return self

    async def __aexit__(self, *exc_info: object) -> bool:
        return False

    async def aiter_lines(self) -> AsyncIterator[str]:
        await asyncio.Event().wait()
        yield ""


class _EndingStream(_HangingStream):
    """假的 SSE 响应：连上 ``after`` 秒后正常结束（不发任何一行）。"""

    def __init__(self, after: float) -> None:
        self._after = after

    async def aiter_lines(self) -> AsyncIterator[str]:
        await asyncio.sleep(self._after)
        for line in ():
            yield line


class TestPollIntervalFollowsTheSseState(unittest.TestCase):
    """轮询间隔随 ``sse_connected`` 变化：没连上 2 s 一次，连上后 30 s 一次。

    每次等 1 s，答案永远不来。快间隔缩到 0.1 s，省掉真实的 2 s 睡眠；
    测试读每次 ``GET`` 任务发生的时刻。
    """

    def _get_times(self, stream: object) -> list[float]:
        """跑一次等待，返回每次 ``GET`` 距开始的秒数。``stream`` 是 SSE 假响应或异常。"""
        from ai_intervention_agent.service_manager import WebUIConfig

        cfg = WebUIConfig(
            host="127.0.0.1",
            port=8088,
            language="auto",
            timeout=5,
            max_retries=0,
            retry_delay=0.1,
            external_base_url="",
        )
        waiting = MagicMock()
        waiting.status_code = 200
        waiting.json.return_value = {
            "success": True,
            "task": {"status": "active", "result": None},
        }
        times: list[float] = []
        started = time.monotonic()

        async def get(*_args: object, **_kwargs: object) -> MagicMock:
            times.append(time.monotonic() - started)
            return waiting

        client = MagicMock()
        client.get = AsyncMock(side_effect=get)
        client.post = AsyncMock(return_value=MagicMock(status_code=200))
        if isinstance(stream, BaseException):
            client.stream = MagicMock(side_effect=stream)
        else:
            client.stream = MagicMock(return_value=stream)

        with (
            patch(
                "ai_intervention_agent.service_manager.get_web_ui_config",
                return_value=(cfg, 60),
            ),
            patch(
                "ai_intervention_agent.service_manager.get_async_client",
                return_value=client,
            ),
            patch("ai_intervention_agent.server_config.BACKEND_MIN", 1),
            patch.object(server_feedback, "_POLL_INTERVAL_FAST_S", 0.1),
            patch.object(server_feedback, "_FETCH_RETRY_BACKOFF_S", (0.0,)),
        ):
            started = time.monotonic()
            asyncio.run(
                server_feedback.wait_for_task_completion("t-cadence", timeout=1)
            )
        return times

    def test_without_sse_the_poll_repeats_at_the_fast_interval(self) -> None:
        times = self._get_times(RuntimeError("SSE blocked in test"))
        polls = [t for t in times if 0.05 < t < 0.95]
        self.assertGreaterEqual(len(polls), 4, times)

    def test_with_sse_connected_the_poll_waits_for_the_safety_net(self) -> None:
        times = self._get_times(_HangingStream())
        # 第一次拉取在开头，下一次是到期时的探测；中间一次也没有。
        self.assertEqual([t for t in times if 0.05 < t < 0.95], [], times)
        self.assertGreaterEqual(len(times), 2, times)

    def test_when_sse_ends_the_poll_wakes_and_returns_to_the_fast_interval(
        self,
    ) -> None:
        times = self._get_times(_EndingStream(after=0.3))
        # 连着的 0.3 s 里没有拉取；SSE 结束的那一刻叫醒轮询，之后恢复快间隔。
        self.assertEqual([t for t in times if 0.05 < t < 0.25], [], times)
        self.assertGreaterEqual(len([t for t in times if 0.3 <= t < 0.95]), 4, times)


# Section 7：协程结构


class TestCoroutineStructure(unittest.TestCase):
    """``wait_for_task_completion`` 是 ``async def``，签名为 ``(task_id, timeout=260)``。"""

    def test_wait_for_task_completion_is_coroutine_function(self) -> None:
        self.assertTrue(
            inspect.iscoroutinefunction(server_feedback.wait_for_task_completion)
        )

    def test_wait_for_task_completion_signature(self) -> None:
        sig = inspect.signature(server_feedback.wait_for_task_completion)
        params = list(sig.parameters.keys())
        self.assertEqual(params, ["task_id", "timeout"])
        self.assertEqual(sig.parameters["timeout"].default, 260)

    def test_module_constants_are_module_level(self) -> None:
        """``_POLL_INTERVAL_FAST_S`` / ``_POLL_INTERVAL_SAFETY_NET_S`` 在模块层，
        不是 ``wait_for_task_completion`` 的局部变量，测试才能替换它们。"""
        members = dict(inspect.getmembers(server_feedback))
        self.assertIn("_POLL_INTERVAL_FAST_S", members)
        self.assertIn("_POLL_INTERVAL_SAFETY_NET_S", members)


if __name__ == "__main__":
    unittest.main()

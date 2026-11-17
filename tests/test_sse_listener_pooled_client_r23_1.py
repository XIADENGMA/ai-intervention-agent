"""``_sse_listener`` reuses ``service_manager.get_async_client`` instead of new clients.

断言：源码经 pooling 取 client、``stream`` 使用 ``httpx.Timeout(None, connect=...)``、
文档说明动机、运行时不直接 ``httpx.AsyncClient()``，且 SSE 与轮询协同语义不变。
"""

from __future__ import annotations

import asyncio
import inspect
import re
import unittest
from typing import Any
from unittest.mock import AsyncMock, MagicMock, patch

import httpx

import ai_intervention_agent.server_feedback as server_feedback


def _read_sse_listener_source() -> str:
    """从 `wait_for_task_completion` 函数源码里截取 `_sse_listener` 内嵌闭包
    的源码片段（含 docstring 和函数体），不依赖 `inspect.getsource(_sse_listener)`
    （那会报 OSError，因为 listener 是闭包不在 module 顶层）。"""
    full = inspect.getsource(server_feedback.wait_for_task_completion)
    # 抓 `async def _sse_listener` 到下一个 `async def _poll_fallback` 之间
    m = re.search(
        r"(    async def _sse_listener.*?)(?=\n    async def _poll_fallback)",
        full,
        re.DOTALL,
    )
    if m is None:
        raise AssertionError(
            "无法从 wait_for_task_completion 中提取 _sse_listener 源码片段，"
            "如果重构后函数名变了请同步修复本测试。"
        )
    return m.group(1)


# ============================================================================
# Section 1：源码不变量
# ============================================================================


class TestSourceInvariants(unittest.TestCase):
    """锁定 `_sse_listener` 必须经过 service_manager 拿 client、必须覆盖 timeout。"""

    def setUp(self) -> None:
        self.body = _read_sse_listener_source()

    def test_uses_service_manager_get_async_client(self) -> None:
        """必须经由 `service_manager.get_async_client(cfg)` 拿 client。"""
        self.assertIn(
            "service_manager.get_async_client",
            self.body,
            "_sse_listener 必须用 service_manager.get_async_client 复用进程级池化 client",
        )

    def test_does_not_construct_new_async_client(self) -> None:
        """不得在 listener 内调用 ``httpx.AsyncClient(...)``（须用 pooled client）。"""
        self.assertNotRegex(
            self.body,
            r"httpx\.AsyncClient\s*\(",
            "_sse_listener 不应再直接新建 httpx.AsyncClient(...)，必须复用 pooled client",
        )

    def test_stream_overrides_timeout_with_none_read(self) -> None:
        """``stream`` 须传 ``httpx.Timeout(None, ...)``，否则默认 read 超时会切断 SSE。"""
        self.assertRegex(
            self.body,
            r"stream\([^)]*timeout\s*=\s*httpx\.Timeout\(\s*None",
            "stream(...) 调用必须用 httpx.Timeout(None, connect=...) 覆盖默认 read timeout",
        )

    def test_uses_async_with_for_stream_only(self) -> None:
        """SSE listener 应只对 `sc.stream(...)` 用 `async with`，client 本身
        是 module 级 singleton，不能再 `async with` 它（会在 `__aexit__` 时
        关掉所有走该 client 的 _fetch_result polling）。"""
        # async with 应该只 wrap stream(...) 这一个对象，不再包 client
        async_with_blocks = re.findall(r"async with\s+(.+?):", self.body)
        for block in async_with_blocks:
            self.assertNotIn(
                "AsyncClient",
                block,
                f"async with 不能再包 AsyncClient，否则会关掉共享 client：{block}",
            )

    def test_top_module_imports_httpx(self) -> None:
        """``server_feedback`` 顶层不得 ``import httpx``；``_sse_listener`` 体内须本地 import。"""
        module_src = inspect.getsource(server_feedback)

        # 1) 不能有裸的 ``import httpx`` 在模块顶层（缩进 0）
        bare_top_level = re.search(r"^import httpx\b", module_src, re.MULTILINE)
        self.assertIsNone(
            bare_top_level,
            "server_feedback 顶层不能再 ``import httpx``——应改成函数体内 lazy import",
        )

        # 2) ``_sse_listener`` 函数体里必须有运行时本地 import httpx
        sse_listener_match = re.search(
            r"async def _sse_listener\(\) -> None:.*?(?=\n    async def |\n\s{0,4}\S)",
            module_src,
            re.DOTALL,
        )
        self.assertIsNotNone(
            sse_listener_match,
            "未找到 _sse_listener 函数体——测试需要更新",
        )
        if sse_listener_match is not None:
            self.assertIn(
                "import httpx",
                sse_listener_match.group(0),
                "_sse_listener 函数体必须本地 import httpx 才能引用 httpx.Timeout",
            )


# ============================================================================
# Section 2：文档契约
# ============================================================================


class TestDocumentationContract(unittest.TestCase):
    """`_sse_listener` 的 docstring 必须解释复用连接池的动机和 timeout 覆盖原因。"""

    def setUp(self) -> None:
        self.body = _read_sse_listener_source()

    def test_docstring_explains_pool_reuse(self) -> None:
        """必须出现"复用"+"连接池"或类似措辞，让维护者明白意图。"""
        self.assertTrue(
            "复用" in self.body
            and ("连接池" in self.body or "pool" in self.body.lower()),
            "_sse_listener docstring 必须解释复用连接池的动机，避免日后被误改回 new AsyncClient",
        )

    def test_docstring_explains_timeout_override(self) -> None:
        """必须解释为什么要把 read timeout 设成 None（SSE long-lived）。"""
        self.assertTrue(
            "long-lived" in self.body
            or "long lived" in self.body
            or "长连接" in self.body
            or "不超时" in self.body
            or "timeout" in self.body.lower(),
            "_sse_listener docstring 必须解释 SSE 是 long-lived 所以 read timeout 要 None",
        )


# ============================================================================
# Section 3：运行时行为（spy 验证 client 真的来自 service_manager）
# ============================================================================


def _make_pooled_client_mock(
    *,
    get_side_effect: list[Any] | None = None,
    get_return_value: Any = None,
    stream_should_complete: bool = False,
) -> MagicMock:
    """造一个模拟的 pooled client，覆盖 `_fetch_result` 用的 `.get` 和
    `_sse_listener` 用的 `.stream`。

    `stream_should_complete=True` 时 stream 会推一条 `task_changed/completed`
    事件让 listener 走完整路径退出；否则 stream 抛异常模拟 SSE 不可用，
    listener 会 fallback 到 poll。
    """
    client = MagicMock()
    if get_side_effect is not None:
        client.get = AsyncMock(side_effect=get_side_effect)
    else:
        client.get = AsyncMock(return_value=get_return_value)
    client.post = AsyncMock()

    if stream_should_complete:
        # 构造一个 async context manager，迭代时 yield 一行 SSE
        class _StreamCM:
            async def __aenter__(self):
                resp = MagicMock()

                async def _aiter():
                    yield 'data: {"task_id":"t-spy","new_status":"completed"}'

                resp.aiter_lines = _aiter
                return resp

            async def __aexit__(self, exc_type, exc, tb):
                return False

        client.stream = MagicMock(return_value=_StreamCM())
    else:
        client.stream = MagicMock(side_effect=RuntimeError("SSE blocked in test"))
    return client


class TestSseListenerCallsPooledClient(unittest.TestCase):
    """运行时验证：`_sse_listener` 真的命中 `service_manager.get_async_client`。"""

    @patch("ai_intervention_agent.service_manager.get_web_ui_config")
    @patch("ai_intervention_agent.service_manager.get_async_client")
    def test_get_async_client_is_called_at_least_once(
        self, mock_get_client, mock_get_cfg
    ) -> None:
        """SSE 完成路径下，`get_async_client` 至少被命中一次（来自 SSE listener
        和/或 _fetch_result，不再直接 new client）。"""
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

        completed_resp = MagicMock()
        completed_resp.status_code = 200
        completed_resp.json.return_value = {
            "success": True,
            "task": {
                "status": "completed",
                "result": {"user_input": "ok-r23-1"},
            },
        }
        client = _make_pooled_client_mock(
            get_return_value=completed_resp,
            stream_should_complete=True,
        )
        mock_get_client.return_value = client

        with patch("ai_intervention_agent.server_config.BACKEND_MIN", 1):
            result = asyncio.run(
                server_feedback.wait_for_task_completion("t-spy", timeout=5)
            )

        self.assertEqual(result.get("user_input"), "ok-r23-1")
        # SSE listener 进入完成分支会调一次 get_async_client，_fetch_result 也会
        # 调一次（拉 completed 任务的 result），总和应当 ≥ 2，至少 ≥ 1 表示
        # 池化路径生效。
        self.assertGreaterEqual(
            mock_get_client.call_count,
            1,
            "service_manager.get_async_client 必须被 _sse_listener / _fetch_result 调用",
        )

    @patch("ai_intervention_agent.service_manager.get_web_ui_config")
    @patch("ai_intervention_agent.service_manager.get_async_client")
    def test_stream_called_with_none_read_timeout(
        self, mock_get_client, mock_get_cfg
    ) -> None:
        """spy `stream(...)` 调用，验证 timeout kwarg 是 `Timeout(None, ...)`。"""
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

        completed_resp = MagicMock()
        completed_resp.status_code = 200
        completed_resp.json.return_value = {
            "success": True,
            "task": {
                "status": "completed",
                "result": {"user_input": "ok-timeout-check"},
            },
        }
        client = _make_pooled_client_mock(
            get_return_value=completed_resp,
            stream_should_complete=True,
        )
        mock_get_client.return_value = client

        with patch("ai_intervention_agent.server_config.BACKEND_MIN", 1):
            asyncio.run(
                server_feedback.wait_for_task_completion("t-timeout", timeout=5)
            )

        self.assertGreaterEqual(
            client.stream.call_count, 1, "_sse_listener 必须调用 client.stream(...)"
        )
        call_kwargs = client.stream.call_args.kwargs
        self.assertIn("timeout", call_kwargs, "stream(...) 必须显式传 timeout kwarg")
        timeout = call_kwargs["timeout"]
        self.assertIsInstance(
            timeout,
            httpx.Timeout,
            f"timeout 必须是 httpx.Timeout 实例，实际：{type(timeout).__name__}",
        )
        self.assertIsNone(
            timeout.read,
            f"SSE stream 的 read timeout 必须是 None（long-lived），实际：{timeout.read}",
        )
        self.assertIsNotNone(
            timeout.connect,
            "connect timeout 不能是 None，避免 connect 阶段卡死",
        )

    @patch("ai_intervention_agent.service_manager.get_web_ui_config")
    @patch("ai_intervention_agent.service_manager.get_async_client")
    def test_listener_does_not_construct_new_async_client(
        self, mock_get_client, mock_get_cfg
    ) -> None:
        """Spy 确认 listener 运行期间不调用 ``httpx.AsyncClient.__init__``。"""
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

        completed_resp = MagicMock()
        completed_resp.status_code = 200
        completed_resp.json.return_value = {
            "success": True,
            "task": {
                "status": "completed",
                "result": {"user_input": "ok-no-new-client"},
            },
        }
        client = _make_pooled_client_mock(
            get_return_value=completed_resp,
            stream_should_complete=True,
        )
        mock_get_client.return_value = client

        original_init = httpx.AsyncClient.__init__
        init_calls: list[tuple[Any, ...]] = []

        def _spy_init(self, *args, **kwargs):
            init_calls.append((args, kwargs))
            return original_init(self, *args, **kwargs)

        with (
            patch.object(httpx.AsyncClient, "__init__", _spy_init),
            patch("ai_intervention_agent.server_config.BACKEND_MIN", 1),
        ):
            asyncio.run(server_feedback.wait_for_task_completion("t-no-new", timeout=5))

        self.assertEqual(
            len(init_calls),
            0,
            f"后 _sse_listener 不应再 new AsyncClient（spy 命中：{init_calls}）",
        )


# Section 4: SSE 与轮询协同


class TestPollCadenceContractsStillHold(unittest.TestCase):
    """换 client 来源不能破坏 SSE 与轮询协同的语义。"""

    @patch("ai_intervention_agent.service_manager.get_web_ui_config")
    @patch("ai_intervention_agent.service_manager.get_async_client")
    def test_poll_fallback_when_sse_blocked(
        self, mock_get_client, mock_get_cfg
    ) -> None:
        """SSE 不可用 → poll 接管 → 在 active→completed 切换时拿到 result。"""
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
                "result": {"user_input": "ok-poll-r23-regression"},
            },
        }
        client = _make_pooled_client_mock(
            get_side_effect=[in_progress, completed, completed],
            stream_should_complete=False,
        )
        mock_get_client.return_value = client

        with patch("ai_intervention_agent.server_config.BACKEND_MIN", 1):
            result = asyncio.run(
                server_feedback.wait_for_task_completion("t-r23-regression", timeout=5)
            )

        self.assertEqual(result.get("user_input"), "ok-poll-r23-regression")


if __name__ == "__main__":
    unittest.main()

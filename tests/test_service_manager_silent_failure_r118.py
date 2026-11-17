"""``service_manager`` 中曾静默吞掉的异常路径须写 debug 日志，正常路径保持安静。

覆盖 ``_invalidate_runtime_caches_on_config_change`` 两段 lock/client 清理，以及
``cleanup_http_clients`` 同步 close。``_cleanup_process_resources`` 内层 ``pass`` 有意保留
（外层已有 ``logger.error``）。
"""

from __future__ import annotations

import logging
import unittest
from unittest.mock import MagicMock, patch

from ai_intervention_agent import service_manager


class TestInvalidateConfigCacheSegmentR118(unittest.TestCase):
    """``_config_cache_lock`` 段失败时的 debug 日志与异常隔离。"""

    def test_segment_1_silences_config_cache_lock_exception(self) -> None:
        """``_config_cache_lock`` 抛异常时，函数不能扩散到 ``ConfigManager``
        回调注册中心（其他回调还要继续跑）。
        """
        broken_lock = MagicMock()
        broken_lock.__enter__ = MagicMock(side_effect=RuntimeError("lock busted"))
        broken_lock.__exit__ = MagicMock(return_value=False)

        try:
            with patch.object(service_manager, "_config_cache_lock", broken_lock):
                service_manager._invalidate_runtime_caches_on_config_change()
        except Exception as exc:
            self.fail(
                f"invariant 破坏：_invalidate_runtime_caches_on_config_change "
                f"把 lock 异常扩散到了 ConfigManager 回调注册中心 "
                f"({type(exc).__name__}: {exc}) —— 会让其他 callback 跟着断"
            )

    def test_segment_1_emits_r118_debug_log(self) -> None:
        """异常路径须写 debug 日志：段名、异常类型与热重载失效提示。"""
        broken_lock = MagicMock()
        broken_lock.__enter__ = MagicMock(side_effect=ValueError("simulated"))
        broken_lock.__exit__ = MagicMock(return_value=False)

        with self.assertLogs(
            "ai_intervention_agent.service_manager", level="DEBUG"
        ) as cm:
            with patch.object(service_manager, "_config_cache_lock", broken_lock):
                service_manager._invalidate_runtime_caches_on_config_change()

        joined = "\n".join(cm.output)
        self.assertIn("_invalidate_runtime_caches_on_config_change", joined)
        self.assertIn(
            "_config_cache_lock 段失败",
            joined,
            f"日志应该指明哪一段失败: {joined!r}",
        )
        self.assertIn("ValueError", joined, f"日志应该包含异常类型: {joined!r}")


class TestInvalidateHttpClientSegmentR118(unittest.TestCase):
    """``_http_client_lock`` 段失败时的 debug 日志。"""

    def test_segment_2_silences_http_client_lock_exception(self) -> None:
        """``_http_client_lock`` 抛异常时，函数不能扩散给 ``ConfigManager``
        回调注册中心。
        """
        broken_lock = MagicMock()
        broken_lock.__enter__ = MagicMock(side_effect=RuntimeError("lock busted"))
        broken_lock.__exit__ = MagicMock(return_value=False)

        try:
            with patch.object(service_manager, "_http_client_lock", broken_lock):
                service_manager._invalidate_runtime_caches_on_config_change()
        except Exception as exc:
            self.fail(
                f"invariant 破坏：_invalidate_runtime_caches_on_config_change "
                f"把 http_client_lock 异常扩散到了上层 "
                f"({type(exc).__name__}: {exc})"
            )

    def test_segment_2_emits_r118_debug_log_with_resource_leak_warning(self) -> None:
        """异常路径须写 debug 日志，含"新请求可能仍走老 client"提示。"""
        broken_lock = MagicMock()
        broken_lock.__enter__ = MagicMock(side_effect=OSError("fd exhausted"))
        broken_lock.__exit__ = MagicMock(return_value=False)

        with self.assertLogs(
            "ai_intervention_agent.service_manager", level="DEBUG"
        ) as cm:
            with patch.object(service_manager, "_http_client_lock", broken_lock):
                service_manager._invalidate_runtime_caches_on_config_change()

        joined = "\n".join(cm.output)
        self.assertIn("_invalidate_runtime_caches_on_config_change", joined)
        self.assertIn(
            "_http_client_lock 段失败",
            joined,
            f"日志应该指明哪一段失败: {joined!r}",
        )
        self.assertIn(
            "新请求可能仍走老 client",
            joined,
            f"日志应该包含用户可见症状提示，便于反向排查: {joined!r}",
        )
        self.assertIn("OSError", joined, f"日志应该包含异常类型: {joined!r}")


class TestCleanupHttpClientsSilentFailureR118(unittest.TestCase):
    """守护 ``cleanup_http_clients()`` 在 ``_sync_client.close()`` 抛异常时
    emit ``debug`` 级日志，且不让异常扩散打断 async client 清理。
    """

    def setUp(self) -> None:
        # 备份全局 client 引用，测试结束后恢复，避免污染其他用例
        self._original_sync = service_manager._sync_client
        self._original_async = service_manager._async_client

    def tearDown(self) -> None:
        service_manager._sync_client = self._original_sync
        service_manager._async_client = self._original_async

    def test_close_exception_does_not_break_async_cleanup(self) -> None:
        """``_sync_client.close()`` 抛异常时，``cleanup_http_clients()`` 不能
        扩散；后面 ``_async_client`` 清理还要继续跑。
        """
        sync_mock = MagicMock()
        sync_mock.is_closed = False
        sync_mock.close = MagicMock(side_effect=RuntimeError("transport broken"))
        async_mock = MagicMock()
        async_mock.is_closed = False
        async_mock.aclose = MagicMock()

        service_manager._sync_client = sync_mock
        service_manager._async_client = async_mock

        try:
            service_manager.cleanup_http_clients()
        except Exception as exc:
            self.fail(
                f"invariant 破坏：cleanup_http_clients 把 _sync_client "
                f"异常扩散到 server.cleanup_services 上游 "
                f"({type(exc).__name__}: {exc})"
            )

        # async client 应该已经被设为 None（chain 没断）
        self.assertIsNone(
            service_manager._async_client,
            "invariant 破坏：sync close 失败后 async cleanup chain 也断了",
        )

    def test_close_exception_emits_r118_debug_log(self) -> None:
        """``_sync_client.close()`` 失败须写含 FD 泄漏提示的 debug 日志。"""
        sync_mock = MagicMock()
        sync_mock.is_closed = False
        sync_mock.close = MagicMock(side_effect=ConnectionError("pool corrupted"))
        service_manager._sync_client = sync_mock

        with self.assertLogs(
            "ai_intervention_agent.service_manager", level="DEBUG"
        ) as cm:
            service_manager.cleanup_http_clients()

        joined = "\n".join(cm.output)
        self.assertIn("cleanup_http_clients", joined)
        self.assertIn(
            "FD may leak",
            joined,
            f"日志应该包含 FD 泄漏症状提示: {joined!r}",
        )
        self.assertIn(
            "ConnectionError",
            joined,
            f"日志应该包含异常类型: {joined!r}",
        )

    def test_normal_close_does_not_emit_r118_log(self) -> None:
        """正常 close 路径不应产生上述 debug 日志。"""
        sync_mock = MagicMock()
        sync_mock.is_closed = False
        sync_mock.close = MagicMock()  # 默认不抛异常
        service_manager._sync_client = sync_mock

        log_handler_records: list[logging.LogRecord] = []

        class _CaptureHandler(logging.Handler):
            def emit(self, record: logging.LogRecord) -> None:
                log_handler_records.append(record)

        logger_obj = logging.getLogger("ai_intervention_agent.service_manager")
        handler = _CaptureHandler(level=logging.DEBUG)
        logger_obj.addHandler(handler)
        logger_obj.setLevel(logging.DEBUG)
        try:
            service_manager.cleanup_http_clients()
        finally:
            logger_obj.removeHandler(handler)

        noisy = [
            r
            for r in log_handler_records
            if "cleanup_http_clients _sync_client.close() raised" in r.getMessage()
        ]
        self.assertEqual(
            noisy,
            [],
            f"正常 close 路径不应产生 cleanup close 异常 DEBUG: "
            f"{[r.getMessage() for r in noisy]!r}",
        )


class TestR118DocumentationContract(unittest.TestCase):
    """守护 ``service_manager`` 三处静默失败的 debug 日志仍在源码中。"""

    def test_logger_debug_calls_present(self) -> None:
        """三个修复点必须都有 logger.debug 调用，不能回到 ``pass``。"""
        from pathlib import Path

        path = (
            Path(__file__).resolve().parent.parent
            / "src"
            / "ai_intervention_agent"
            / "service_manager.py"
        )
        content = path.read_text(encoding="utf-8")

        # 三个修复点的 debug log 标识字符串
        markers = [
            "_config_cache_lock 段失败",
            "_http_client_lock 段失败",
            "FD may leak",
        ]
        for marker in markers:
            with self.subTest(marker=marker):
                self.assertIn(
                    marker,
                    content,
                    f"修复点 marker 缺失: {marker!r}（"
                    "可能被回退到 except Exception: pass）",
                )


if __name__ == "__main__":
    unittest.main()

"""``server_info_resource`` 的 ``runtime`` 块字段与类型。

除 ``python_version``、``python_executable``、``platform`` 外，还有
``python_implementation``、``started_at_unix``、``uptime_seconds``。字段来自
stdlib；整块失败时写 ``error`` 而不影响其他块。

``process_meta.PROCESS_STARTED_AT_UNIX`` 为进程启动时戳，供 Web UI 子进程 health
读取。
"""

from __future__ import annotations

import time
import unittest
from typing import cast

import ai_intervention_agent.server as server
from ai_intervention_agent import process_meta


class TestRuntimeBlockShape(unittest.TestCase):
    def test_runtime_key_present(self) -> None:
        info = cast(dict, server.server_info_resource())
        self.assertIn("runtime", info)
        self.assertIsInstance(info["runtime"], dict)

    def test_runtime_has_r44_legacy_fields(self) -> None:
        """legacy runtime 字段仍在。"""
        info = cast(dict, server.server_info_resource())
        rt = cast(dict, info["runtime"])
        for key in ("python_version", "python_executable", "platform"):
            self.assertIn(key, rt, f"老字段 {key} 应保留")

    def test_runtime_has_r62_new_fields(self) -> None:
        info = cast(dict, server.server_info_resource())
        rt = cast(dict, info["runtime"])
        for key in ("python_implementation", "started_at_unix", "uptime_seconds"):
            self.assertIn(key, rt, f"新字段缺失：{key}")


class TestRuntimeFieldFormats(unittest.TestCase):
    def test_python_implementation_is_known_string(self) -> None:
        info = cast(dict, server.server_info_resource())
        rt = cast(dict, info["runtime"])
        impl = rt["python_implementation"]
        self.assertIsInstance(impl, str)
        # 不强校验是 CPython（PyPy/Jython 等也合法），只断言非空字符串
        self.assertTrue(len(impl) > 0)
        # 通常是已知集合之一
        known = {"CPython", "PyPy", "Jython", "IronPython", "GraalVM"}
        self.assertIn(impl, known, f"python_implementation 取到了非常规值: {impl!r}")

    def test_started_at_unix_is_float(self) -> None:
        info = cast(dict, server.server_info_resource())
        rt = cast(dict, info["runtime"])
        ts = rt["started_at_unix"]
        self.assertIsInstance(ts, float)
        self.assertGreater(ts, 0.0)

    def test_uptime_seconds_is_float(self) -> None:
        info = cast(dict, server.server_info_resource())
        rt = cast(dict, info["runtime"])
        u = rt["uptime_seconds"]
        self.assertIsInstance(u, float)


class TestUptimeSemantics(unittest.TestCase):
    def test_started_at_unix_is_module_level_constant(self) -> None:
        info1 = cast(dict, server.server_info_resource())
        rt1 = cast(dict, info1["runtime"])
        time.sleep(0.05)
        info2 = cast(dict, server.server_info_resource())
        rt2 = cast(dict, info2["runtime"])
        self.assertEqual(
            rt1["started_at_unix"],
            rt2["started_at_unix"],
            "PROCESS_STARTED_AT_UNIX 应该在整个进程生命周期内不变",
        )

    def test_uptime_seconds_grows_monotonically(self) -> None:
        info1 = cast(dict, server.server_info_resource())
        rt1 = cast(dict, info1["runtime"])
        u1 = float(rt1["uptime_seconds"])
        time.sleep(0.05)
        info2 = cast(dict, server.server_info_resource())
        rt2 = cast(dict, info2["runtime"])
        u2 = float(rt2["uptime_seconds"])
        self.assertGreater(u2, u1, "uptime 在两次调用间应当严格递增")

    def test_uptime_is_non_negative(self) -> None:
        info = cast(dict, server.server_info_resource())
        rt = cast(dict, info["runtime"])
        self.assertGreaterEqual(float(rt["uptime_seconds"]), 0.0)

    def test_uptime_close_to_now_minus_started(self) -> None:
        info = cast(dict, server.server_info_resource())
        rt = cast(dict, info["runtime"])
        expected = time.time() - float(rt["started_at_unix"])
        diff = abs(float(rt["uptime_seconds"]) - expected)
        # uptime 在 server_info_resource 内部计算，到测试这里取 time.time()
        # 中间最多差 100 ms（系统调度抖动也算上）
        self.assertLess(diff, 0.5, f"uptime 偏离当前差额过大：diff={diff:.3f}s")


class TestRuntimeBlockDoesNotBreakOtherBlocks(unittest.TestCase):
    """新增字段不应影响其他块（process / fastmcp / web_ui）的存在。"""

    def test_other_blocks_still_present(self) -> None:
        info = cast(dict, server.server_info_resource())
        for k in ("name", "process", "runtime", "fastmcp", "web_ui"):
            self.assertIn(k, info, f"顶层缺 {k}")


class TestModuleLevelConstant(unittest.TestCase):
    def test_constant_exists(self) -> None:
        self.assertTrue(hasattr(process_meta, "PROCESS_STARTED_AT_UNIX"))

    def test_constant_is_float(self) -> None:
        self.assertIsInstance(process_meta.PROCESS_STARTED_AT_UNIX, float)

    def test_constant_is_close_to_now_at_module_level(self) -> None:
        # 测试时刻与 module load 时刻可能差几秒（pytest collection 时长），
        # 但不应该超过 24h（即时戳本身合法）
        delta = time.time() - process_meta.PROCESS_STARTED_AT_UNIX
        self.assertGreater(delta, -1.0)  # 启动不应在未来
        self.assertLess(delta, 86400.0)  # < 1 天


if __name__ == "__main__":
    unittest.main()

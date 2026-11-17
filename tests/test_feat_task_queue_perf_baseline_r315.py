"""``task_queue.py`` 顶部四个 lifecycle 常量 perf baseline。

``_PROMPT_WARN_BYTES``（6 MB）、``_PROMPT_REJECT_BYTES``（10 MB）、
``_LOCK_WATCHDOG_TIMEOUT_S``（30.0）、``_LOCK_WATCHDOG_SCAN_INTERVAL_S``
（5.0）。字面量、类型、reject>warn、``N * 1024 * 1024`` 写法、
watchdog 使用率与源码 docstring 均锁定，防止静默退化。
"""

from __future__ import annotations

import re
import unittest
from pathlib import Path

REPO_ROOT = Path(__file__).resolve().parent.parent
SRC_PY = REPO_ROOT / "src" / "ai_intervention_agent" / "task_queue.py"


# Expected baseline values
EXPECTED_PROMPT_WARN_BYTES = 6 * 1024 * 1024  # 6 MB
EXPECTED_PROMPT_REJECT_BYTES = 10 * 1024 * 1024  # 10 MB
EXPECTED_LOCK_WATCHDOG_TIMEOUT_S = 30.0
EXPECTED_LOCK_WATCHDOG_SCAN_INTERVAL_S = 5.0


def _read(p: Path) -> str:
    return p.read_text(encoding="utf-8")


# Layer 1: 四个字面量


class TestPromptSizeGuardConstants(unittest.TestCase):
    """prompt 体积 warn / reject 常量。"""

    @classmethod
    def setUpClass(cls) -> None:
        cls.src = _read(SRC_PY)

    def test_prompt_warn_bytes_constant_exists(self) -> None:
        """``_PROMPT_WARN_BYTES`` 为 ``int``，值 6 MB。"""
        m = re.search(
            r"^_PROMPT_WARN_BYTES\s*:\s*int\s*=\s*(\d+)\s*\*\s*1024\s*\*\s*1024\b",
            self.src,
            re.MULTILINE,
        )
        self.assertIsNotNone(
            m,
            "必须有 ``_PROMPT_WARN_BYTES: int = N * 1024 * 1024`` 形式声明",
        )
        assert m is not None
        mb_value = int(m.group(1))
        self.assertEqual(
            mb_value * 1024 * 1024,
            EXPECTED_PROMPT_WARN_BYTES,
            f"_PROMPT_WARN_BYTES 必须 = 6 MB, 实际 {mb_value} MB",
        )

    def test_prompt_reject_bytes_constant_exists(self) -> None:
        """``_PROMPT_REJECT_BYTES`` 为 ``int``，值 10 MB。"""
        m = re.search(
            r"^_PROMPT_REJECT_BYTES\s*:\s*int\s*=\s*(\d+)\s*\*\s*1024\s*\*\s*1024\b",
            self.src,
            re.MULTILINE,
        )
        self.assertIsNotNone(
            m,
            "必须有 ``_PROMPT_REJECT_BYTES: int = N * 1024 * 1024`` 形式声明",
        )
        assert m is not None
        mb_value = int(m.group(1))
        self.assertEqual(
            mb_value * 1024 * 1024,
            EXPECTED_PROMPT_REJECT_BYTES,
            f"_PROMPT_REJECT_BYTES 必须 = 10 MB, 实际 {mb_value} MB",
        )

    def test_reject_must_be_greater_than_warn(self) -> None:
        """reject 阈值必须大于 warn 阈值。"""
        warn_m = re.search(
            r"_PROMPT_WARN_BYTES\s*:\s*int\s*=\s*(\d+)\s*\*\s*1024\s*\*\s*1024",
            self.src,
        )
        reject_m = re.search(
            r"_PROMPT_REJECT_BYTES\s*:\s*int\s*=\s*(\d+)\s*\*\s*1024\s*\*\s*1024",
            self.src,
        )
        assert warn_m is not None and reject_m is not None
        warn_mb = int(warn_m.group(1))
        reject_mb = int(reject_m.group(1))
        self.assertGreater(
            reject_mb,
            warn_mb,
            f"meta-lint: REJECT ({reject_mb} MB) 必须 > WARN ({warn_mb} MB), "
            f"否则 reject 在 warn 之前触发，warn 永远不会发出 → 静默截断",
        )

    def test_prompt_size_uses_kb_mb_form_not_hard_literal(self) -> None:
        """必须用 ``N * 1024 * 1024`` 写法，不得写成裸字节数。"""
        # 测试两个常量都不能是单纯数字字面量 (e.g. = 6291456)
        for name in ("_PROMPT_WARN_BYTES", "_PROMPT_REJECT_BYTES"):
            with self.subTest(constant=name):
                # 反断言：不能匹配纯数字（没有 * 1024 * 1024）
                hard_literal_match = re.search(
                    rf"^{re.escape(name)}\s*:\s*int\s*=\s*(\d+)\s*(?:#|$)",
                    self.src,
                    re.MULTILINE,
                )
                self.assertIsNone(
                    hard_literal_match,
                    f"meta-lint: {name} 不能是 hard literal (要用 N*1024*1024 保留 MB 单位语义)",
                )


class TestLockWatchdogConstants(unittest.TestCase):
    """写锁 watchdog 超时与扫描间隔常量。"""

    @classmethod
    def setUpClass(cls) -> None:
        cls.src = _read(SRC_PY)

    def test_lock_watchdog_timeout_constant_exists(self) -> None:
        """``_LOCK_WATCHDOG_TIMEOUT_S: float = 30.0``。"""
        m = re.search(
            r"^_LOCK_WATCHDOG_TIMEOUT_S\s*:\s*float\s*=\s*([\d.]+)",
            self.src,
            re.MULTILINE,
        )
        self.assertIsNotNone(m, "必须有 ``_LOCK_WATCHDOG_TIMEOUT_S: float = ...``")
        assert m is not None
        value = float(m.group(1))
        self.assertEqual(
            value,
            EXPECTED_LOCK_WATCHDOG_TIMEOUT_S,
            f"_LOCK_WATCHDOG_TIMEOUT_S 必须 = 30.0, 实际 {value}",
        )

    def test_lock_watchdog_scan_interval_constant_exists(self) -> None:
        """``_LOCK_WATCHDOG_SCAN_INTERVAL_S: float = 5.0``。"""
        m = re.search(
            r"^_LOCK_WATCHDOG_SCAN_INTERVAL_S\s*:\s*float\s*=\s*([\d.]+)",
            self.src,
            re.MULTILINE,
        )
        self.assertIsNotNone(
            m, "必须有 ``_LOCK_WATCHDOG_SCAN_INTERVAL_S: float = ...``"
        )
        assert m is not None
        value = float(m.group(1))
        self.assertEqual(
            value,
            EXPECTED_LOCK_WATCHDOG_SCAN_INTERVAL_S,
            f"_LOCK_WATCHDOG_SCAN_INTERVAL_S 必须 = 5.0, 实际 {value}",
        )

    def test_scan_interval_supports_at_least_5_checks_per_timeout(self) -> None:
        """TIMEOUT / SCAN_INTERVAL 至少 5，保证超时周期内多次扫描。"""
        timeout_m = re.search(
            r"_LOCK_WATCHDOG_TIMEOUT_S\s*:\s*float\s*=\s*([\d.]+)", self.src
        )
        interval_m = re.search(
            r"_LOCK_WATCHDOG_SCAN_INTERVAL_S\s*:\s*float\s*=\s*([\d.]+)", self.src
        )
        assert timeout_m is not None and interval_m is not None
        ratio = float(timeout_m.group(1)) / float(interval_m.group(1))
        self.assertGreaterEqual(
            ratio,
            5.0,
            f"meta-lint: TIMEOUT/INTERVAL = {ratio} < 5, "
            f"扫描频次不够 (理想 >= 5, 实际 {ratio:.1f}); 死锁最坏延迟检测 = TIMEOUT+INTERVAL",
        )

    def test_constants_actually_consumed_by_watchdog_code(self) -> None:
        """两个 watchdog 常量须在源码中除定义外至少再引用一次。"""
        # _LOCK_WATCHDOG_TIMEOUT_S 必须出现至少 2 次（定义 + 使用）
        timeout_count = len(re.findall(r"_LOCK_WATCHDOG_TIMEOUT_S\b", self.src))
        self.assertGreater(
            timeout_count,
            1,
            f"_LOCK_WATCHDOG_TIMEOUT_S 必须被实际使用，出现 {timeout_count} 次",
        )
        interval_count = len(re.findall(r"_LOCK_WATCHDOG_SCAN_INTERVAL_S\b", self.src))
        self.assertGreater(
            interval_count,
            1,
            f"_LOCK_WATCHDOG_SCAN_INTERVAL_S 必须被实际使用，出现 {interval_count} 次",
        )


# Layer 2: 常量 docstring


class TestPerfBaselineConstantsHaveDocumentation(unittest.TestCase):
    """四个常量声明后须跟非空 docstring。"""

    @classmethod
    def setUpClass(cls) -> None:
        cls.src = _read(SRC_PY)

    def _extract_const_following_docstring(self, const_name: str) -> str:
        """提取紧跟在常量声明后的 docstring（Python 模块级常量惯用形式）。"""
        # 匹配：const_name : type = value\n"""docstring"""
        # 或者：const_name : type = value\n"""docstring..."""
        pattern = re.compile(
            rf"^{re.escape(const_name)}\s*:\s*\w+\s*=\s*[^\n]+\n\s*\"\"\"([\s\S]*?)\"\"\"",
            re.MULTILINE,
        )
        m = pattern.search(self.src)
        return m.group(1).strip() if m else ""

    def test_prompt_warn_bytes_has_docstring(self) -> None:
        """``_PROMPT_WARN_BYTES`` 须有说明 6 MB 依据的 docstring。"""
        doc = self._extract_const_following_docstring("_PROMPT_WARN_BYTES")
        self.assertTrue(
            doc,
            "_PROMPT_WARN_BYTES 必须紧跟 docstring 解释设计依据",
        )
        self.assertGreater(
            len(doc),
            30,
            f"_PROMPT_WARN_BYTES docstring 太短 ({len(doc)} 字符), 缺乏设计依据",
        )

    def test_prompt_reject_bytes_has_docstring(self) -> None:
        """``_PROMPT_REJECT_BYTES`` 须有 docstring。"""
        doc = self._extract_const_following_docstring("_PROMPT_REJECT_BYTES")
        self.assertTrue(
            doc,
            "_PROMPT_REJECT_BYTES 必须紧跟 docstring 解释设计依据",
        )

    def test_lock_watchdog_timeout_has_docstring(self) -> None:
        """``_LOCK_WATCHDOG_TIMEOUT_S`` 须有 docstring。"""
        doc = self._extract_const_following_docstring("_LOCK_WATCHDOG_TIMEOUT_S")
        self.assertTrue(
            doc,
            "_LOCK_WATCHDOG_TIMEOUT_S 必须紧跟 docstring",
        )

    def test_lock_watchdog_scan_interval_has_docstring(self) -> None:
        """``_LOCK_WATCHDOG_SCAN_INTERVAL_S`` 须有 docstring。"""
        doc = self._extract_const_following_docstring("_LOCK_WATCHDOG_SCAN_INTERVAL_S")
        self.assertTrue(
            doc,
            "_LOCK_WATCHDOG_SCAN_INTERVAL_S 必须紧跟 docstring",
        )


if __name__ == "__main__":
    unittest.main()

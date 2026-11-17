"""countdown 路径 DOM 引用缓存（``multi_task.js``）。

``tickTaskCountdown`` 与 ``forceUpdateAllTaskCountdowns`` 每秒每 task
若内联 ``getElementById`` / ``querySelector`` 会做 3N 次查找。

实现用 ``_getOrCacheCountdownDom`` 把 ring / circle / numberSpan 挂在
``entry._domCache``；``document.contains`` 丢弃 SSE 重渲染后的 stale ref。

测试锁：helper 存在、三 ref 缓存、两条热路径都走 helper、不得回退内联查找。
"""

from __future__ import annotations

import re
import unittest
from pathlib import Path

JS_PATH = (
    Path(__file__).resolve().parent.parent
    / "src"
    / "ai_intervention_agent"
    / "static"
    / "js"
    / "multi_task.js"
)


class TestCountdownDomCacheR266(unittest.TestCase):
    """1Hz countdown 路径的 DOM ref 缓存契约。"""

    @classmethod
    def setUpClass(cls) -> None:
        cls.js = JS_PATH.read_text(encoding="utf-8")

    def test_helper_function_exists(self) -> None:
        """`_getOrCacheCountdownDom` helper 必须存在."""
        self.assertRegex(
            self.js,
            r"function\s+_getOrCacheCountdownDom\s*\(\s*tid\s*,\s*entry\s*\)",
            "perf cache helper 缺失：必须有 _getOrCacheCountdownDom(tid, entry)",
        )

    def test_helper_uses_document_contains_to_detect_stale(self) -> None:
        """helper 必须用 `document.contains(cache.ring)` 检测脱离 DOM 的
        旧 cache：SSE 重渲染 / incremental tab rebuild 会替换 .task-tab
        节点，盲 reuse stale ref 会 silent fail（setAttribute 不报错但用户
        看不到效果）。"""
        helper_match = re.search(
            r"function\s+_getOrCacheCountdownDom[\s\S]*?(?=\nfunction\s+)",
            self.js,
        )
        self.assertIsNotNone(helper_match, "找不到 _getOrCacheCountdownDom 函数体")
        assert helper_match is not None
        body = helper_match.group(0)
        self.assertRegex(
            body,
            r"document\.contains\(\s*cache\.ring\s*\)",
            "helper 缺 document.contains(cache.ring) stale detection",
        )

    def test_helper_caches_three_refs(self) -> None:
        """helper 必须 cache 三个 DOM refs：ring / circle / numberSpan."""
        helper_match = re.search(
            r"function\s+_getOrCacheCountdownDom[\s\S]*?(?=\nfunction\s+)",
            self.js,
        )
        self.assertIsNotNone(helper_match, "找不到 _getOrCacheCountdownDom 函数体")
        assert helper_match is not None
        body = helper_match.group(0)
        self.assertIn(
            "ring:",
            body,
            "helper 必须 cache `ring` ref",
        )
        self.assertIn(
            "circle:",
            body,
            "helper 必须 cache `circle` ref（querySelector('circle')）",
        )
        self.assertIn(
            "numberSpan:",
            body,
            "helper 必须 cache `numberSpan` ref（querySelector('.countdown-number')）",
        )

    def test_helper_stores_cache_on_entry(self) -> None:
        """cache 必须挂在 `entry._domCache` 上（每个 task 的 countdown entry
        持有自己的 cache，task 退场时 cache 跟着 GC 不需要额外清理）。"""
        helper_match = re.search(
            r"function\s+_getOrCacheCountdownDom[\s\S]*?(?=\nfunction\s+)",
            self.js,
        )
        self.assertIsNotNone(helper_match, "找不到 _getOrCacheCountdownDom 函数体")
        assert helper_match is not None
        body = helper_match.group(0)
        self.assertRegex(
            body,
            r"entry\._domCache\s*=\s*cache",
            "helper 必须把 cache 挂在 entry._domCache 上",
        )

    def test_force_update_all_uses_cache_helper(self) -> None:
        """`forceUpdateAllTaskCountdowns` 必须经由 helper，不能 inline 写
        getElementById/querySelector（否则又退化到 1Hz × N 反复查找）。"""
        body_match = re.search(
            r"function\s+forceUpdateAllTaskCountdowns[\s\S]*?(?=\nif\s*\(typeof|\nfunction\s+)",
            self.js,
        )
        self.assertIsNotNone(body_match, "找不到 forceUpdateAllTaskCountdowns 函数体")
        assert body_match is not None
        body = body_match.group(0)
        self.assertIn(
            "_getOrCacheCountdownDom(tid, entry)",
            body,
            "forceUpdateAllTaskCountdowns 必须 _getOrCacheCountdownDom(tid, entry)",
        )
        # 反向锁：不能再 inline 写 getElementById(`countdown-${tid}`)
        self.assertNotRegex(
            body,
            r"document\.getElementById\(`countdown-\$\{tid\}`\)",
            "forceUpdateAllTaskCountdowns 不应再 inline getElementById"
            "（应走 _getOrCacheCountdownDom 缓存路径）",
        )

    def test_tick_task_countdown_uses_cache(self) -> None:
        """`tickTaskCountdown` 内共享 ticker body 必须经由 helper（每秒
        N 次的最热路径，不走 cache = 直接 perf regression）。"""
        # 抓 tickTaskCountdown 整段
        body_match = re.search(
            r"function\s+tickTaskCountdown[\s\S]*?(?=\nfunction\s+)",
            self.js,
        )
        self.assertIsNotNone(body_match, "找不到 tickTaskCountdown 函数体")
        assert body_match is not None
        body = body_match.group(0)
        self.assertIn(
            "_getOrCacheCountdownDom(taskId, entry)",
            body,
            "tickTaskCountdown body 必须 _getOrCacheCountdownDom(taskId, entry)",
        )
        # 反向锁：不能再 inline getElementById(`countdown-${taskId}`)
        self.assertNotRegex(
            body,
            r"document\.getElementById\(`countdown-\$\{taskId\}`\)",
            "tickTaskCountdown 不应再 inline getElementById"
            "（应走 _getOrCacheCountdownDom 缓存路径）",
        )


if __name__ == "__main__":
    unittest.main()

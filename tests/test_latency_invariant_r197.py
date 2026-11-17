"""``_send_single_notification`` 内 ms 累计与秒级 histogram 须对同一 sample 一致。

同一 ``_stats_lock`` 内：``latency_ms_total``/``latency_ms_count`` 与
``_record_provider_latency_bucket(..., latency_ms / 1000.0)``。count 与 sum 须互相对齐
（float 容差 1e-9）。拆锁或只跑一路会使 dashboard 平均与 histogram 偏离。

覆盖：数学一致、provider 隔离、源码 AST（同 lock、顺序、单位）、边界样本。
"""

from __future__ import annotations

import re
import sys
import unittest
from pathlib import Path

REPO_ROOT = Path(__file__).resolve().parent.parent
if str(REPO_ROOT) not in sys.path:
    sys.path.insert(0, str(REPO_ROOT))

from ai_intervention_agent import notification_manager as nm_module
from ai_intervention_agent.notification_manager import notification_manager

# 容忍 float 累加误差：1e-9 远低于任何 dashboard / SLO 精度需求，
# 但又能 catch 真正的 "两条 path 喂了不同 sample" 错误。
_FLOAT_EPS = 1e-9


def _reset_provider_histograms() -> None:
    """重置 NotificationManager 单例的 provider latency histograms。"""
    with notification_manager._stats_lock:
        notification_manager._provider_latency_histograms.clear()


def _reset_provider_stats(provider_name: str) -> None:
    """重置某 provider 的 ``latency_ms_total`` / ``latency_ms_count``。"""
    with notification_manager._stats_lock:
        providers = notification_manager._stats.setdefault("providers", {})
        providers[provider_name] = {
            "attempts": 0,
            "success": 0,
            "failure": 0,
            "last_success_at": None,
            "last_failure_at": None,
            "last_error": None,
            "last_latency_ms": None,
            "latency_ms_total": 0,
            "latency_ms_count": 0,
            "success_streak": 0,
            "failure_streak": 0,
        }


def _feed_sample(provider_name: str, latency_ms: int) -> None:
    """对 ms 累计与 histogram 喂同一 sample（模拟 ``_send_single_notification`` 顺序）。"""
    with notification_manager._stats_lock:
        providers = notification_manager._stats.setdefault("providers", {})
        stats = providers.setdefault(
            provider_name,
            {
                "attempts": 0,
                "success": 0,
                "failure": 0,
                "last_latency_ms": None,
                "latency_ms_total": 0,
                "latency_ms_count": 0,
            },
        )
        stats["last_latency_ms"] = latency_ms
        stats["latency_ms_total"] = int(stats.get("latency_ms_total", 0) or 0) + int(
            latency_ms
        )
        stats["latency_ms_count"] = int(stats.get("latency_ms_count", 0) or 0) + 1
        notification_manager._record_provider_latency_bucket(
            provider_name, latency_ms / 1000.0
        )


def _stats_sum_seconds(provider_name: str) -> float:
    """读取 ``latency_ms_total`` 并换算为秒。"""
    with notification_manager._stats_lock:
        providers = notification_manager._stats.get("providers", {})
        return int(providers.get(provider_name, {}).get("latency_ms_total", 0)) / 1000.0


def _stats_count(provider_name: str) -> int:
    """读取 ``latency_ms_count``。"""
    with notification_manager._stats_lock:
        providers = notification_manager._stats.get("providers", {})
        return int(providers.get(provider_name, {}).get("latency_ms_count", 0))


# ---------------------------------------------------------------------------
# 1. Math invariant: count / sum 同步
# ---------------------------------------------------------------------------


class TestLatencyStatsInvariantMath(unittest.TestCase):
    """同一 sample 后 ms 累计与 histogram running totals 一致。"""

    def setUp(self) -> None:
        _reset_provider_histograms()
        _reset_provider_stats("bark")

    def tearDown(self) -> None:
        _reset_provider_histograms()
        _reset_provider_stats("bark")

    def test_single_sample_invariant(self) -> None:
        """单次 sample 后两路 count == 1, sum 一致。"""
        _feed_sample("bark", 250)
        stats_sum = _stats_sum_seconds("bark")
        stats_cnt = _stats_count("bark")
        snap = notification_manager.get_provider_latency_histograms_snapshot()
        bark_hist = snap["bark"]
        self.assertEqual(
            stats_cnt, bark_hist["count"], "count divergence after 1 sample"
        )
        self.assertAlmostEqual(
            stats_sum,
            bark_hist["sum_seconds"],
            delta=_FLOAT_EPS,
            msg="sum_seconds divergence after 1 sample",
        )

    def test_multiple_samples_invariant(self) -> None:
        """N 次 sample 累加后两路仍然一致。"""
        samples = [50, 100, 250, 500, 1000, 2000, 5000]
        for ms in samples:
            _feed_sample("bark", ms)
        stats_sum = _stats_sum_seconds("bark")
        stats_cnt = _stats_count("bark")
        snap = notification_manager.get_provider_latency_histograms_snapshot()
        bark_hist = snap["bark"]
        self.assertEqual(stats_cnt, len(samples), "count != N")
        self.assertEqual(
            stats_cnt, bark_hist["count"], "count divergence after N samples"
        )
        # 理论 sum: sum(samples) / 1000
        expected = sum(samples) / 1000.0
        self.assertAlmostEqual(stats_sum, expected, delta=_FLOAT_EPS)
        self.assertAlmostEqual(bark_hist["sum_seconds"], expected, delta=_FLOAT_EPS)
        # 互相一致
        self.assertAlmostEqual(
            stats_sum,
            bark_hist["sum_seconds"],
            delta=_FLOAT_EPS,
            msg="ms 累计 sum 与 histogram sum_seconds 不一致",
        )

    def test_int_to_float_unit_conversion_invariant(self) -> None:
        """int ms 累计与 float 秒 histogram 的单位换算须不丢精度（用 1000 倍数 sample）。"""
        for ms in (1000, 2000, 5000, 10000):
            _feed_sample("bark", ms)
        stats_sum = _stats_sum_seconds("bark")
        snap = notification_manager.get_provider_latency_histograms_snapshot()
        bark_hist_sum = snap["bark"]["sum_seconds"]
        # 1000 倍数 sample 单位换算精确无误差
        self.assertEqual(
            stats_sum,
            bark_hist_sum,
            "1000-multiple ms samples should be exactly equal after /1000 conversion",
        )


# ---------------------------------------------------------------------------
# 2. Multi-provider isolation
# ---------------------------------------------------------------------------


class TestLatencyStatsMultiProviderIsolation(unittest.TestCase):
    """provider A 的 sample 不污染 provider B 的 stats。"""

    def setUp(self) -> None:
        _reset_provider_histograms()
        _reset_provider_stats("bark")
        _reset_provider_stats("pushover")

    def tearDown(self) -> None:
        _reset_provider_histograms()

    def test_separate_providers_track_independently(self) -> None:
        for ms in (100, 200, 300):
            _feed_sample("bark", ms)
        for ms in (1000, 2000):
            _feed_sample("pushover", ms)
        # ms totals
        self.assertEqual(_stats_count("bark"), 3)
        self.assertEqual(_stats_count("pushover"), 2)
        self.assertAlmostEqual(_stats_sum_seconds("bark"), 0.6, delta=_FLOAT_EPS)
        self.assertAlmostEqual(_stats_sum_seconds("pushover"), 3.0, delta=_FLOAT_EPS)
        # histogram
        snap = notification_manager.get_provider_latency_histograms_snapshot()
        self.assertEqual(snap["bark"]["count"], 3)
        self.assertEqual(snap["pushover"]["count"], 2)
        self.assertAlmostEqual(snap["bark"]["sum_seconds"], 0.6, delta=_FLOAT_EPS)
        self.assertAlmostEqual(snap["pushover"]["sum_seconds"], 3.0, delta=_FLOAT_EPS)

    def test_cross_invariant_holds_per_provider(self) -> None:
        """同一 provider 内两路一致，不同 provider 互不影响。"""
        _feed_sample("bark", 500)
        _feed_sample("pushover", 1500)
        snap = notification_manager.get_provider_latency_histograms_snapshot()
        # bark invariant
        self.assertAlmostEqual(
            _stats_sum_seconds("bark"),
            snap["bark"]["sum_seconds"],
            delta=_FLOAT_EPS,
        )
        self.assertEqual(_stats_count("bark"), snap["bark"]["count"])
        # pushover invariant
        self.assertAlmostEqual(
            _stats_sum_seconds("pushover"),
            snap["pushover"]["sum_seconds"],
            delta=_FLOAT_EPS,
        )
        self.assertEqual(_stats_count("pushover"), snap["pushover"]["count"])


# ---------------------------------------------------------------------------
# 3. Source-level AST guard: 两条 path 必须在同一 lock 块、紧邻
# ---------------------------------------------------------------------------


class TestSourceLevelLatencyPathColocation(unittest.TestCase):
    """源码 AST：ms 累计与 ``_record_provider_latency_bucket`` 须在同一
    ``_stats_lock`` 块内且顺序相邻。仅靠 runtime 测单路计数无法发现拆锁或
    条件跳过导致的 dashboard/histogram 漂移。"""

    def setUp(self) -> None:
        self.src = Path(nm_module.__file__).read_text(encoding="utf-8")

    def test_latency_ms_total_and_histogram_call_in_same_lock_block(self) -> None:
        """从 ``with self._stats_lock`` 出现到下一个 ``with self._stats_lock``
        / 函数结束之间，``latency_ms_total`` 增量 和
        ``_record_provider_latency_bucket`` 调用都必须在内。"""
        # 找到 _send_single_notification 函数体
        match = re.search(
            r"def _send_single_notification\(.*?\n(.*?)(?=\n    def [^_]|\nclass )",
            self.src,
            re.DOTALL,
        )
        self.assertIsNotNone(
            match, "couldn't isolate _send_single_notification body in source"
        )
        assert match is not None  # ty narrow: 上一行 assertIsNotNone 已挡 None
        body = match.group(1)
        # 找到第一个 latency 记录的 `with self._stats_lock:` 块
        # (函数内可能有多个 lock 区段)
        lock_iter = list(re.finditer(r"with self\._stats_lock:\s*\n", body))
        self.assertGreater(
            len(lock_iter), 0, "no _stats_lock acquired in _send_single_notification"
        )
        # 须有至少一个 lock 块同时包含两个 mutation
        found_pair = False
        for i, m in enumerate(lock_iter):
            block_start = m.end()
            block_end = (
                lock_iter[i + 1].start() if i + 1 < len(lock_iter) else len(body)
            )
            block = body[block_start:block_end]
            has_stats_total = "latency_ms_total" in block and "+=" in block.replace(
                "+ int", "+ "
            )
            # 兼容现写法 stats["latency_ms_total"] = ... + int(latency_ms)
            has_stats_total = has_stats_total or (
                "latency_ms_total" in block and "int(latency_ms)" in block
            )
            has_histogram = "_record_provider_latency_bucket" in block
            if has_stats_total and has_histogram:
                found_pair = True
                # histogram 调用须在 ms 自增之后
                stats_idx = block.find("latency_ms_total")
                bark_hist_idx = block.find("_record_provider_latency_bucket")
                self.assertLess(
                    stats_idx,
                    bark_hist_idx,
                    "latency_ms_total 自增须早于 _record_provider_latency_bucket 调用",
                )
                break
        self.assertTrue(
            found_pair,
            "没有任何一个 _stats_lock 块同时包含 latency_ms_total 自增 "
            "与 _record_provider_latency_bucket 调用；"
            "二者须在同一锁块内以保持 dashboard 与 histogram 一致。",
        )

    def test_histogram_call_uses_seconds_unit(self) -> None:
        """call site 须传 ``latency_ms / 1000.0``（秒），与 metric 名称一致。"""
        # 找 *call site* (不是 def 定义): 必须以 ``self.`` 开头，且参数里
        # 包含 ``latency_ms``。re.DOTALL 让 ``[^)]+`` 跨多行匹配。
        call_match = re.search(
            r"self\._record_provider_latency_bucket\s*\(([^)]+)\)",
            self.src,
            re.DOTALL,
        )
        self.assertIsNotNone(
            call_match,
            "no `self._record_provider_latency_bucket(...)` call site found",
        )
        assert call_match is not None  # ty narrow: 上一行 assertIsNotNone 已挡 None
        args = call_match.group(1).strip()
        # args 形如：``notification_type.value, latency_ms / 1000.0``
        # 第二个参数（split-comma 取最后一段）应含 "1000" (单位换算)
        parts = [p.strip() for p in args.split(",")]
        self.assertGreaterEqual(
            len(parts), 2, f"expected ≥2 args at call site, got: {args!r}"
        )
        second_arg = parts[-1]
        self.assertIn(
            "1000",
            second_arg,
            f"_record_provider_latency_bucket second arg should be ms/1000 "
            f"(seconds), got: {second_arg!r}",
        )

    def test_no_alternate_histogram_call_outside_lock(self) -> None:
        """``_record_provider_latency_bucket`` 不得在其它路径二次调用（避免 double-count）。"""
        # 全文搜索 _record_provider_latency_bucket 调用点（排除定义和注释）
        call_sites = [
            m
            for m in re.finditer(
                r"^\s*[^#]*?\b(self\.)?_record_provider_latency_bucket\b",
                self.src,
                re.MULTILINE,
            )
            if "def _record_provider_latency_bucket" not in m.group(0)
        ]
        # 期望只有 1 个 caller（在 _send_single_notification 内 latency 记录块）
        self.assertEqual(
            len(call_sites),
            1,
            f"expected exactly 1 caller of _record_provider_latency_bucket, "
            f"found {len(call_sites)}; suspicious sites: "
            f"{[m.group(0).strip() for m in call_sites]}",
        )


# ---------------------------------------------------------------------------
# 4. Edge case: 0-sample baseline + 大量 sample 浮点容忍
# ---------------------------------------------------------------------------


class TestLatencyStatsInvariantEdgeCases(unittest.TestCase):
    def setUp(self) -> None:
        _reset_provider_histograms()
        _reset_provider_stats("bark")

    def tearDown(self) -> None:
        _reset_provider_histograms()

    def test_zero_samples_baseline(self) -> None:
        """无 sample 时两路 stats 都应该是 0 / empty, invariant 在 zero 状态
        下也成立（避免一边返回空 dict 一边返回 ``{count: 0}``）。"""
        # ms count == 0
        self.assertEqual(_stats_count("bark"), 0)
        self.assertEqual(_stats_sum_seconds("bark"), 0.0)
        # histogram snapshot 无该 provider
        snap = notification_manager.get_provider_latency_histograms_snapshot()
        self.assertNotIn(
            "bark",
            snap,
            "zero-sample provider 不应出现在 histogram 快照中 "
            "(仅在首次 sample 后才注册 provider)",
        )

    def test_high_volume_float_accumulation_tolerance(self) -> None:
        """大量小 sample 累加（1000 次 1ms）后 invariant 仍然成立，容忍
        浮点 rounding error。"""
        for _ in range(1000):
            _feed_sample("bark", 1)
        stats_sum = _stats_sum_seconds("bark")
        snap = notification_manager.get_provider_latency_histograms_snapshot()
        bark_hist = snap["bark"]
        self.assertEqual(_stats_count("bark"), 1000)
        self.assertEqual(_stats_count("bark"), bark_hist["count"])
        # 1000×1ms totals vs 1000×0.001s histogram sum（float 累加容差）
        self.assertAlmostEqual(stats_sum, 1.0, delta=_FLOAT_EPS)
        self.assertAlmostEqual(bark_hist["sum_seconds"], 1.0, delta=1e-12)
        # 两者须一致（容忍累加噪声）
        self.assertAlmostEqual(
            stats_sum,
            bark_hist["sum_seconds"],
            delta=1e-12,
            msg="float accumulation drift exceeds 1e-12 tolerance",
        )


if __name__ == "__main__":
    unittest.main()

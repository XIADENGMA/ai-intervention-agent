"""``aiia_sse_emit_by_type_total`` Prometheus 计数（与无标签 ``aiia_sse_emit_total`` 并存）。

``_SSEBus`` 已有 per-type 计数；单独 metric 避免给旧 series 加 label 导致
Grafana/Prometheus 不兼容。不变量：``sum(by_type) == aiia_sse_emit_total``；
``_emit_total`` 与 ``_emit_by_type`` 增量在同一 ``with self._lock`` 块内。
"""

from __future__ import annotations

import ast
import sys
import threading
import unittest
from pathlib import Path

REPO_ROOT = Path(__file__).resolve().parent.parent
if str(REPO_ROOT) not in sys.path:
    sys.path.insert(0, str(REPO_ROOT))

from ai_intervention_agent.sse_event_schemas import EVENT_SCHEMAS
from ai_intervention_agent.web_ui_routes import system as system_module
from ai_intervention_agent.web_ui_routes import task as task_module

# ---------------------------------------------------------------------------
# Helpers
# ---------------------------------------------------------------------------


def _reset_sse_bus_state() -> None:
    """重置 module ``_sse_bus`` 的 ``_emit_total`` / ``_emit_by_type``，不碰 history。"""
    bus = task_module._sse_bus
    with bus._lock:
        bus._emit_total = 0
        bus._emit_by_type.clear()


def _emit_simple(event_type: str, payload: dict[str, object] | None = None) -> None:
    """直接调 ``_sse_bus.emit``，payload 缺省给空 dict。"""
    task_module._sse_bus.emit(event_type, payload or {})


# ---------------------------------------------------------------------------
# 1. Rendering 正确性
# ---------------------------------------------------------------------------


class TestSseEmitByTypeCounterRendering(unittest.TestCase):
    def setUp(self) -> None:
        _reset_sse_bus_state()

    def test_single_event_type_renders_one_series(self) -> None:
        _emit_simple("task_changed", {"task_id": "t1"})
        output = system_module._render_prometheus_metrics()
        self.assertIn("aiia_sse_emit_by_type_total", output)
        self.assertIn(
            'aiia_sse_emit_by_type_total{event_type="task_changed"} 1', output
        )

    def test_multiple_event_types_render_independent_series(self) -> None:
        _emit_simple("task_changed", {"task_id": "t1"})
        _emit_simple("task_changed", {"task_id": "t2"})
        _emit_simple("config_changed", {"section": "web_ui"})
        output = system_module._render_prometheus_metrics()
        self.assertIn(
            'aiia_sse_emit_by_type_total{event_type="task_changed"} 2', output
        )
        self.assertIn(
            'aiia_sse_emit_by_type_total{event_type="config_changed"} 1', output
        )

    def test_zero_emits_omits_metric_family(self) -> None:
        """没 emit 过任何 event 时 by_type counter family 应该完全不输出，
        避免空 ``# HELP/# TYPE`` header 污染 exposition（Prometheus parser
        允许，但增加 scrape size 且让 Grafana 出现 "no data" placeholder）。
        """
        output = system_module._render_prometheus_metrics()
        self.assertNotIn("aiia_sse_emit_by_type_total", output)

    def test_exposition_format_compliant(self) -> None:
        """exposition 中 HELP/TYPE 各一次，label 加引号，``event_type`` 字典序。"""
        _emit_simple("task_changed", {"task_id": "t1"})
        _emit_simple("config_changed", {"section": "web_ui"})
        _emit_simple("log_level_changed", {"old": "INFO", "new": "DEBUG"})
        output = system_module._render_prometheus_metrics()

        help_count = output.count("# HELP aiia_sse_emit_by_type_total")
        type_count = output.count("# TYPE aiia_sse_emit_by_type_total")
        self.assertEqual(help_count, 1, "HELP must appear exactly once")
        self.assertEqual(type_count, 1, "TYPE must appear exactly once")

        self.assertIn("# TYPE aiia_sse_emit_by_type_total counter\n", output)

        family_lines = [
            line
            for line in output.splitlines()
            if line.startswith("aiia_sse_emit_by_type_total{")
        ]
        labels_in_order = [
            line.split('event_type="', 1)[1].split('"', 1)[0] for line in family_lines
        ]
        self.assertEqual(labels_in_order, sorted(labels_in_order))


# ---------------------------------------------------------------------------
# 2. 不变量 sum(by_type) == emit_total
# ---------------------------------------------------------------------------


class TestSseEmitByTypeSumInvariant(unittest.TestCase):
    def setUp(self) -> None:
        _reset_sse_bus_state()

    def test_sum_by_type_equals_emit_total_after_emits(self) -> None:
        _emit_simple("task_changed", {"task_id": "t1"})
        _emit_simple("task_changed", {"task_id": "t2"})
        _emit_simple("config_changed", {"section": "web_ui"})
        _emit_simple("log_level_changed", {"old": "INFO", "new": "DEBUG"})

        snap = task_module._sse_bus.stats_snapshot()
        emit_total = snap["emit_total"]
        emit_by_type = snap["emit_by_type"]
        self.assertIsInstance(emit_by_type, dict)
        assert isinstance(emit_by_type, dict)
        self.assertEqual(
            sum(emit_by_type.values()),
            emit_total,
            f"sum(by_type)={sum(emit_by_type.values())} != "
            f"emit_total={emit_total}; "
            f"by_type breakdown={dict(emit_by_type)}",
        )

    def test_sum_invariant_holds_under_concurrent_emits(self) -> None:
        """并发 emit 后 ``sum(by_type)`` 仍等于 ``emit_total``（依赖 emit 内同事务递增）。"""
        n_threads = 8
        emits_per_thread = 50
        types = ["task_changed", "config_changed", "log_level_changed"]
        barrier = threading.Barrier(n_threads)
        # The module-level bus also receives emits from background threads
        # (the config file watcher), so an exact total needs a private bus.
        bus = task_module._SSEBus()

        def worker(tid: int) -> None:
            barrier.wait()
            for i in range(emits_per_thread):
                bus.emit(types[(tid + i) % len(types)], {"i": i})

        threads = [threading.Thread(target=worker, args=(t,)) for t in range(n_threads)]
        for t in threads:
            t.start()
        for t in threads:
            t.join()

        snap = bus.stats_snapshot()
        emit_total = snap["emit_total"]
        emit_by_type = snap["emit_by_type"]
        assert isinstance(emit_by_type, dict)
        self.assertEqual(emit_total, n_threads * emits_per_thread)
        self.assertEqual(sum(emit_by_type.values()), emit_total)


# ---------------------------------------------------------------------------
# EVENT_SCHEMAS 中的类型应出现在 exposition


class TestSseEmitByTypeSchemaCoverage(unittest.TestCase):
    def setUp(self) -> None:
        _reset_sse_bus_state()

    def test_all_registered_event_types_renderable(self) -> None:
        """``EVENT_SCHEMAS`` 中各 ``event_type`` emit 后都能在 Prometheus 输出中找到。"""
        for event_type in EVENT_SCHEMAS:
            with self.subTest(event_type=event_type):
                _reset_sse_bus_state()
                _emit_simple(event_type, {})
                output = system_module._render_prometheus_metrics()
                self.assertIn(
                    f'aiia_sse_emit_by_type_total{{event_type="{event_type}"}}',
                    output,
                    f"emit({event_type!r}) does NOT appear in Prometheus "
                    "exposition — _render_prometheus_metrics SSE bus section "
                    "may be filtering unknown types.",
                )

    def test_unregistered_event_type_still_rendered(self) -> None:
        """未在 schema 注册的 ``event_type``（如 ``oversize_drop``）仍计数，避免 silently drop。"""
        _emit_simple("oversize_drop", {"reason": "test"})
        output = system_module._render_prometheus_metrics()
        self.assertIn(
            'aiia_sse_emit_by_type_total{event_type="oversize_drop"} 1', output
        )


# ---------------------------------------------------------------------------
# 4. AST guard · source-level lock co-location 不变量
# ---------------------------------------------------------------------------


class TestSseEmitCounterLockColocation(unittest.TestCase):
    """AST：``_SSEBus.emit`` 里 ``_emit_total`` 与 ``_emit_by_type`` 的 ``+= 1`` 须在同一 ``with self._lock`` 块。

    仅靠并发 runtime 测可能漏掉挪出锁的 refactor；AST 让 diff 直接暴露结构变化。
    """

    @classmethod
    def setUpClass(cls) -> None:
        src_path = (
            REPO_ROOT / "src" / "ai_intervention_agent" / "web_ui_routes" / "task.py"
        )
        cls.source = src_path.read_text(encoding="utf-8")
        cls.tree = ast.parse(cls.source)

    def _find_sse_bus_emit_method(self) -> ast.FunctionDef:
        for node in ast.walk(self.tree):
            if isinstance(node, ast.ClassDef) and node.name == "_SSEBus":
                for item in node.body:
                    if isinstance(item, ast.FunctionDef) and item.name == "emit":
                        return item
        self.fail("could not find _SSEBus.emit in task.py source")

    def test_emit_total_and_by_type_increment_in_same_lock_block(self) -> None:
        emit_method = self._find_sse_bus_emit_method()

        for node in ast.walk(emit_method):
            if not isinstance(node, ast.With):
                continue
            is_self_lock = any(
                isinstance(item.context_expr, ast.Attribute)
                and isinstance(item.context_expr.value, ast.Name)
                and item.context_expr.value.id == "self"
                and item.context_expr.attr == "_lock"
                for item in node.items
            )
            if not is_self_lock:
                continue

            saw_emit_total_inc = False
            saw_by_type_inc = False
            for stmt in ast.walk(node):
                if not isinstance(stmt, ast.AugAssign):
                    continue
                if not isinstance(stmt.op, ast.Add):
                    continue

                tgt = stmt.target
                if (
                    isinstance(tgt, ast.Attribute)
                    and isinstance(tgt.value, ast.Name)
                    and tgt.value.id == "self"
                    and tgt.attr == "_emit_total"
                ):
                    saw_emit_total_inc = True

                if isinstance(tgt, ast.Subscript) and (
                    (
                        isinstance(tgt.value, ast.Attribute)
                        and isinstance(tgt.value.value, ast.Name)
                        and tgt.value.value.id == "self"
                        and tgt.value.attr == "_emit_by_type"
                    )
                    or (
                        isinstance(tgt.value, ast.Name)
                        and tgt.value.id == "emit_by_type"
                    )
                ):
                    saw_by_type_inc = True

            if saw_emit_total_inc and saw_by_type_inc:
                return

        self.fail(
            "_SSEBus.emit source does NOT contain a `with self._lock:` block "
            "that increments BOTH `self._emit_total` AND `self._emit_by_type"
            "[<event_type>]`. Sum invariant requires these two to be "
            "atomic. If you refactored, restore the co-location or update "
            "the invariant guard in TestSseEmitCounterLockColocation."
        )

    def test_no_orphan_emit_by_type_increment_outside_lock(self) -> None:
        """补充守护：整个 ``emit`` 方法里 ``self._emit_by_type[...] += 1``
        只能出现在 ``with self._lock`` 块内，避免把累加复制
        到锁外做快速路径破坏原子性。"""
        emit_method = self._find_sse_bus_emit_method()

        lock_block_lines: set[int] = set()
        for node in ast.walk(emit_method):
            if isinstance(node, ast.With) and any(
                isinstance(item.context_expr, ast.Attribute)
                and isinstance(item.context_expr.value, ast.Name)
                and item.context_expr.value.id == "self"
                and item.context_expr.attr == "_lock"
                for item in node.items
            ):
                start = node.lineno
                end = node.end_lineno or start
                lock_block_lines.update(range(start, end + 1))

        orphan_increments: list[int] = []
        for node in ast.walk(emit_method):
            if not isinstance(node, ast.AugAssign):
                continue
            if not isinstance(node.op, ast.Add):
                continue
            tgt = node.target
            if not (
                isinstance(tgt, ast.Subscript)
                and (
                    (
                        isinstance(tgt.value, ast.Attribute)
                        and isinstance(tgt.value.value, ast.Name)
                        and tgt.value.value.id == "self"
                        and tgt.value.attr == "_emit_by_type"
                    )
                    or (
                        isinstance(tgt.value, ast.Name)
                        and tgt.value.id == "emit_by_type"
                    )
                )
            ):
                continue
            if node.lineno not in lock_block_lines:
                orphan_increments.append(node.lineno)

        self.assertEqual(
            orphan_increments,
            [],
            f"_SSEBus.emit has `_emit_by_type[...] += 1` at lines "
            f"{orphan_increments} OUTSIDE `with self._lock:`; breaks "
            "sum invariant atomicity.",
        )


# ---------------------------------------------------------------------------
# 5. 向后兼容
# ---------------------------------------------------------------------------


class TestBackwardCompatibility(unittest.TestCase):
    def setUp(self) -> None:
        _reset_sse_bus_state()

    def test_aiia_sse_emit_total_still_exists_unlabeled(self) -> None:
        """原 ``aiia_sse_emit_total`` 仍是无 label 形式，
        老 Grafana dashboard / Prometheus query 不会断。"""
        _emit_simple("task_changed", {"task_id": "t1"})
        output = system_module._render_prometheus_metrics()

        self.assertIn("# HELP aiia_sse_emit_total ", output)
        self.assertIn("# TYPE aiia_sse_emit_total counter\n", output)
        self.assertIn("\naiia_sse_emit_total 1\n", output)
        self.assertNotIn("aiia_sse_emit_total{", output)

    def test_two_metric_families_are_distinct(self) -> None:
        """``aiia_sse_emit_total`` 与 ``aiia_sse_emit_by_type_total`` 为两个独立 family。"""
        _emit_simple("task_changed", {"task_id": "t1"})
        output = system_module._render_prometheus_metrics()

        self.assertEqual(output.count("# HELP aiia_sse_emit_total "), 1)
        self.assertEqual(output.count("# HELP aiia_sse_emit_by_type_total "), 1)
        self.assertEqual(output.count("# TYPE aiia_sse_emit_total counter"), 1)
        self.assertEqual(output.count("# TYPE aiia_sse_emit_by_type_total counter"), 1)


if __name__ == "__main__":
    unittest.main()

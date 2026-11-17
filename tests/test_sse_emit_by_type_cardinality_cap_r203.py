"""``_SSEBus._emit_by_type`` 基数上限（Prometheus counter 防泄漏）。

动态 ``event_type`` 会使 counter 键无限增，撑爆内存与 scrape 体积。
cap 为 100；新类型落入 ``__other__`` 桶，保持 ``sum(by_type) == emit_total``；
WARN 只打一次。覆盖低于/触及/超过 cap、schema 事件不受影响、sum 不变量、
cap 判断在 ``_lock`` 内。
"""

from __future__ import annotations

import ast
import logging
import sys
import unittest
from pathlib import Path

REPO_ROOT = Path(__file__).resolve().parent.parent
if str(REPO_ROOT) not in sys.path:
    sys.path.insert(0, str(REPO_ROOT))

from ai_intervention_agent.sse_event_schemas import EVENT_SCHEMAS
from ai_intervention_agent.web_ui_routes import task as task_module

# ---------------------------------------------------------------------------
# Helpers
# ---------------------------------------------------------------------------


def _reset_sse_bus_state() -> None:
    """reset module ``_sse_bus`` emit 计数与 cap WARN 标志，避免跨测试泄漏。"""
    bus = task_module._sse_bus
    with bus._lock:
        bus._emit_total = 0
        bus._emit_by_type.clear()
        bus._emit_by_type_cap_hit_warned = False


def _emit_simple(event_type: str, payload: dict[str, object] | None = None) -> None:
    task_module._sse_bus.emit(event_type, payload or {})


# ---------------------------------------------------------------------------
# 1. Below-cap 正常行为
# ---------------------------------------------------------------------------


class TestBelowCardinalityCap(unittest.TestCase):
    def setUp(self) -> None:
        _reset_sse_bus_state()

    def test_single_event_type_no_overflow_no_warn(self) -> None:
        _emit_simple("task_changed", {"task_id": "t1"})
        snap = task_module._sse_bus.stats_snapshot()
        emit_by_type = snap["emit_by_type"]
        self.assertIsInstance(emit_by_type, dict)
        assert isinstance(emit_by_type, dict)
        self.assertEqual(emit_by_type.get("task_changed"), 1)
        self.assertNotIn(
            task_module._sse_bus._EMIT_BY_TYPE_OVERFLOW_BUCKET, emit_by_type
        )
        self.assertFalse(task_module._sse_bus._emit_by_type_cap_hit_warned)

    def test_many_event_types_below_cap_no_overflow(self) -> None:
        """emit ``cap - 1`` 种 distinct event_type → 全部独立计数，无 overflow
        桶、cap WARN flag 不应设置。"""
        cap = task_module._sse_bus._EMIT_BY_TYPE_MAX_CARDINALITY
        for i in range(cap - 1):
            _emit_simple(f"synthetic_event_{i}", {})
        snap = task_module._sse_bus.stats_snapshot()
        emit_by_type = snap["emit_by_type"]
        assert isinstance(emit_by_type, dict)
        self.assertEqual(len(emit_by_type), cap - 1)
        self.assertNotIn(
            task_module._sse_bus._EMIT_BY_TYPE_OVERFLOW_BUCKET, emit_by_type
        )
        self.assertFalse(task_module._sse_bus._emit_by_type_cap_hit_warned)


# ---------------------------------------------------------------------------
# 2. At-cap 触发
# ---------------------------------------------------------------------------


class TestAtCardinalityCapTrigger(unittest.TestCase):
    def setUp(self) -> None:
        _reset_sse_bus_state()

    def _fill_to_cap(self) -> None:
        cap = task_module._sse_bus._EMIT_BY_TYPE_MAX_CARDINALITY
        for i in range(cap):
            _emit_simple(f"synthetic_event_{i}", {})

    def test_event_type_beyond_cap_routed_to_overflow_bucket(self) -> None:
        self._fill_to_cap()
        _emit_simple("synthetic_event_overflow_1", {})

        snap = task_module._sse_bus.stats_snapshot()
        emit_by_type = snap["emit_by_type"]
        assert isinstance(emit_by_type, dict)
        cap = task_module._sse_bus._EMIT_BY_TYPE_MAX_CARDINALITY
        overflow_bucket = task_module._sse_bus._EMIT_BY_TYPE_OVERFLOW_BUCKET

        self.assertEqual(
            len(emit_by_type),
            cap + 1,
            f"expected cap ({cap}) distinct event_types + 1 overflow bucket, "
            f"got {len(emit_by_type)}; emit_by_type keys = "
            f"{sorted(emit_by_type.keys())}",
        )
        self.assertIn(overflow_bucket, emit_by_type)
        self.assertEqual(emit_by_type[overflow_bucket], 1)

        self.assertNotIn("synthetic_event_overflow_1", emit_by_type)

    def test_cap_warn_emitted_exactly_once(self) -> None:
        self._fill_to_cap()

        with self.assertLogs(
            "ai_intervention_agent.web_ui_routes.task", level="WARNING"
        ) as cm:
            _emit_simple("synthetic_event_overflow_1", {})
            _emit_simple("synthetic_event_overflow_2", {})
            _emit_simple("synthetic_event_overflow_3", {})
        warning_records = [
            r
            for r in cm.records
            if r.levelno >= logging.WARNING and "SSE _emit_by_type cap" in r.message
        ]
        self.assertEqual(
            len(warning_records),
            1,
            f"expected exactly 1 cap WARN, got {len(warning_records)}: "
            f"{[r.message for r in warning_records]}",
        )

        self.assertTrue(task_module._sse_bus._emit_by_type_cap_hit_warned)

    def test_repeated_overflow_emits_accumulate_in_overflow_bucket(self) -> None:
        self._fill_to_cap()
        for _ in range(5):
            _emit_simple("synthetic_event_overflow_X", {})
        for _ in range(3):
            _emit_simple("synthetic_event_overflow_Y", {})

        snap = task_module._sse_bus.stats_snapshot()
        emit_by_type = snap["emit_by_type"]
        assert isinstance(emit_by_type, dict)
        overflow_bucket = task_module._sse_bus._EMIT_BY_TYPE_OVERFLOW_BUCKET

        self.assertEqual(emit_by_type[overflow_bucket], 8)
        self.assertNotIn("synthetic_event_overflow_X", emit_by_type)
        self.assertNotIn("synthetic_event_overflow_Y", emit_by_type)


# 3. cap 后既有 event_type 与 schema 四类事件仍正常计数


class TestKnownTypesNotAffectedByCap(unittest.TestCase):
    def setUp(self) -> None:
        _reset_sse_bus_state()

    def test_existing_event_types_still_increment_after_cap_hit(self) -> None:
        _emit_simple("task_changed", {"task_id": "t1"})
        _emit_simple("config_changed", {"section": "web_ui"})

        cap = task_module._sse_bus._EMIT_BY_TYPE_MAX_CARDINALITY
        for i in range(cap):
            _emit_simple(f"synthetic_overflow_filler_{i}", {})

        _emit_simple("task_changed", {"task_id": "t2"})
        _emit_simple("config_changed", {"section": "log_level"})
        _emit_simple("task_changed", {"task_id": "t3"})

        snap = task_module._sse_bus.stats_snapshot()
        emit_by_type = snap["emit_by_type"]
        assert isinstance(emit_by_type, dict)

        self.assertEqual(emit_by_type.get("task_changed"), 3)
        self.assertEqual(emit_by_type.get("config_changed"), 2)

    def test_all_r198_registered_event_types_immune_to_cap(self) -> None:
        """注册的 4 个 schema event_type 在 cap 前后不得落入 ``__other__`` 桶。"""
        for event_type in EVENT_SCHEMAS:
            with self.subTest(event_type=event_type):
                _reset_sse_bus_state()

                cap = task_module._sse_bus._EMIT_BY_TYPE_MAX_CARDINALITY
                _emit_simple(event_type, {})

                for i in range(cap - 1):
                    _emit_simple(f"synthetic_{i}", {})

                _emit_simple(event_type, {})

                snap = task_module._sse_bus.stats_snapshot()
                emit_by_type = snap["emit_by_type"]
                assert isinstance(emit_by_type, dict)
                self.assertEqual(
                    emit_by_type.get(event_type),
                    2,
                    f"event {event_type!r} count should be 2 (pre-fill "
                    f"+ post-fill emit), got "
                    f"{emit_by_type.get(event_type)!r}; emit_by_type 内容="
                    f"{dict(emit_by_type)!r}",
                )


# 4. cap 场景下 sum(by_type) 仍等于 emit_total


class TestSumInvariantUnderCap(unittest.TestCase):
    def setUp(self) -> None:
        _reset_sse_bus_state()

    def test_sum_by_type_equals_emit_total_when_cap_hit(self) -> None:
        """cap 后 ``sum(by_type)`` 仍须等于 ``emit_total``；overflow 桶须计入。"""
        cap = task_module._sse_bus._EMIT_BY_TYPE_MAX_CARDINALITY

        for i in range(cap):
            _emit_simple(f"synthetic_{i}", {})

        for i in range(20):
            _emit_simple(f"overflow_{i}", {})

        snap = task_module._sse_bus.stats_snapshot()
        emit_total = snap["emit_total"]
        emit_by_type = snap["emit_by_type"]
        assert isinstance(emit_by_type, dict)

        self.assertEqual(emit_total, cap + 20)
        self.assertEqual(
            sum(emit_by_type.values()),
            emit_total,
            f"sum(by_type)={sum(emit_by_type.values())} != "
            f"emit_total={emit_total} under cap-hit scenario; "
            f"overflow bucket value = "
            f"{emit_by_type.get(task_module._sse_bus._EMIT_BY_TYPE_OVERFLOW_BUCKET)}",
        )

        overflow_bucket = task_module._sse_bus._EMIT_BY_TYPE_OVERFLOW_BUCKET
        self.assertEqual(emit_by_type.get(overflow_bucket), 20)


# ---------------------------------------------------------------------------
# 5. AST guard · cap-check 必须在 with self._lock 块内
# ---------------------------------------------------------------------------


class TestCardinalityCapLockColocation(unittest.TestCase):
    """``emit`` 内 cap 判断与 overflow/正常累加须在同一个 ``with self._lock`` 块。

    仅靠运行时难稳定复现竞态；AST 检查锁内结构，防 refactor 把 cap 判断移出锁外。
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

    def _is_self_lock_with(self, node: ast.With) -> bool:
        return any(
            isinstance(item.context_expr, ast.Attribute)
            and isinstance(item.context_expr.value, ast.Name)
            and item.context_expr.value.id == "self"
            and item.context_expr.attr == "_lock"
            for item in node.items
        )

    def test_cap_check_inside_self_lock_block(self) -> None:
        emit_method = self._find_sse_bus_emit_method()

        for node in ast.walk(emit_method):
            if not isinstance(node, ast.With):
                continue
            if not self._is_self_lock_with(node):
                continue

            for stmt in ast.walk(node):
                if not isinstance(stmt, ast.Compare):
                    continue
                if not (
                    isinstance(stmt.left, ast.Call)
                    and isinstance(stmt.left.func, ast.Name)
                    and stmt.left.func.id == "len"
                    and len(stmt.left.args) == 1
                    and isinstance(stmt.left.args[0], ast.Name)
                    and stmt.left.args[0].id == "emit_by_type"
                ):
                    continue
                if not stmt.comparators or len(stmt.ops) != 1:
                    continue
                op = stmt.ops[0]
                if not isinstance(op, ast.GtE):
                    continue
                rhs = stmt.comparators[0]
                if not (
                    isinstance(rhs, ast.Attribute)
                    and isinstance(rhs.value, ast.Name)
                    and rhs.value.id == "self"
                    and rhs.attr == "_EMIT_BY_TYPE_MAX_CARDINALITY"
                ):
                    continue
                return

        self.fail(
            "_SSEBus.emit source does NOT contain a `len(self._emit_by_type) "
            "/ len(emit_by_type) >= self._EMIT_BY_TYPE_MAX_CARDINALITY` "
            "cap-check inside a "
            "`with self._lock:` block. Cap-check must be lock-protected "
            "to avoid race-window cap overshoot. If you refactored, restore "
            "the structure or update this AST guard."
        )

    def test_overflow_bucket_increment_inside_self_lock_block(self) -> None:
        emit_method = self._find_sse_bus_emit_method()

        for with_node in ast.walk(emit_method):
            if not isinstance(with_node, ast.With):
                continue
            if not self._is_self_lock_with(with_node):
                continue

            for stmt in ast.walk(with_node):
                if not isinstance(stmt, ast.AugAssign):
                    continue
                if not isinstance(stmt.op, ast.Add):
                    continue
                tgt = stmt.target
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
                if (
                    isinstance(tgt.slice, ast.Attribute)
                    and isinstance(tgt.slice.value, ast.Name)
                    and tgt.slice.value.id == "self"
                    and tgt.slice.attr == "_EMIT_BY_TYPE_OVERFLOW_BUCKET"
                ) or (
                    isinstance(tgt.slice, ast.Name)
                    and tgt.slice.id == "overflow_bucket"
                ):
                    return

        self.fail(
            "_SSEBus.emit source does NOT contain `_emit_by_type/emit_by_type"
            "[_EMIT_BY_TYPE_OVERFLOW_BUCKET/overflow_bucket] += 1` inside a "
            "`with self._lock:` "
            "block. Overflow accumulation must be lock-protected to "
            "preserve emit_by_type sum invariant atomicity."
        )


if __name__ == "__main__":
    unittest.main()

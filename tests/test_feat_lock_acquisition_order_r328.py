"""``notification_manager.py`` 六个 ``threading.Lock`` 的加锁顺序必须一致。

多线程嵌套持有两把锁时，顺序相反会死锁（``with A: with B`` 与 ``with B: with A`` 并存）。
文件里三十多处 ``with self._X_lock``，用 AST 扫描嵌套链。

- Layer 1：六个锁存在且为 ``threading.Lock()``，不用 RLock；
- Layer 2：禁止 ``with X: with X``；
- Layer 3：出现 ``X→Y`` 则禁止 ``Y→X``；
- Layer 4：锁数量仍为 6，新增锁须审计顺序。
"""

from __future__ import annotations

import ast
import re
from pathlib import Path

REPO_ROOT = Path(__file__).resolve().parent.parent
SRC = REPO_ROOT / "src"
_NOTIFICATION_MANAGER_PY = SRC / "ai_intervention_agent" / "notification_manager.py"


# 6 个 notification_manager 已知锁
EXPECTED_LOCKS = frozenset(
    {
        "_stats_lock",
        "_queue_lock",
        "_callbacks_lock",
        "_providers_lock",
        "_delayed_timers_lock",
        "_config_lock",
    }
)


def _extract_lock_pairs_from_with_stmt(node: ast.AST) -> tuple[str, ...]:
    """从一个 ``with`` 语句节点抽取 ``self._<name>_lock`` 形式的锁名。"""
    locks: list[str] = []
    if isinstance(node, ast.With):
        for item in node.items:
            ctx = item.context_expr
            if (
                isinstance(ctx, ast.Attribute)
                and isinstance(ctx.value, ast.Name)
                and ctx.value.id == "self"
                and ctx.attr.endswith("_lock")
            ):
                locks.append(ctx.attr)
    return tuple(locks)


def _walk_nested_locks(
    tree: ast.AST,
) -> list[tuple[str, ...]]:
    """遍历 AST，找出所有嵌套的 self.X_lock acquire 序列。

    Returns: list of (outer_lock, inner_lock, ...) 元组，表示一个 acquire 链。
    """
    chains: list[tuple[str, ...]] = []

    def visit(node: ast.AST, current_chain: tuple[str, ...]) -> None:
        if isinstance(node, ast.With):
            locks = _extract_lock_pairs_from_with_stmt(node)
            new_chain = current_chain + locks
            if len(new_chain) >= 2:
                chains.append(new_chain)
            for child in node.body:
                visit(child, new_chain)
        else:
            for child in ast.iter_child_nodes(node):
                visit(child, current_chain)

    visit(tree, ())
    return chains


class TestLayer1LockAnchor:
    """Layer 1: 6 个锁全部存在 + 类型为 ``threading.Lock()``。"""

    def test_notification_manager_py_exists(self):
        assert _NOTIFICATION_MANAGER_PY.is_file()

    def test_all_six_locks_declared(self, subtests):
        text = _NOTIFICATION_MANAGER_PY.read_text(encoding="utf-8")
        for lock_name in sorted(EXPECTED_LOCKS):
            with subtests.test(lock=lock_name):
                pattern = rf"self\.{re.escape(lock_name)}\s*=\s*threading\.Lock\(\s*\)"
                assert re.search(pattern, text), (
                    f"lock `{lock_name}` must be declared as "
                    f"`self.{lock_name} = threading.Lock()`. RLock not "
                    f"allowed (no reentry needed; if reentry needed, "
                    f"design likely wrong)."
                )

    def test_no_rlock_used(self):
        """不用 ``threading.RLock``，靠显式顺序而不是可重入。"""
        text = _NOTIFICATION_MANAGER_PY.read_text(encoding="utf-8")
        # Strip docstring 防止误匹配
        text_no_docs = re.sub(r'"""[\s\S]*?"""', "", text)
        rlock_uses = re.findall(r"threading\.RLock\(\)", text_no_docs)
        assert len(rlock_uses) == 0, (
            f"notification_manager.py uses threading.RLock {len(rlock_uses)} "
            f"times. RLock allows reentry which hides lock-order bugs. "
            f"Use threading.Lock + explicit ordering instead."
        )


class TestLayer2NoNestedSameLock:
    """Layer 2: 不允许 ``with self.X_lock: with self.X_lock:`` (会
    self-deadlock 因为不是 RLock)。"""

    def test_no_self_nested_acquisition(self, subtests):
        text = _NOTIFICATION_MANAGER_PY.read_text(encoding="utf-8")
        tree = ast.parse(text)
        chains = _walk_nested_locks(tree)

        # 检查任何 chain 内，是否有重复锁名（self-deadlock 风险）
        for chain in chains:
            with subtests.test(chain=" → ".join(chain)):
                # chain 元素必须互不相同
                seen: set[str] = set()
                for lock in chain:
                    assert lock not in seen, (
                        f"self-deadlock risk! chain `{chain}` "
                        f"acquires `{lock}` twice. threading.Lock is "
                        f"non-reentrant — same thread re-acquiring same "
                        f"lock will deadlock. Refactor to acquire only "
                        f"once, or use RLock (not recommended)."
                    )
                    seen.add(lock)


class TestLayer3LockAcquisitionOrderConsistency:
    """Layer 3: 任何两锁 X / Y，如果存在 ``with X: ... with Y:`` 嵌套，则
    禁止反向 ``with Y: ... with X:``（会形成 deadlock cycle）。"""

    def test_no_reverse_lock_acquisition_order(self, subtests):
        text = _NOTIFICATION_MANAGER_PY.read_text(encoding="utf-8")
        tree = ast.parse(text)
        chains = _walk_nested_locks(tree)

        # 收集所有 (outer, inner) 对
        edges: set[tuple[str, str]] = set()
        for chain in chains:
            for i in range(len(chain)):
                for j in range(i + 1, len(chain)):
                    edges.add((chain[i], chain[j]))

        # 检查反向边
        for outer, inner in sorted(edges):
            reverse = (inner, outer)
            with subtests.test(forward=f"{outer} → {inner}"):
                assert reverse not in edges, (
                    f"Deadlock cycle: found both:\n"
                    f"  forward: `with self.{outer}: ... with self.{inner}:`\n"
                    f"  reverse: `with self.{inner}: ... with self.{outer}:`\n"
                    f"Two threads taking these in opposite order will "
                    f"deadlock. Pick a canonical acquisition order and "
                    f"document in source."
                )


class TestLayer4LockCountGuard:
    """Layer 4: 锁数量 == 6，任何新增 lock 必须 audit。"""

    def test_lock_count_exactly_matches_expected(self):
        text = _NOTIFICATION_MANAGER_PY.read_text(encoding="utf-8")
        # 找所有 self._X_lock = threading.Lock()
        declared = set(
            re.findall(
                r"self\.(_\w+_lock)\s*=\s*threading\.Lock\(\s*\)",
                text,
            )
        )
        assert declared == EXPECTED_LOCKS, (
            f"Lock count drift:\n"
            f"  expected: {sorted(EXPECTED_LOCKS)}\n"
            f"  declared: {sorted(declared)}\n"
            f"  added:    {sorted(declared - EXPECTED_LOCKS)}\n"
            f"  removed:  {sorted(EXPECTED_LOCKS - declared)}\n"
            f"For a new lock:\n"
            f"  1. Document its acquisition order vs existing 6 locks\n"
            f"  2. Audit all `with self.<NEW>_lock:` for nested chains\n"
            f"  3. Update EXPECTED_LOCKS in this test"
        )

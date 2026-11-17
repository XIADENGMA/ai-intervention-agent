"""``service_manager`` 四个 module-level ``threading.Lock`` 的加锁顺序。

``_http_client_lock``、``_config_cache_lock``、``_config_callbacks_lock``、
``_web_service_start_lock``（最外层，覆盖整个 ``start_web_service``）。
AST 检查：均为非 RLock；禁止同锁嵌套；禁止 X→Y 与 Y→X 同时出现；锁数量
固定为 4。
"""

from __future__ import annotations

import ast
import re
from pathlib import Path

REPO_ROOT = Path(__file__).resolve().parent.parent
SRC = REPO_ROOT / "src"
_SERVICE_MANAGER_PY = SRC / "ai_intervention_agent" / "service_manager.py"

EXPECTED_LOCKS = frozenset(
    {
        "_http_client_lock",
        "_config_cache_lock",
        "_config_callbacks_lock",
        "_web_service_start_lock",
    }
)


def _extract_module_locks_from_with_stmt(node: ast.AST) -> tuple[str, ...]:
    """从一个 ``with`` 语句节点抽取 module-level ``X_lock`` 锁名 (无
    ``self.`` / ``cls.`` 前缀)。"""
    locks: list[str] = []
    if isinstance(node, ast.With):
        for item in node.items:
            ctx = item.context_expr
            if isinstance(ctx, ast.Name) and ctx.id.endswith("_lock"):
                locks.append(ctx.id)
    return tuple(locks)


def _walk_nested_module_locks(tree: ast.AST) -> list[tuple[str, ...]]:
    chains: list[tuple[str, ...]] = []

    def visit(node: ast.AST, current_chain: tuple[str, ...]) -> None:
        if isinstance(node, ast.With):
            locks = _extract_module_locks_from_with_stmt(node)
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
    def test_service_manager_exists(self):
        assert _SERVICE_MANAGER_PY.is_file()

    def test_all_expected_locks_declared(self, subtests):
        text = _SERVICE_MANAGER_PY.read_text(encoding="utf-8")
        for name in sorted(EXPECTED_LOCKS):
            with subtests.test(lock=name):
                pattern = rf"^{re.escape(name)}\s*=\s*threading\.Lock\(\s*\)"
                assert re.search(pattern, text, re.MULTILINE), (
                    f"module-level lock `{name}` must be "
                    f"declared as `{name} = threading.Lock()`"
                )

    def test_no_rlock_at_module_level(self):
        text = _SERVICE_MANAGER_PY.read_text(encoding="utf-8")
        text_no_docs = re.sub(r'"""[\s\S]*?"""', "", text)
        # match module-level RLock 声明
        rlock_decls = re.findall(
            r"^_\w+\s*=\s*threading\.RLock\(\)",
            text_no_docs,
            re.MULTILINE,
        )
        assert len(rlock_decls) == 0, (
            f"service_manager.py uses module-level RLock "
            f"{len(rlock_decls)} times. Design principle: explicit lock "
            f"order > implicit reentry."
        )


class TestLayer2NoNestedSameLock:
    def test_no_self_nested_acquisition(self, subtests):
        text = _SERVICE_MANAGER_PY.read_text(encoding="utf-8")
        tree = ast.parse(text)
        chains = _walk_nested_module_locks(tree)

        for chain in chains:
            with subtests.test(chain=" → ".join(chain)):
                seen: set[str] = set()
                for lock in chain:
                    assert lock not in seen, (
                        f"self-deadlock risk! chain `{chain}` "
                        f"acquires `{lock}` twice (threading.Lock "
                        f"non-reentrant)."
                    )
                    seen.add(lock)


class TestLayer3LockAcquisitionOrderConsistency:
    def test_no_reverse_lock_acquisition_order(self, subtests):
        text = _SERVICE_MANAGER_PY.read_text(encoding="utf-8")
        tree = ast.parse(text)
        chains = _walk_nested_module_locks(tree)

        edges: set[tuple[str, str]] = set()
        for chain in chains:
            for i in range(len(chain)):
                for j in range(i + 1, len(chain)):
                    edges.add((chain[i], chain[j]))

        for outer, inner in sorted(edges):
            reverse = (inner, outer)
            with subtests.test(forward=f"{outer} → {inner}"):
                assert reverse not in edges, (
                    f"DEADLOCK CYCLE detected!\n"
                    f"  forward: `with {outer}: ... with {inner}:`\n"
                    f"  reverse: `with {inner}: ... with {outer}:`"
                )


class TestLayer4LockCountGuard:
    def test_lock_count_exactly_matches_expected(self):
        text = _SERVICE_MANAGER_PY.read_text(encoding="utf-8")
        declared = set(
            re.findall(
                r"^(_\w+_lock)\s*=\s*threading\.Lock\(\s*\)",
                text,
                re.MULTILINE,
            )
        )
        assert declared == EXPECTED_LOCKS, (
            f"module lock count drift!\n"
            f"  expected: {sorted(EXPECTED_LOCKS)}\n"
            f"  declared: {sorted(declared)}\n"
            f"  added:    {sorted(declared - EXPECTED_LOCKS)}\n"
            f"  removed:  {sorted(EXPECTED_LOCKS - declared)}\n"
            f"New lock checklist:\n"
            f"  1. Document its acquisition order vs existing locks\n"
            f"  2. Audit nested `with` chains\n"
            f"  3. Update EXPECTED_LOCKS in this test"
        )

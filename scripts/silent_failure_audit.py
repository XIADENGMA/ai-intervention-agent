#!/usr/bin/env python3
"""扫描 ``except Exception: pass`` 并与 baseline 对比（``check`` 子命令）。

用法::

    uv run python scripts/silent_failure_audit.py list
    uv run python scripts/silent_failure_audit.py check
    uv run python scripts/silent_failure_audit.py update-baseline

用 AST 定位站点，指纹为 ``(file, qualified_name)``。baseline 在
``tests/data/silent_failure_baseline_r120.json``；``update-baseline`` 仅本地维护用。
CI 不直接跑本脚本；它与 ``tests/test_silent_failure_regression_guard_r120.py`` 共用
扫描逻辑，CI 里由这个测试把关。
"""

from __future__ import annotations

import ast
import json
import sys
from pathlib import Path
from typing import Any

REPO_ROOT = Path(__file__).resolve().parent.parent
SRC_ROOT = REPO_ROOT / "src" / "ai_intervention_agent"
BASELINE_PATH = REPO_ROOT / "tests" / "data" / "silent_failure_baseline_r120.json"


def _qualified_name(node: ast.AST, parents: list[ast.AST]) -> str:
    """根据 AST 父链拼出 ``ClassName.method_name`` / ``<module>`` 名字。"""
    chain: list[str] = []
    for parent in parents:
        if isinstance(
            parent,
            (ast.FunctionDef, ast.AsyncFunctionDef, ast.ClassDef, ast.Lambda),
        ):
            name = getattr(parent, "name", "<lambda>")
            chain.append(name)
    if not chain:
        return "<module>"
    return ".".join(chain)


class _BareExceptPassScanner(ast.NodeVisitor):
    """收集 ``try/except Exception: pass`` 站点。"""

    def __init__(self) -> None:
        self.sites: list[dict[str, Any]] = []
        self._parent_stack: list[ast.AST] = []

    def generic_visit(self, node: ast.AST) -> None:
        self._parent_stack.append(node)
        try:
            super().generic_visit(node)
        finally:
            self._parent_stack.pop()

    def visit_ExceptHandler(self, node: ast.ExceptHandler) -> None:
        is_bare_exception = (
            isinstance(node.type, ast.Name)
            and node.type.id == "Exception"
            and node.name is None
        )

        body_is_only_pass = len(node.body) == 1 and isinstance(node.body[0], ast.Pass)

        if is_bare_exception and body_is_only_pass:
            self.sites.append(
                {
                    "lineno": node.lineno,
                    "qualified_name": _qualified_name(node, self._parent_stack),
                }
            )

        self.generic_visit(node)


def scan_file(filepath: Path) -> list[dict[str, Any]]:
    """扫描单个 .py 文件，返回所有匹配的 site dict 列表。"""
    try:
        source = filepath.read_text(encoding="utf-8")
    except (OSError, UnicodeDecodeError):
        return []

    try:
        tree = ast.parse(source, filename=str(filepath))
    except SyntaxError:
        return []

    scanner = _BareExceptPassScanner()
    scanner.visit(tree)

    try:
        rel_path = filepath.relative_to(REPO_ROOT).as_posix()
    except ValueError:
        rel_path = filepath.as_posix()
    return [
        {
            "file": rel_path,
            "lineno": s["lineno"],
            "qualified_name": s["qualified_name"],
        }
        for s in scanner.sites
    ]


def scan_repo(root: Path = SRC_ROOT) -> list[dict[str, Any]]:
    """扫描 src/ 全部 .py，返回排序后的 site 列表。"""
    all_sites: list[dict[str, Any]] = []
    for py_file in sorted(root.rglob("*.py")):
        all_sites.extend(scan_file(py_file))
    all_sites.sort(key=lambda s: (s["file"], s["qualified_name"], s["lineno"]))
    return all_sites


def load_baseline() -> list[dict[str, Any]]:
    """从 JSON 加载 baseline；不存在时返回空列表。"""
    if not BASELINE_PATH.exists():
        return []
    raw = json.loads(BASELINE_PATH.read_text(encoding="utf-8"))
    sites = raw.get("approved_sites", [])
    sites.sort(key=lambda s: (s["file"], s["qualified_name"], s["lineno"]))
    return sites


def write_baseline(sites: list[dict[str, Any]]) -> None:
    """写 JSON baseline，包含元数据 + 站点列表。"""
    BASELINE_PATH.parent.mkdir(parents=True, exist_ok=True)
    payload = {
        "_doc": (
            "批准的 ``except Exception: pass`` 站点。未列入的新 site 会使 "
            "tests/test_silent_failure_regression_guard_r120.py 失败。"
            "新增须在 CHANGELOG 写明 intentional silence 后再 update-baseline。"
        ),
        "_how_to_update": (
            "本地跑 `uv run python scripts/silent_failure_audit.py "
            "update-baseline`（CI 禁止）。"
        ),
        "approved_sites": sites,
    }
    BASELINE_PATH.write_text(
        json.dumps(payload, indent=2, ensure_ascii=False) + "\n",
        encoding="utf-8",
    )


def diff_sites(
    current: list[dict[str, Any]], baseline: list[dict[str, Any]]
) -> tuple[list[dict[str, Any]], list[dict[str, Any]]]:
    """返回 ``(新增, 已移除)`` 两个列表。"""
    from collections import Counter

    def _fingerprint(s: dict[str, Any]) -> tuple[str, str]:
        return (s["file"], s["qualified_name"])

    current_count = Counter(_fingerprint(s) for s in current)
    baseline_count = Counter(_fingerprint(s) for s in baseline)

    added_fps: list[tuple[str, str]] = []
    for fp, count in current_count.items():
        delta = count - baseline_count.get(fp, 0)
        if delta > 0:
            added_fps.extend([fp] * delta)

    removed_fps: list[tuple[str, str]] = []
    for fp, count in baseline_count.items():
        delta = count - current_count.get(fp, 0)
        if delta > 0:
            removed_fps.extend([fp] * delta)

    added = [s for s in current if _fingerprint(s) in added_fps]
    removed = [s for s in baseline if _fingerprint(s) in removed_fps]
    return added, removed


def cmd_list() -> int:
    """打印当前所有匹配 site，便于人工审阅。"""
    sites = scan_repo()
    print(f"# silent-failure audit: {len(sites)} site(s) found in src/")
    print()
    for site in sites:
        print(f"{site['file']}:{site['lineno']:>4d}  {site['qualified_name']}")
    return 0


def cmd_check() -> int:
    """对比 baseline：``(文件, 函数名)`` 有新增或删除就 exit 1，行号变动不算。CI 里由守护测试做同一个比较。"""
    current = scan_repo()
    baseline = load_baseline()
    added, removed = diff_sites(current, baseline)

    if not added and not removed:
        print(f"OK: {len(current)} approved site(s); none added, none removed.")
        return 0

    print(
        f"FAIL: silent-failure baseline drift detected ("
        f"current={len(current)}, baseline={len(baseline)}, "
        f"added={len(added)}, removed={len(removed)})"
    )
    if added:
        print()
        print("Added (not in baseline, so a new silent failure?):")
        for s in added:
            print(f"  + {s['file']}:{s['lineno']:>4d}  {s['qualified_name']}")
        print()
        print(
            "If these sites are intentional, document each in CHANGELOG, "
            "then run `uv run python scripts/silent_failure_audit.py "
            "update-baseline`."
        )
    if removed:
        print()
        print("Removed (in baseline but no longer in the source, so refactored?):")
        for s in removed:
            print(f"  - {s['file']}:{s['lineno']:>4d}  {s['qualified_name']}")
        print()
        print(
            "Removed sites are usually fine (cleanup), but please confirm "
            "they were not silently re-introduced under a different "
            "qualified_name. Run `update-baseline` once confirmed."
        )
    return 1


def cmd_update_baseline() -> int:
    """重写 baseline 为当前扫描结果（人类审阅后用）。"""
    current = scan_repo()
    write_baseline(current)
    print(f"Baseline updated: {len(current)} approved site(s) written to")
    print(f"  {BASELINE_PATH.relative_to(REPO_ROOT)}")
    return 0


def main(argv: list[str]) -> int:
    if len(argv) < 2:
        print(__doc__)
        return 2
    cmd = argv[1]
    if cmd in ("-h", "--help"):
        print(__doc__)
        return 0
    if cmd == "list":
        return cmd_list()
    if cmd == "check":
        return cmd_check()
    if cmd == "update-baseline":
        return cmd_update_baseline()
    print(f"Unknown command: {cmd}")
    print(__doc__)
    return 2


if __name__ == "__main__":
    sys.exit(main(sys.argv))

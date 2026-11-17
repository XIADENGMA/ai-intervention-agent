"""OpenAPI endpoint ``tags`` 须来自封闭集且每条 route 恰好 1 个 tag。

允许 ``{Feedback, Notification, System, Tasks}``。小写、漏写或多 tag 会让
Swagger 分组混乱。三层：足够多 route 带 tags；tag 在封闭集内；每 endpoint
恰好 1 个 tag。
"""

from __future__ import annotations

import ast
import re
from pathlib import Path

REPO_ROOT = Path(__file__).resolve().parent.parent
ROUTES_DIR = REPO_ROOT / "src" / "ai_intervention_agent" / "web_ui_routes"

ALLOWED_TAGS = frozenset({"Feedback", "Notification", "System", "Tasks"})

# regex 提取 docstring 内 tags: 后跟随的 - 列表
TAG_BLOCK_PATTERN = re.compile(r"tags:\s*\n((?:\s+-\s+\S+\s*\n)+)", re.MULTILINE)


def _extract_route_path(decorator: ast.expr) -> str | None:
    if not isinstance(decorator, ast.Call):
        return None
    func = decorator.func
    if not isinstance(func, ast.Attribute) or func.attr != "route":
        return None
    if not decorator.args:
        return None
    first = decorator.args[0]
    if (
        isinstance(first, ast.Constant)
        and isinstance(first.value, str)
        and first.value.startswith("/api/")
    ):
        return first.value
    return None


def _collect_endpoints_with_tags() -> list[tuple[str, str, str, list[str]]]:
    """返回 [(file, endpoint, fn_name, tags), ...]."""
    results: list[tuple[str, str, str, list[str]]] = []
    for py_file in sorted(ROUTES_DIR.glob("*.py")):
        if py_file.name == "__init__.py":
            continue
        tree = ast.parse(py_file.read_text(encoding="utf-8"))
        for node in ast.walk(tree):
            if not isinstance(node, (ast.FunctionDef, ast.AsyncFunctionDef)):
                continue
            endpoint = None
            for dec in node.decorator_list:
                path = _extract_route_path(dec)
                if path:
                    endpoint = path
                    break
            if not endpoint:
                continue
            doc = ast.get_docstring(node) or ""
            tags = _extract_tags(doc)
            results.append((py_file.name, endpoint, node.name, tags))
    return results


def _extract_tags(docstring: str) -> list[str]:
    """从 docstring 内提取 ``tags:`` 块下的 - 列表项。"""
    match = TAG_BLOCK_PATTERN.search(docstring)
    if not match:
        return []
    block = match.group(1)
    tags = []
    for line in block.splitlines():
        s = line.strip()
        if s.startswith("- "):
            tags.append(s[2:].strip())
    return tags


class TestLayer1Anchor:
    """Layer 1: 至少 20 个 endpoint 含 tags 块。"""

    def test_at_least_20_endpoints_have_tags(self):
        eps = _collect_endpoints_with_tags()
        with_tags = [e for e in eps if e[3]]
        assert len(with_tags) >= 20, (
            f"only {len(with_tags)} endpoints with tags found "
            f"(total {len(eps)} endpoints). Expected >= 20. Either AST "
            f"parser broken or tag coverage collapsed."
        )


class TestLayer2ClosedSet:
    """Layer 2: 每个 tag 必须 ∈ {Feedback, Notification, System, Tasks}。"""

    def test_every_tag_in_allowed_set(self, subtests):
        eps = _collect_endpoints_with_tags()
        violations: list[str] = []
        for file, endpoint, fn_name, tags in eps:
            for tag in tags:
                with subtests.test(file=file, endpoint=endpoint, tag=tag):
                    if tag not in ALLOWED_TAGS:
                        violations.append(
                            f"  {file}:{fn_name} ({endpoint}): tag "
                            f"{tag!r} not in {sorted(ALLOWED_TAGS)}"
                        )
        if violations:
            raise AssertionError(
                f"{len(violations)} tag violation(s) in API "
                f"docstring:\n"
                + "\n".join(violations)
                + f"\nFix: change to one of {sorted(ALLOWED_TAGS)}. "
                f"If you genuinely need a new taxonomy group, update "
                f"ALLOWED_TAGS in this test with rationale."
            )


class TestLayer3ExactlyOneTag:
    """Layer 3: 每个 endpoint 必须 exactly 1 tag。"""

    def test_every_endpoint_has_exactly_one_tag(self, subtests):
        eps = _collect_endpoints_with_tags()
        violations: list[str] = []
        for file, endpoint, fn_name, tags in eps:
            with subtests.test(file=file, endpoint=endpoint):
                if len(tags) != 1:
                    violations.append(
                        f"  {file}:{fn_name} ({endpoint}): "
                        f"{len(tags)} tags (expected exactly 1) — {tags}"
                    )
        if violations:
            raise AssertionError(
                f"{len(violations)} endpoint(s) have wrong tag "
                f"count:\n"
                + "\n".join(violations)
                + "\nFix: each endpoint must have exactly 1 ``- TagName`` "
                "under ``tags:``. Multiple tags → endpoint appears in "
                "multiple Swagger groups (confusing UX)."
            )

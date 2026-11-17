"""``web_ui_routes`` 里 OpenAPI docstring 的第一行（flasgger summary）质量检查。

flasgger 取 docstring 中 ``---`` 之前的第一行作为 ``summary``。要求：去空白后
长度在 5–200 字符之间，且不含 TODO/FIXME/XXX 等占位词。

四层：endpoint 数量下限；长度覆盖；占位词门禁；豁免项须在文件中写明理由。
"""

from __future__ import annotations

import ast
import re
from pathlib import Path

REPO_ROOT = Path(__file__).resolve().parent.parent
ROUTES_DIR = REPO_ROOT / "src" / "ai_intervention_agent" / "web_ui_routes"

# first-line 长度边界 (chars):
# - MIN_LEN=5: "创建新任务" 是当前 codebase 最短 (5 chars)，设为下界；
# - MAX_LEN=200: OpenAPI standard 推荐 ~120，但中文字符密度更高 (一个汉字 ≈
#   3 个英文字符的信息量)，给到 200 chars 保留余量，避免 future endpoint
#   summary 含双语注解被卡死。
FIRST_LINE_MIN_LEN: int = 5
FIRST_LINE_MAX_LEN: int = 200

# 占位标记：半成品 summary 不允许进 production
PLACEHOLDER_MARKERS: tuple[str, ...] = (
    "TODO",
    "FIXME",
    "XXX",
    "TBD",
    "WIP",
    "PLACEHOLDER",
    "待定",
    "待补",
    "待完成",
)

# 豁免（理想为空；若有特殊场景 endpoint 需豁免，在此列表 + rationale）
EXEMPT_ENDPOINTS: set[tuple[str, str]] = set()


def _extract_endpoint_summaries() -> list[tuple[str, str, str]]:
    """收集 (file_name, endpoint_func_name, first_line) 三元组。

    flasgger 约定：function docstring 中 ``---`` 之前的内容是 summary block,
    之后的内容是 OpenAPI YAML body。本函数提取 summary block 的第一行 (``\n``
    之前部分), strip 后返回。
    """
    out: list[tuple[str, str, str]] = []
    sep_pattern = re.compile(r"^\s*---\s*$", re.MULTILINE)
    for py_file in sorted(ROUTES_DIR.glob("*.py")):
        if py_file.name in {"__init__.py", "_upload_helpers.py"}:
            continue
        try:
            text = py_file.read_text(encoding="utf-8")
            tree = ast.parse(text)
        except (OSError, SyntaxError):
            continue
        for node in ast.walk(tree):
            if not isinstance(node, (ast.FunctionDef, ast.AsyncFunctionDef)):
                continue
            ds = ast.get_docstring(node, clean=False)
            if not ds:
                continue
            m = sep_pattern.search(ds)
            if not m:
                continue
            summary_block = ds[: m.start()].strip()
            if not summary_block:
                first_line = ""
            else:
                first_line = summary_block.split("\n")[0].strip()
            out.append((py_file.name, node.name, first_line))
    return out


class TestLayer1Anchor:
    """Layer 1: web_ui_routes 至少 25 个 endpoint with OpenAPI docstring。

    防 docstring 抽取 broken（如 ``---`` 规范变更）导致 invariant 静默 pass。
    """

    def test_at_least_25_endpoints(self):
        endpoints = _extract_endpoint_summaries()
        assert len(endpoints) >= 25, (
            f"only {len(endpoints)} OpenAPI endpoints found in "
            f"web_ui_routes/, expected >= 25. Docstring extraction may "
            f"be broken (check '---' separator)."
        )


class TestLayer2ForwardCoverage:
    """Layer 2: 每个 endpoint first-line 非空 + 长度 [5, 200]。"""

    def test_every_endpoint_has_non_empty_first_line(self, subtests):
        endpoints = _extract_endpoint_summaries()
        violations: list[str] = []
        for file_name, func_name, first_line in endpoints:
            key = (file_name, func_name)
            if key in EXEMPT_ENDPOINTS:
                continue
            with subtests.test(file=file_name, func=func_name):
                if not first_line:
                    violations.append(f"  {file_name}::{func_name}: empty first line")
        if violations:
            raise AssertionError(
                f"{len(violations)} endpoint(s) with "
                f"empty first-line summary:\n" + "\n".join(violations)
            )

    def test_every_endpoint_first_line_length_in_range(self, subtests):
        endpoints = _extract_endpoint_summaries()
        violations: list[str] = []
        for file_name, func_name, first_line in endpoints:
            key = (file_name, func_name)
            if key in EXEMPT_ENDPOINTS:
                continue
            with subtests.test(file=file_name, func=func_name):
                n = len(first_line)
                if n < FIRST_LINE_MIN_LEN or n > FIRST_LINE_MAX_LEN:
                    violations.append(
                        f"  {file_name}::{func_name} ({n} chars): "
                        f"out of [{FIRST_LINE_MIN_LEN}, {FIRST_LINE_MAX_LEN}]; "
                        f"first_line={first_line!r}"
                    )
        if violations:
            raise AssertionError(
                f"{len(violations)} endpoint(s) with first-line "
                f"out of length bounds:\n" + "\n".join(violations)
            )


class TestLayer3Quality:
    """Layer 3: first-line 不含 TODO/FIXME/XXX 占位标记。

    防半成品 summary 留在 production 影响 API consumer 体验。
    """

    def test_no_placeholder_markers_in_first_line(self, subtests):
        endpoints = _extract_endpoint_summaries()
        violations: list[str] = []
        for file_name, func_name, first_line in endpoints:
            key = (file_name, func_name)
            if key in EXEMPT_ENDPOINTS:
                continue
            with subtests.test(file=file_name, func=func_name):
                upper = first_line.upper()
                for marker in PLACEHOLDER_MARKERS:
                    if marker.upper() in upper:
                        violations.append(
                            f"  {file_name}::{func_name}: contains placeholder "
                            f"marker {marker!r}; first_line={first_line!r}"
                        )
                        break
        if violations:
            raise AssertionError(
                f"{len(violations)} endpoint(s) with placeholder "
                f"markers in first-line summary:\n" + "\n".join(violations)
            )


class TestExemptEntriesDocumented:
    """每个豁免 endpoint 须在本文件注释中写明理由。"""

    def test_exempt_whitelist_documented(self):
        if not EXEMPT_ENDPOINTS:
            return
        text = Path(__file__).read_text(encoding="utf-8")
        for entry in EXEMPT_ENDPOINTS:
            entry_str = f"{entry[0]}::{entry[1]}"
            assert entry_str in text, (
                f"exempt entry {entry_str!r} has no rationale comment in this file"
            )

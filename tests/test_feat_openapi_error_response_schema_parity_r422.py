"""OpenAPI 4xx/5xx 响应带 ``schema:`` 字段的比例不得低于 ratchet 基线。

静态扫描 ``web_ui_routes/*.py`` 里 YAML docstring 中的错误响应，统计含
``schema`` 的占比。只锁覆盖率单调递增，不要求每个端点固定字段名，避免
后端重构时误报。

``MIN_ERROR_RESPONSE_SCHEMA_COVERAGE`` 是仓库内 ratchet 常量；调高前应先
在路由 docstring 里补 schema。
"""

from __future__ import annotations

import re
import unittest
from pathlib import Path

# Ratchet 下限；加 schema 后随实测覆盖率上调，勿下调。
MIN_ERROR_RESPONSE_SCHEMA_COVERAGE = 0.80


def _project_root() -> Path:
    """Locate the project root by walking up from this file."""
    here = Path(__file__).resolve()
    for parent in [here, *here.parents]:
        if (parent / "pyproject.toml").exists():
            return parent
    raise RuntimeError("project root not found")


def _routes_dir() -> Path:
    return _project_root() / "src" / "ai_intervention_agent" / "web_ui_routes"


# 识别 OpenAPI response code: 形如 `              400:` (任意 8-20 空格缩进
# + 3 位数字 + `:` + 行尾)。
_RESPONSE_CODE_RE = re.compile(r"^(?P<indent>\s{8,20})(?P<code>\d{3}):\s*$")


def _scan_error_responses(py_path: Path) -> list[tuple[int, int, bool]]:
    """Scan one route file for 4xx/5xx responses and whether they have schema.

    Returns: list of (line_number, status_code, has_schema_field).
    """
    content = py_path.read_text(encoding="utf-8")
    lines = content.split("\n")
    results: list[tuple[int, int, bool]] = []

    for i, line in enumerate(lines):
        m = _RESPONSE_CODE_RE.match(line)
        if not m:
            continue
        code = int(m.group("code"))
        if not (400 <= code < 600):
            continue

        indent_len = len(m.group("indent"))
        has_schema = False

        # 向下扫描直到遇到同级或更浅缩进（下一个 response code 或 responses 关闭）
        for j in range(i + 1, min(i + 20, len(lines))):
            nxt = lines[j]
            if not nxt.strip():
                continue
            # 检查是否回到同级 sibling response 或更浅
            sibling_m = _RESPONSE_CODE_RE.match(nxt)
            if sibling_m and len(sibling_m.group("indent")) == indent_len:
                break
            # 检查是否走出 responses 块（更浅缩进非空行）
            stripped = nxt.lstrip()
            current_indent = len(nxt) - len(stripped)
            if current_indent <= indent_len and stripped:
                break
            if "schema:" in nxt:
                has_schema = True
                break

        results.append((i + 1, code, has_schema))

    return results


def _collect_all_error_responses() -> list[tuple[str, int, int, bool]]:
    """Collect (file_name, line, code, has_schema) across all route files."""
    out: list[tuple[str, int, int, bool]] = []
    for py in sorted(_routes_dir().glob("*.py")):
        if py.name == "__init__.py":
            continue
        for line_no, code, has_schema in _scan_error_responses(py):
            out.append((py.name, line_no, code, has_schema))
    return out


class TestR422ErrorResponseSchemaCoverage(unittest.TestCase):
    """错误响应 schema 覆盖率 ratchet。"""

    def setUp(self) -> None:
        self.all_responses = _collect_all_error_responses()

    def test_has_error_responses(self) -> None:
        """Sanity: 项目应该有 error response 可统计。"""
        self.assertGreater(
            len(self.all_responses),
            10,
            "Sanity check fails: expect >10 error responses across web_ui_routes/. "
            "If this fails, _scan_error_responses regex may be broken.",
        )

    def test_error_response_schema_coverage_ratchet(self) -> None:
        """覆盖率不得低于 ``MIN_ERROR_RESPONSE_SCHEMA_COVERAGE``。"""
        total = len(self.all_responses)
        with_schema = sum(1 for _, _, _, hs in self.all_responses if hs)
        coverage = with_schema / max(total, 1)
        self.assertGreaterEqual(
            coverage,
            MIN_ERROR_RESPONSE_SCHEMA_COVERAGE,
            f"OpenAPI 4xx/5xx response schema coverage = "
            f"{with_schema}/{total} ({coverage:.2%}) < ratchet "
            f"{MIN_ERROR_RESPONSE_SCHEMA_COVERAGE:.2%}. 修复：在 "
            f"`web_ui_routes/*.py` 的 OpenAPI docstring 4xx/5xx response "
            f"下添加 schema 字段，帮助客户端静态消费错误响应结构。",
        )

    def test_4xx_responses_present(self) -> None:
        """应存在若干 4xx 错误响应条目。"""
        codes_4xx = [r for r in self.all_responses if 400 <= r[2] < 500]
        self.assertGreater(
            len(codes_4xx),
            5,
            "Sanity: 期望项目有 > 5 个 4xx response (常见 400/404/429)。",
        )

    def test_5xx_responses_present(self) -> None:
        """应存在若干 5xx 错误响应条目。"""
        codes_5xx = [r for r in self.all_responses if 500 <= r[2] < 600]
        self.assertGreater(
            len(codes_5xx),
            5,
            "Sanity: 期望项目有 > 5 个 5xx response (常见 500 internal error)。",
        )


class TestR422RatchetMetadata(unittest.TestCase):
    """``MIN_ERROR_RESPONSE_SCHEMA_COVERAGE`` 须在合理区间内。"""

    def test_ratchet_baseline_not_below_minimum(self) -> None:
        """Ratchet 下限不得低于 0.05。"""
        self.assertGreaterEqual(
            MIN_ERROR_RESPONSE_SCHEMA_COVERAGE,
            0.05,
            "ratchet 设计约束：baseline 0.05 (=3/51) 是项目原始 floor, "
            "不允许下调；future cycle 加 schema 后只能向上调。",
        )

    def test_ratchet_baseline_not_above_one(self) -> None:
        """防呆：MIN_ERROR_RESPONSE_SCHEMA_COVERAGE ≤ 1.0（物理上限）。"""
        self.assertLessEqual(MIN_ERROR_RESPONSE_SCHEMA_COVERAGE, 1.0)


if __name__ == "__main__":
    unittest.main()

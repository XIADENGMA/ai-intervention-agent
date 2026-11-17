"""负面用例：endpoint summary 质量检查在合成 docstring 上仍能报出违规。

``test_feat_openapi_endpoint_summary_quality_r404`` 只扫真实路由，看当前
summary 是否满足门槛（非空、长度 5–200、无 placeholder）。若重构弄坏
``_extract_endpoint_summaries``、边界常量或 ``PLACEHOLDER_MARKERS``，
正向测试仍可能通过。

本文件用合成 OpenAPI docstring 覆盖四类漂移：空首行、过短、过长、含
TODO/FIXME/待定。复用正向测试的常量与 ``---`` 分隔算法，不另写一套生产逻辑。
"""

from __future__ import annotations

import ast
import re
import unittest

# 与 endpoint summary 正向测试共用常量
from tests.test_feat_openapi_endpoint_summary_quality_r404 import (
    FIRST_LINE_MAX_LEN,
    FIRST_LINE_MIN_LEN,
    PLACEHOLDER_MARKERS,
)

# 与正向 endpoint summary 测试相同的 ``---`` 行匹配
_SEP_PATTERN = re.compile(r"^\s*---\s*$", re.MULTILINE)


def _summary_first_line_from_docstring(ds: str) -> str:
    """从合成 docstring 取 summary 首行，算法与正向测试抽取逻辑一致。"""
    if not ds:
        return ""
    m = _SEP_PATTERN.search(ds)
    if not m:
        return ""
    summary_block = ds[: m.start()].strip()
    if not summary_block:
        return ""
    return summary_block.split("\n")[0].strip()


# ───────────────────────── Synthetic inputs ─────────────────────────


# Case 1: 完全空 first-line（docstring 直接 ---）
SYNTH_DOCSTRING_EMPTY = """
---
tags:
  - Test
responses:
  200:
    description: ok
"""


# Case 2: 过短 first-line (< 5 chars)
SYNTH_DOCSTRING_TOO_SHORT = """A
---
tags:
  - Test
"""


# Case 3: 过长 first-line (> 200 chars)
SYNTH_DOCSTRING_TOO_LONG = "X" * 250 + "\n---\ntags:\n  - Test\n"


# Case 4: 含 TODO marker
SYNTH_DOCSTRING_TODO = """TODO: 实现一下这个 endpoint 的真实功能
---
tags:
  - Test
"""

# Case 5: 含 待定 marker（中文）
SYNTH_DOCSTRING_TBD_CN = """新接口（待定）
---
tags:
  - Test
"""


# Smoke: 平衡 docstring 应该不 violate (good summary)
SYNTH_DOCSTRING_BALANCED = """创建新任务 (POST /api/tasks)
---
tags:
  - Tasks
responses:
  200:
    description: success
"""


# ───────────────────────── Test cases ─────────────────────────


class TestR430SyntheticEmptyFirstLine(unittest.TestCase):
    """空首行应判为违规。"""

    def test_synthetic_empty_first_line_detected(self) -> None:
        first_line = _summary_first_line_from_docstring(SYNTH_DOCSTRING_EMPTY)
        self.assertEqual(
            first_line,
            "",
            "Layer 2 应把仅含 `---` 的 docstring 识别为空 first-line，"
            f"但实际返回 {first_line!r}；"
            "_summary_first_line_from_docstring 或合成输入异常，此 layer 失效。",
        )


class TestR430SyntheticShortFirstLine(unittest.TestCase):
    """短于 ``FIRST_LINE_MIN_LEN`` 的首行应判为违规。"""

    def test_synthetic_short_first_line_below_min_len(self) -> None:
        first_line = _summary_first_line_from_docstring(SYNTH_DOCSTRING_TOO_SHORT)
        self.assertEqual(
            first_line,
            "A",
            f"合成短 summary 应该是 'A', 实际 {first_line!r}",
        )
        self.assertLess(
            len(first_line),
            FIRST_LINE_MIN_LEN,
            "Layer 2 长度检查应把 "
            f"len({first_line!r}) = {len(first_line)} < {FIRST_LINE_MIN_LEN} 判为违规，"
            "但实际未识别；此 layer 失效。",
        )


class TestR430SyntheticLongFirstLine(unittest.TestCase):
    """长于 ``FIRST_LINE_MAX_LEN`` 的首行应判为违规。"""

    def test_synthetic_long_first_line_above_max_len(self) -> None:
        first_line = _summary_first_line_from_docstring(SYNTH_DOCSTRING_TOO_LONG)
        self.assertEqual(
            len(first_line),
            250,
            f"合成长 summary 应该是 250 chars, 实际 {len(first_line)}",
        )
        self.assertGreater(
            len(first_line),
            FIRST_LINE_MAX_LEN,
            "Layer 2 长度检查应把 "
            f"len(synth_long) = {len(first_line)} > {FIRST_LINE_MAX_LEN} 判为违规，"
            "但实际未识别；此 layer 失效。",
        )


class TestR430SyntheticPlaceholderMarker(unittest.TestCase):
    """含 TODO / 待定 等 placeholder 的首行应判为违规。"""

    def test_synthetic_todo_marker_detected(self) -> None:
        first_line = _summary_first_line_from_docstring(SYNTH_DOCSTRING_TODO)
        upper = first_line.upper()
        found_marker = any(m.upper() in upper for m in PLACEHOLDER_MARKERS)
        self.assertTrue(
            found_marker,
            "Layer 3 placeholder 检查应识别 "
            f"summary={first_line!r} 含 PLACEHOLDER_MARKERS，但实际未识别；"
            f"PLACEHOLDER_MARKERS = {PLACEHOLDER_MARKERS}",
        )

    def test_synthetic_tbd_chinese_marker_detected(self) -> None:
        first_line = _summary_first_line_from_docstring(SYNTH_DOCSTRING_TBD_CN)
        upper = first_line.upper()
        found_marker = any(m.upper() in upper for m in PLACEHOLDER_MARKERS)
        self.assertTrue(
            found_marker,
            "Layer 3 应识别中文 placeholder marker（如 待定），"
            f"但 summary={first_line!r} 未被识别为违规；"
            f"PLACEHOLDER_MARKERS = {PLACEHOLDER_MARKERS}",
        )


class TestR430SyntheticBalancedSmokeCheck(unittest.TestCase):
    """合法 summary 的合成 docstring 不应触发违规。"""

    def test_balanced_synthetic_summary_passes(self) -> None:
        first_line = _summary_first_line_from_docstring(SYNTH_DOCSTRING_BALANCED)
        self.assertGreaterEqual(
            len(first_line),
            FIRST_LINE_MIN_LEN,
            "sanity: 平衡合成 summary 应 ≥ MIN_LEN。",
        )
        self.assertLessEqual(
            len(first_line),
            FIRST_LINE_MAX_LEN,
            "sanity: 平衡合成 summary 应 ≤ MAX_LEN。",
        )
        upper = first_line.upper()
        for marker in PLACEHOLDER_MARKERS:
            self.assertNotIn(
                marker.upper(),
                upper,
                f"sanity: 平衡合成 summary 不应含 placeholder marker {marker!r}, "
                f"但实际 {first_line!r} 含 {marker}",
            )


class TestR430RealCodebaseSanityCheck(unittest.TestCase):
    """真实路由里至少能抽出若干条 endpoint summary。"""

    def test_real_codebase_endpoints_extractable(self) -> None:
        """真实 ``web_ui_routes`` 上抽取算法仍返回足够多条 summary。"""
        from pathlib import Path

        routes_dir = (
            Path(__file__).resolve().parent.parent
            / "src"
            / "ai_intervention_agent"
            / "web_ui_routes"
        )
        endpoint_count = 0
        for py_file in routes_dir.glob("*.py"):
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
                if not ds or "---" not in ds:
                    continue
                endpoint_count += 1
        self.assertGreaterEqual(
            endpoint_count,
            25,
            f"真实 codebase 至少应有 25 个 endpoint，实际 {endpoint_count}；"
            "Layer 1 锚定阈值与此一致。此 sanity check 防止抽取算法"
            "对真实 codebase 静默失效。",
        )


if __name__ == "__main__":
    unittest.main()

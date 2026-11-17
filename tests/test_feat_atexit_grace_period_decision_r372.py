"""``notification_manager._ATEXIT_GRACE_PERIOD_SECONDS = 1.5`` 的三层不变量。

atexit shutdown grace period 固定 1.5s。本测试锁住：

1. 字面量 1.5（float）
2. 常量声明前的注释含 ``1.5`` 且足够长（说明为何不是 1.0 / 3.0 / 5.0）
3. ``_shutdown_global_notification_manager`` 引用该常量，不得硬编码 1.5
"""

from __future__ import annotations

import ast
import re
from pathlib import Path

REPO_ROOT = Path(__file__).resolve().parent.parent
NM_PY = REPO_ROOT / "src" / "ai_intervention_agent" / "notification_manager.py"

EXPECTED_GRACE_PERIOD = 1.5


def _get_const_value() -> float:
    """从 notification_manager.py 提取 ``_ATEXIT_GRACE_PERIOD_SECONDS`` 值。"""
    text = NM_PY.read_text(encoding="utf-8")
    tree = ast.parse(text)
    for node in ast.walk(tree):
        if isinstance(node, ast.Assign):
            for t in node.targets:
                if (
                    isinstance(t, ast.Name)
                    and t.id == "_ATEXIT_GRACE_PERIOD_SECONDS"
                    and isinstance(node.value, ast.Constant)
                    and isinstance(node.value.value, (int, float))
                ):
                    return float(node.value.value)
    raise AssertionError(
        "cannot find _ATEXIT_GRACE_PERIOD_SECONDS assignment in notification_manager.py"
    )


def _get_rationale_text() -> str:
    """提取常量声明前的注释段（作为 Layer 2 rationale source）。"""
    text = NM_PY.read_text(encoding="utf-8")
    lines = text.splitlines()
    # 找到 _ATEXIT_GRACE_PERIOD_SECONDS 这一行的索引
    target_idx = -1
    for i, line in enumerate(lines):
        if "_ATEXIT_GRACE_PERIOD_SECONDS" in line and "=" in line:
            target_idx = i
            break
    assert target_idx >= 0, "_ATEXIT_GRACE_PERIOD_SECONDS assignment not found"
    # 向上回溯，收集连续的 # 开头注释
    rationale_lines: list[str] = []
    j = target_idx - 1
    while j >= 0:
        s = lines[j].strip()
        if s.startswith("#"):
            rationale_lines.insert(0, s.lstrip("# ").rstrip())
            j -= 1
        elif s == "":
            j -= 1
            # 空行允许穿透（有时注释中间有空行段落）
            if j >= 0 and not lines[j].strip().startswith("#"):
                break
        else:
            break
    return "\n".join(rationale_lines)


class TestLayer1CodeConstant:
    """Layer 1: ``_ATEXIT_GRACE_PERIOD_SECONDS`` 字面量 + 类型。"""

    def test_constant_value_is_1_5(self):
        v = _get_const_value()
        assert v == EXPECTED_GRACE_PERIOD, (
            f"_ATEXIT_GRACE_PERIOD_SECONDS should equal "
            f"{EXPECTED_GRACE_PERIOD}, got {v}"
        )

    def test_constant_type_is_float(self):
        v = _get_const_value()
        assert isinstance(v, float), (
            f"_ATEXIT_GRACE_PERIOD_SECONDS must be float, got {type(v).__name__}"
        )


class TestLayer2InlineRationale:
    """Layer 2: inline rationale 注释存在且实质性。"""

    def test_rationale_contains_value_literal(self):
        rationale = _get_rationale_text()
        assert "1.5" in rationale, (
            "rationale comment must mention the literal "
            "value '1.5' (so the value choice is anchored in prose, "
            "not just code)"
        )

    def test_rationale_length_substantive(self):
        rationale = _get_rationale_text()
        assert len(rationale) >= 100, (
            f"rationale comment must be >= 100 chars to "
            f"qualify as substantive decision record (got "
            f"{len(rationale)} chars). Either expand or split into "
            f"separate decision doc."
        )

    def test_rationale_mentions_decision_factors(self):
        rationale = _get_rationale_text().lower()
        # 至少 1 个量化决策因素 + 1 个时间窗口论据
        has_factor = any(
            kw in rationale for kw in ("ms", "request", "bark", "钉钉", "http")
        )
        has_perception = any(kw in rationale for kw in ("无感", "用户", "退出", "卡住"))
        assert has_factor and has_perception, (
            "rationale should mention both a quantitative "
            "factor (request latency, HTTP timing) AND a user-perception "
            "argument (why 1.5s feels right for the user)"
        )


class TestLayer3SingleConsumerCrossSource:
    """Layer 3: ``_shutdown_global_notification_manager`` 必须引用此常量。"""

    def test_shutdown_function_uses_constant(self):
        text = NM_PY.read_text(encoding="utf-8")
        tree = ast.parse(text)
        for node in ast.walk(tree):
            if (
                isinstance(node, ast.FunctionDef)
                and node.name == "_shutdown_global_notification_manager"
            ):
                body_src = ast.unparse(node)
                assert "_ATEXIT_GRACE_PERIOD_SECONDS" in body_src, (
                    "_shutdown_global_notification_manager "
                    "must reference _ATEXIT_GRACE_PERIOD_SECONDS by "
                    "name, not hardcoded 1.5"
                )
                # 不能有 magic 1.5 hardcoded
                magic_hits = re.findall(r"\b1\.5\b", body_src)
                assert not magic_hits, (
                    "_shutdown_global_notification_manager "
                    "must not contain hardcoded magic '1.5' — use "
                    "_ATEXIT_GRACE_PERIOD_SECONDS constant"
                )
                return
        raise AssertionError("_shutdown_global_notification_manager not found")

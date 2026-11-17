"""``NotificationEvent`` 数值字段须有 ``@field_validator`` clamp。

``retry_count`` / ``max_retries`` 等若接受负值或过大上限，重试循环与队列可能
被拖死。三层：类可加载且至少两个命中的数值字段；每个数值字段有 validator 或在
``EXEMPT_FIELDS`` 豁免；豁免须存在字段且 rationale ≥ 50 字。
"""

from __future__ import annotations

import ast
import re
from pathlib import Path

REPO_ROOT = Path(__file__).resolve().parent.parent
MODELS_PY = REPO_ROOT / "src" / "ai_intervention_agent" / "notification_models.py"

# 数值字段命名 pattern（*_count、^max_retries$ 等，与姊妹测试共用）
NUMERIC_FIELD_PATTERNS: tuple[str, ...] = (
    r".*_timeout$",
    r".*_count$",
    r".*_delay$",
    r".*_volume$",
    r".*_interval$",
    r".*_retries$",
    r"^timeout$",
    r"^delay$",
    r"^interval$",
    r"^port$",
    r"^max_retries$",
    r"^retry_delay$",
    r"^auto_resubmit_timeout$",
)

# 豁免字段（理想为空；rationale ≥ 50 字符）
EXEMPT_FIELDS: dict[str, str] = {}


def _is_numeric_field(name: str) -> bool:
    return any(re.match(p, name) for p in NUMERIC_FIELD_PATTERNS)


def _read_module() -> ast.Module:
    return ast.parse(MODELS_PY.read_text(encoding="utf-8"))


def _get_class_field_names(module: ast.Module, class_name: str) -> list[str]:
    """提取 class 内 annotated 字段名（跳过 _ / 全大写 / ClassVar）。"""
    out: list[str] = []
    for node in ast.walk(module):
        if isinstance(node, ast.ClassDef) and node.name == class_name:
            for stmt in node.body:
                if not isinstance(stmt, ast.AnnAssign):
                    continue
                if not isinstance(stmt.target, ast.Name):
                    continue
                name = stmt.target.id
                if name.startswith("_") or name.isupper():
                    continue
                annotation = stmt.annotation
                is_classvar = False
                if isinstance(annotation, ast.Subscript):
                    val = annotation.value
                    if isinstance(val, ast.Name) and val.id == "ClassVar":
                        is_classvar = True
                if not is_classvar:
                    out.append(name)
    return out


def _get_validators_for_class(module: ast.Module, class_name: str) -> set[str]:
    fields: set[str] = set()
    for node in ast.walk(module):
        if isinstance(node, ast.ClassDef) and node.name == class_name:
            for stmt in node.body:
                if not isinstance(stmt, (ast.FunctionDef, ast.AsyncFunctionDef)):
                    continue
                for dec in stmt.decorator_list:
                    target = dec.func if isinstance(dec, ast.Call) else dec
                    is_validator = (
                        isinstance(target, ast.Name) and target.id == "field_validator"
                    )
                    if is_validator and isinstance(dec, ast.Call):
                        for arg in dec.args:
                            if isinstance(arg, ast.Constant) and isinstance(
                                arg.value, str
                            ):
                                fields.add(arg.value)
    return fields


class TestLayer1Anchor:
    """Layer 1: NotificationEvent 可加载，含至少 2 数值字段。"""

    def test_class_loadable(self):
        module = _read_module()
        class_names = {n.name for n in ast.walk(module) if isinstance(n, ast.ClassDef)}
        assert "NotificationEvent" in class_names, (
            "NotificationEvent class missing in notification_models.py"
        )

    def test_has_numeric_fields(self):
        module = _read_module()
        fields = _get_class_field_names(module, "NotificationEvent")
        numeric = [f for f in fields if _is_numeric_field(f)]
        assert len(numeric) >= 2, (
            f"NotificationEvent only has {len(numeric)} numeric "
            f"field(s) ({numeric}), expected >= 2. Refactor must update "
            f"NUMERIC_FIELD_PATTERNS."
        )


class TestLayer2ForwardCoverage:
    """Layer 2: 每个数值字段必须有 @field_validator 或显式豁免。"""

    def test_every_numeric_field_has_validator_or_whitelisted(self, subtests):
        module = _read_module()
        fields = _get_class_field_names(module, "NotificationEvent")
        validators = _get_validators_for_class(module, "NotificationEvent")
        violations: list[str] = []
        for f in fields:
            if not _is_numeric_field(f):
                continue
            with subtests.test(field=f):
                if f in EXEMPT_FIELDS:
                    continue
                if f not in validators:
                    violations.append(
                        f"  NotificationEvent.{f}: numeric field "
                        f"without @field_validator decorator"
                    )
        if violations:
            raise AssertionError(
                f"{len(violations)} numeric field(s) without "
                f"@field_validator on NotificationEvent:\n"
                + "\n".join(violations)
                + "\n\nFix: add @field_validator(name) method that "
                "clamps invalid input (e.g., retry_count must be >=0, "
                "max_retries must be in [0, MAX_REASONABLE_RETRIES]) "
                "OR add to EXEMPT_FIELDS with rationale."
            )


class TestLayer3WhitelistMeaningful:
    """Layer 3: 豁免条目必须真实（字段存在 + rationale ≥ 50 字符）。"""

    def test_exempt_fields_exist_on_class(self, subtests):
        module = _read_module()
        fields = set(_get_class_field_names(module, "NotificationEvent"))
        for entry in EXEMPT_FIELDS:
            with subtests.test(field=entry):
                assert entry in fields, (
                    f"stale exempt entry '{entry}' not on NotificationEvent"
                )

    def test_exempt_rationale_nonempty(self, subtests):
        for entry, rationale in EXEMPT_FIELDS.items():
            with subtests.test(field=entry):
                assert len(rationale.strip()) >= 50, (
                    f"'{entry}' rationale too short (< 50 "
                    f"chars). Must explain where enforcement is."
                )

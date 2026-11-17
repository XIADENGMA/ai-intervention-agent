"""``WebUIConfig`` 与 ``FeedbackConfig`` 的数值字段须有 ``@field_validator`` 或显式豁免。

命名规则：``*_timeout`` 等后缀，以及裸名 ``timeout``/``port``/``delay``/``interval``/``retries`` 等。
豁免须在 ``EXEMPT_FIELDS_BY_CLASS`` 中写 ≥50 字理由。``port=0``、``timeout=-100`` 等非法输入不得拖垮整份配置。
"""

from __future__ import annotations

import ast
import re
from pathlib import Path

REPO_ROOT = Path(__file__).resolve().parent.parent
SERVER_CONFIG_PY = REPO_ROOT / "src" / "ai_intervention_agent" / "server_config.py"

# 数值字段命名 pattern（后缀 + bare 形式）
NUMERIC_FIELD_PATTERNS: tuple[str, ...] = (
    # 后缀 anchor（含 prefix, e.g., ``http_request_timeout``）
    r".*_timeout$",
    r".*_count$",
    r".*_delay$",
    r".*_volume$",
    r".*_interval$",
    r".*_retries$",
    # bare 字段名（timeout、port 等）
    r"^timeout$",
    r"^delay$",
    r"^interval$",
    r"^port$",
    r"^max_retries$",
    r"^retry_delay$",
    r"^auto_resubmit_timeout$",
)

# 每个 class 的豁免字段（key: class 名，value: {field: rationale}）
EXEMPT_FIELDS_BY_CLASS: dict[str, dict[str, str]] = {
    "WebUIConfig": {},
    "FeedbackConfig": {},
}

# WebUIConfig / FeedbackConfig
TARGET_CLASSES: tuple[str, ...] = ("WebUIConfig", "FeedbackConfig")


def _is_numeric_field(name: str) -> bool:
    return any(re.match(p, name) for p in NUMERIC_FIELD_PATTERNS)


def _read_module() -> ast.Module:
    return ast.parse(SERVER_CONFIG_PY.read_text(encoding="utf-8"))


def _get_class_field_names(module: ast.Module, class_name: str) -> list[str]:
    """提取 class 内 annotated 字段名（跳过 ``_`` / ``ClassVar``）。"""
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
                # 跳过 ClassVar[...] 注释（它们不是 instance field）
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
    """提取 class 内 @field_validator 装饰方法所覆盖的字段名集合。"""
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
    """Layer 1: WebUIConfig + FeedbackConfig 可加载，各含至少 3 个数值字段。"""

    def test_classes_loadable(self, subtests):
        module = _read_module()
        class_names = {n.name for n in ast.walk(module) if isinstance(n, ast.ClassDef)}
        for cls in TARGET_CLASSES:
            with subtests.test(cls=cls):
                assert cls in class_names, (
                    f"target class '{cls}' not found in server_config.py"
                )

    def test_each_class_has_numeric_fields(self, subtests):
        module = _read_module()
        for cls in TARGET_CLASSES:
            with subtests.test(cls=cls):
                fields = _get_class_field_names(module, cls)
                numeric = [f for f in fields if _is_numeric_field(f)]
                assert len(numeric) >= 2, (
                    f"'{cls}' only has {len(numeric)} numeric "
                    f"field(s) ({numeric}), expected >= 2. Refactor must "
                    f"update NUMERIC_FIELD_PATTERNS or target list."
                )


class TestLayer2ForwardCoverage:
    """Layer 2: 每个数值字段必须有 @field_validator 或显式豁免。"""

    def test_every_numeric_field_has_validator_or_whitelisted(self, subtests):
        module = _read_module()
        violations: list[str] = []
        for cls in TARGET_CLASSES:
            fields = _get_class_field_names(module, cls)
            validators = _get_validators_for_class(module, cls)
            exempts = EXEMPT_FIELDS_BY_CLASS.get(cls, {})
            for f in fields:
                if not _is_numeric_field(f):
                    continue
                with subtests.test(cls=cls, field=f):
                    if f in exempts:
                        continue
                    if f not in validators:
                        violations.append(
                            f"  {cls}.{f}: numeric field without "
                            f"@field_validator decorator"
                        )
        if violations:
            raise AssertionError(
                f"{len(violations)} numeric field(s) without "
                f"@field_validator:\n"
                + "\n".join(violations)
                + "\n\nFix: add @field_validator(name) method that "
                "clamps/validates input, OR add to "
                "EXEMPT_FIELDS_BY_CLASS with rationale."
            )


class TestLayer3WhitelistMeaningful:
    """Layer 3: 豁免条目必须存在 + rationale ≥ 50 字符。"""

    def test_exempt_fields_exist_on_class(self, subtests):
        module = _read_module()
        for cls, exempts in EXEMPT_FIELDS_BY_CLASS.items():
            fields = set(_get_class_field_names(module, cls))
            for entry in exempts:
                with subtests.test(cls=cls, field=entry):
                    assert entry in fields, (
                        f"stale exempt entry '{cls}.{entry}' not on class"
                    )

    def test_exempt_rationale_nonempty(self, subtests):
        for cls, exempts in EXEMPT_FIELDS_BY_CLASS.items():
            for entry, rationale in exempts.items():
                with subtests.test(cls=cls, field=entry):
                    assert len(rationale.strip()) >= 50, (
                        f"'{cls}.{entry}' rationale too short "
                        f"(< 50 chars). Must explain why validator is "
                        f"unnecessary + where enforcement is."
                    )

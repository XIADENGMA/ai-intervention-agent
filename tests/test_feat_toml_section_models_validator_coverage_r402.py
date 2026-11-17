"""``shared_types`` TOML section models 的数值字段必须有 Pydantic 校验。

同时识别 ``@field_validator`` 与 ``Annotated[..., BeforeValidator(...)]``。
三个 section model 全用 Annotated 风格，只靠 decorator 扫描会漏检。
"""

from __future__ import annotations

import ast
import re
from pathlib import Path

REPO_ROOT = Path(__file__).resolve().parent.parent
SHARED_TYPES_PY = REPO_ROOT / "src" / "ai_intervention_agent" / "shared_types.py"

NUMERIC_FIELD_PATTERNS: tuple[str, ...] = (
    r".*_timeout$",
    r".*_count$",
    r".*_delay$",
    r".*_volume$",
    r".*_interval$",
    r".*_retries$",
    r".*_countdown$",
    r".*_max_wait$",
    r"^timeout$",
    r"^delay$",
    r"^interval$",
    r"^port$",
)

TARGET_CLASSES: tuple[str, ...] = (
    "NotificationSectionConfig",
    "WebUISectionConfig",
    "FeedbackSectionConfig",
)

EXEMPT_FIELDS_BY_CLASS: dict[str, dict[str, str]] = {
    "NotificationSectionConfig": {},
    "WebUISectionConfig": {},
    "FeedbackSectionConfig": {},
}


def _is_numeric_field(name: str) -> bool:
    return any(re.match(p, name) for p in NUMERIC_FIELD_PATTERNS)


def _read_module() -> ast.Module:
    return ast.parse(SHARED_TYPES_PY.read_text(encoding="utf-8"))


def _get_class_field_names(module: ast.Module, class_name: str) -> list[str]:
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


def _get_validated_field_names(module: ast.Module, class_name: str) -> set[str]:
    """同时识别 @field_validator decorator 和 Annotated[X, BeforeValidator(...)] 风格。

    返回所有有 validator 覆盖的字段名集合。
    """
    out: set[str] = set()
    for node in ast.walk(module):
        if isinstance(node, ast.ClassDef) and node.name == class_name:
            # decorator 风格
            for stmt in node.body:
                if isinstance(stmt, (ast.FunctionDef, ast.AsyncFunctionDef)):
                    for dec in stmt.decorator_list:
                        target = dec.func if isinstance(dec, ast.Call) else dec
                        is_validator = (
                            isinstance(target, ast.Name)
                            and target.id == "field_validator"
                        )
                        if is_validator and isinstance(dec, ast.Call):
                            for arg in dec.args:
                                if isinstance(arg, ast.Constant) and isinstance(
                                    arg.value, str
                                ):
                                    out.add(arg.value)
                # Annotated[X, BeforeValidator(...)] 风格
                if isinstance(stmt, ast.AnnAssign) and isinstance(
                    stmt.target, ast.Name
                ):
                    annotation = stmt.annotation
                    if _annotation_has_before_validator(annotation):
                        out.add(stmt.target.id)
    return out


def _annotation_has_before_validator(annotation: ast.expr) -> bool:
    """检查类型注解是否含 ``Annotated[X, BeforeValidator(...)]`` / 同族验证器。"""
    if not isinstance(annotation, ast.Subscript):
        return False
    # value 是 Annotated
    val = annotation.value
    if not (isinstance(val, ast.Name) and val.id == "Annotated"):
        return False
    # slice 是 Tuple，找 BeforeValidator/AfterValidator/PlainValidator/WrapValidator
    slice_node = annotation.slice
    if isinstance(slice_node, ast.Tuple):
        for elem in slice_node.elts:
            if isinstance(elem, ast.Call):
                func = elem.func
                func_name = func.id if isinstance(func, ast.Name) else None
                if func_name in (
                    "BeforeValidator",
                    "AfterValidator",
                    "PlainValidator",
                    "WrapValidator",
                ):
                    return True
    return False


class TestLayer1Anchor:
    """Layer 1: 3 个 section models 可加载，各含至少 2 数值字段。"""

    def test_classes_loadable(self, subtests):
        module = _read_module()
        class_names = {n.name for n in ast.walk(module) if isinstance(n, ast.ClassDef)}
        for cls in TARGET_CLASSES:
            with subtests.test(cls=cls):
                assert cls in class_names, f"'{cls}' missing in shared_types.py"

    def test_each_class_has_numeric_fields(self, subtests):
        module = _read_module()
        for cls in TARGET_CLASSES:
            with subtests.test(cls=cls):
                fields = _get_class_field_names(module, cls)
                numeric = [f for f in fields if _is_numeric_field(f)]
                assert len(numeric) >= 2, (
                    f"'{cls}' only has {len(numeric)} numeric "
                    f"fields ({numeric}), expected >= 2."
                )


class TestLayer2ForwardCoverage:
    """Layer 2: 每个数值字段必须有 validator（任一风格）。"""

    def test_every_numeric_field_has_validator_or_whitelisted(self, subtests):
        module = _read_module()
        violations: list[str] = []
        for cls in TARGET_CLASSES:
            fields = _get_class_field_names(module, cls)
            validated = _get_validated_field_names(module, cls)
            exempts = EXEMPT_FIELDS_BY_CLASS.get(cls, {})
            for f in fields:
                if not _is_numeric_field(f):
                    continue
                with subtests.test(cls=cls, field=f):
                    if f in exempts:
                        continue
                    if f not in validated:
                        violations.append(
                            f"  {cls}.{f}: numeric field without "
                            f"@field_validator OR Annotated[X, "
                            f"BeforeValidator(...)]"
                        )
        if violations:
            raise AssertionError(
                f"{len(violations)} numeric field(s) without "
                f"validator (任一风格):\n" + "\n".join(violations)
            )


class TestLayer3WhitelistMeaningful:
    """Layer 3: 豁免条目必须存在 + rationale ≥ 50 字符。"""

    def test_exempt_fields_exist_on_class(self, subtests):
        module = _read_module()
        for cls, exempts in EXEMPT_FIELDS_BY_CLASS.items():
            fields = set(_get_class_field_names(module, cls))
            for entry in exempts:
                with subtests.test(cls=cls, field=entry):
                    assert entry in fields, f"stale exempt '{cls}.{entry}'"

    def test_exempt_rationale_nonempty(self, subtests):
        for cls, exempts in EXEMPT_FIELDS_BY_CLASS.items():
            for entry, rationale in exempts.items():
                with subtests.test(cls=cls, field=entry):
                    assert len(rationale.strip()) >= 50, (
                        f"'{cls}.{entry}' rationale too short"
                    )

"""NotificationConfig 数值字段须有 ``@field_validator``，无效输入走安全默认。

用户 TOML 可能填入负数、超大值、非数字或空值。无 before validator 时
整段配置会被 ``ValidationError`` 拒绝。

三层：模型规模锚点；命名 pattern 匹配的字段均有 validator；豁免列表
中的字段须真实存在。
"""

from __future__ import annotations

import ast
import re
from collections.abc import Mapping
from pathlib import Path

from ai_intervention_agent import bark_options

REPO_ROOT = Path(__file__).resolve().parent.parent
NM_PY = REPO_ROOT / "src" / "ai_intervention_agent" / "notification_manager.py"

# 数值字段命名 pattern（后缀 keyword）
NUMERIC_FIELD_PATTERNS = (
    r".*_timeout$",
    r".*_count$",
    r".*_delay$",
    r".*_volume$",
    r".*_interval$",
)

# 豁免字段（理想为空，当前已知未实施 validator 的字段）
VALIDATOR_WHITELIST: set[str] = {
    # ``trigger_delay`` / ``trigger_repeat_interval`` / ``web_timeout``
    # 当前直接由 Pydantic Annotated 类型校验（而非 @field_validator），
    # 在 TOML 端有 BeforeValidator clamp; runtime 端用户改不到，future
    # 实施 explicit validator 时移除豁免
    "trigger_delay",
    "trigger_repeat_interval",
    "web_timeout",
}


# 星号 ``@field_validator`` 展开的字面字段须在此登记，否则静态扫描会漏掉。
STARRED_REGISTRIES: dict[str, Mapping[str, object]] = {
    "bark_options.BARK_OPTION_NORMALIZERS": bark_options.BARK_OPTION_NORMALIZERS,
}


def _is_numeric_field(name: str) -> bool:
    return any(re.match(p, name) for p in NUMERIC_FIELD_PATTERNS)


def _get_validators_for_class(class_name: str) -> set[str]:
    """提取 class 内 @field_validator 装饰方法所覆盖的字段名集合。"""
    text = NM_PY.read_text(encoding="utf-8")
    tree = ast.parse(text)
    fields: set[str] = set()
    for node in ast.walk(tree):
        if isinstance(node, ast.ClassDef) and node.name == class_name:
            for stmt in node.body:
                if not isinstance(stmt, (ast.FunctionDef, ast.AsyncFunctionDef)):
                    continue
                for dec in stmt.decorator_list:
                    target = dec
                    if isinstance(dec, ast.Call):
                        target = dec
                        if (
                            isinstance(dec.func, ast.Name)
                            and dec.func.id == "field_validator"
                        ):
                            for arg in dec.args:
                                if isinstance(arg, ast.Constant) and isinstance(
                                    arg.value, str
                                ):
                                    fields.add(arg.value)
                                elif isinstance(arg, ast.Starred):
                                    fields.update(
                                        STARRED_REGISTRIES.get(
                                            ast.unparse(arg.value), ()
                                        )
                                    )
    return fields


def _get_class_field_names(class_name: str) -> list[str]:
    """提取 class 内所有 annotated 字段名（按声明顺序）。"""
    text = NM_PY.read_text(encoding="utf-8")
    tree = ast.parse(text)
    out: list[str] = []
    for node in ast.walk(tree):
        if isinstance(node, ast.ClassDef) and node.name == class_name:
            for stmt in node.body:
                if isinstance(stmt, ast.AnnAssign) and isinstance(
                    stmt.target, ast.Name
                ):
                    name = stmt.target.id
                    if not name.startswith("_") and not name.isupper():
                        out.append(name)
    return out


class TestLayer1Anchor:
    """Layer 1: NotificationConfig 含至少 5 个数值字段。"""

    def test_at_least_5_numeric_fields(self):
        fields = _get_class_field_names("NotificationConfig")
        numeric = [f for f in fields if _is_numeric_field(f)]
        assert len(numeric) >= 5, (
            f"only {len(numeric)} numeric fields in "
            f"NotificationConfig, expected >= 5. Models may have "
            f"been refactored; review NUMERIC_FIELD_PATTERNS."
        )


class TestLayer2ForwardCoverage:
    """Layer 2: 每个数值字段必须有 @field_validator 装饰的方法（或被豁免）。"""

    def test_every_numeric_field_has_validator_or_whitelisted(self, subtests):
        fields = _get_class_field_names("NotificationConfig")
        validators = _get_validators_for_class("NotificationConfig")
        violations: list[str] = []
        for f in fields:
            if not _is_numeric_field(f):
                continue
            with subtests.test(field=f):
                if f in VALIDATOR_WHITELIST:
                    continue
                if f not in validators:
                    violations.append(
                        f"  {f}: numeric field without @field_validator decorator"
                    )
        if violations:
            raise AssertionError(
                f"{len(violations)} numeric field(s) without "
                f"@field_validator (safe coerce/clamp):\n"
                + "\n".join(violations)
                + "\nFix: add ``@field_validator(name, mode='before')`` "
                "method that coerces invalid input to safe default, "
                "or whitelist the field in VALIDATOR_WHITELIST with "
                "rationale (e.g., 'covered by TOML Annotated clamp')."
            )


class TestLayer3WhitelistMeaningful:
    """Layer 3: whitelist 可以是空（理想），但每项必须真存在于 class。"""

    def test_whitelist_entries_exist_on_class(self):
        fields = set(_get_class_field_names("NotificationConfig"))
        stale = [w for w in VALIDATOR_WHITELIST if w not in fields]
        assert not stale, (
            f"stale whitelist entries (not on "
            f"NotificationConfig): {stale}. Remove or update."
        )

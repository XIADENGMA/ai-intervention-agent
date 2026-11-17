"""``Task`` 模型中带 clamp / max length 注释的字段必须有 ``@field_validator`` 或 whitelist + rationale。

涉及 ``auto_resubmit_timeout``、``feedback_placeholder``、``header_label``。直接构造
``Task`` 若绕过 ``add_task`` 会失效；持久化手改也可能 silent overflow。

不变量：

1. ``Task`` 可加载，且含上述 clamp 字段
2. 每个字段有 ``@field_validator`` 或在 ``CLAMP_ENFORCEMENT_WHITELIST`` 中并附 rationale
3. whitelist 条目对应真实字段，且 clamp 常量仍在源码中
"""

from __future__ import annotations

import ast
from pathlib import Path

REPO_ROOT = Path(__file__).resolve().parent.parent
TASK_QUEUE_PY = REPO_ROOT / "src" / "ai_intervention_agent" / "task_queue.py"
VALIDATORS_PY = REPO_ROOT / "src" / "ai_intervention_agent" / "web_ui_validators.py"

# Task 模型内有 clamp 约束的字段（按 source 静态扫描得出）
EXPECTED_CLAMP_FIELDS: set[str] = {
    "auto_resubmit_timeout",
    "feedback_placeholder",
    "header_label",
}

# clamp 约束所引用的常量（必须存在于 task_queue.py 或导入）
EXPECTED_CLAMP_CONSTANTS: dict[str, str] = {
    "auto_resubmit_timeout": "AUTO_RESUBMIT_TIMEOUT_MAX",
    "feedback_placeholder": "PLACEHOLDER_MAX_LENGTH",
    "header_label": "HEADER_LABEL_MAX_LENGTH",
}

# whitelist: clamp 在 route / add_task / restore 层实施而非 model 层
# (理想状态为空 = 全部由 @field_validator 实施; 当前为 3 个字段在 whitelist)
CLAMP_ENFORCEMENT_WHITELIST: dict[str, str] = {
    "auto_resubmit_timeout": (
        "clamp 在 ``web_ui_validators.validate_auto_resubmit_timeout`` "
        "(route layer); persistence restore 路径用 min/max clamp; "
        "future: 移到 model layer @field_validator"
    ),
    "feedback_placeholder": (
        "clamp 在 ``Task.add_task`` (route layer) 用 s[:200] 截断; "
        "persistence ``_restore_*`` 路径用 [:PLACEHOLDER_MAX_LENGTH]; "
        "future: 移到 model layer @field_validator(mode='before')"
    ),
    "header_label": (
        "clamp 在 ``Task.add_task`` (route layer) 用 s[:16] 截断; "
        "persistence ``_restore_*`` 路径用 [:HEADER_LABEL_MAX_LENGTH]; "
        "future: 移到 model layer @field_validator(mode='before')"
    ),
}


def _read_task_queue_ast() -> ast.Module:
    return ast.parse(TASK_QUEUE_PY.read_text(encoding="utf-8"))


def _get_class_field_names(module: ast.Module, class_name: str) -> list[str]:
    """提取 class 内所有 annotated 字段名（按声明顺序）。"""
    out: list[str] = []
    for node in ast.walk(module):
        if isinstance(node, ast.ClassDef) and node.name == class_name:
            for stmt in node.body:
                if isinstance(stmt, ast.AnnAssign) and isinstance(
                    stmt.target, ast.Name
                ):
                    name = stmt.target.id
                    if not name.startswith("_") and not name.isupper():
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
    """Layer 1: Task 模型可加载，含至少 3 个 clamp-mentioned 字段。"""

    def test_task_class_loadable(self):
        module = _read_task_queue_ast()
        class_names = {n.name for n in ast.walk(module) if isinstance(n, ast.ClassDef)}
        assert "Task" in class_names, "Task class must exist in task_queue.py"

    def test_at_least_3_clamp_fields_present(self):
        module = _read_task_queue_ast()
        fields = set(_get_class_field_names(module, "Task"))
        missing = EXPECTED_CLAMP_FIELDS - fields
        assert not missing, (
            f"missing clamp-mentioned fields on Task: "
            f"{missing}. Refactor must update EXPECTED_CLAMP_FIELDS."
        )


class TestLayer2ForwardCoverage:
    """Layer 2: 每个 clamp-mentioned 字段必须有 ``@field_validator`` 或在 whitelist 内。"""

    def test_every_clamp_field_has_validator_or_whitelisted(self, subtests):
        module = _read_task_queue_ast()
        validators = _get_validators_for_class(module, "Task")
        violations: list[str] = []
        for field in sorted(EXPECTED_CLAMP_FIELDS):
            with subtests.test(field=field):
                in_validators = field in validators
                in_whitelist = field in CLAMP_ENFORCEMENT_WHITELIST
                if not in_validators and not in_whitelist:
                    violations.append(
                        f"  {field}: clamp-mentioned field without "
                        "@field_validator AND not in "
                        "CLAMP_ENFORCEMENT_WHITELIST"
                    )
        if violations:
            raise AssertionError(
                f"{len(violations)} clamp-mentioned field(s) "
                f"without enforcement:\n"
                + "\n".join(violations)
                + "\n\nFix: add @field_validator(name, mode='before') "
                "method that clamps invalid input, OR add to "
                "CLAMP_ENFORCEMENT_WHITELIST with rationale (where "
                "clamp is actually enforced + future plan)."
            )


class TestLayer3WhitelistMeaningful:
    """Layer 3: whitelist 必须真实（字段存在 + 常量存在 + rationale 非空）。"""

    def test_whitelist_fields_exist_on_task(self, subtests):
        module = _read_task_queue_ast()
        fields = set(_get_class_field_names(module, "Task"))
        for entry in CLAMP_ENFORCEMENT_WHITELIST:
            with subtests.test(field=entry):
                assert entry in fields, f"stale whitelist entry '{entry}' not on Task"

    def test_whitelist_rationale_nonempty(self, subtests):
        for entry, rationale in CLAMP_ENFORCEMENT_WHITELIST.items():
            with subtests.test(field=entry):
                assert len(rationale.strip()) >= 50, (
                    f"whitelist '{entry}' rationale too short "
                    f"(< 50 chars). Must explain where clamp is enforced "
                    f"+ future plan."
                )

    def test_expected_clamp_constants_exist_in_source(self, subtests):
        source = TASK_QUEUE_PY.read_text(encoding="utf-8")
        for field, const in EXPECTED_CLAMP_CONSTANTS.items():
            with subtests.test(field=field, constant=const):
                assert const in source, (
                    f"clamp constant '{const}' for '{field}' "
                    f"not found in task_queue.py — silent rename/删除?"
                )

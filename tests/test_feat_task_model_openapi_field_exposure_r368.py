"""``Task`` 每个 Pydantic 字段须归入 USER_VISIBLE 或 INTERNAL，且 USER_VISIBLE 须在 GET docstring schema 中出现。

四层：模型可加载；字段分类穷尽；可见字段正向曝光；INTERNAL 集合非空（机制在用）。
新增或重命名字段须同步更新本文件的分类集合。
"""

from __future__ import annotations

import ast
from pathlib import Path

REPO_ROOT = Path(__file__).resolve().parent.parent

# USER_VISIBLE: 必须出现在 /api/tasks GET docstring schema 内的 field
# (字段名直接 1:1 比对)
USER_VISIBLE_FIELDS: frozenset[str] = frozenset(
    {
        "task_id",
        "prompt",
        "predefined_options",
        "auto_resubmit_timeout",
        "created_at",
        "status",
        "result",
        "completed_at",
        "extends_used",
        "feedback_placeholder",
        "header_label",
        # loop 上下文字段：列表聚合、轮次标签与导出回放。
        "loop_id",
        "loop_objective",
        "loop_phase",
        "success_criteria",
        "iteration_label",
    }
)

# INTERNAL: 故意不暴露的内部 storage field，必须显式标注
INTERNAL_FIELDS: frozenset[str] = frozenset(
    {
        # 内部 monotonic 时钟基线，get_remaining_time() 用；不应曝
        # 露给前端，前端只看 derived remaining_time
        "created_at_monotonic",
        # parallel-array flag，内部 storage；前端只看 predefined_
        # options + options_defaults 的语义 union
        "predefined_options_defaults",
        # ``auto_resubmit_timeout_explicit`` 只影响配置热更新同步，不暴露给前端。
        "auto_resubmit_timeout_explicit",
        # ``prompt_images`` 仅存内存，``exclude=True``；前端经 ``/api/tasks/<id>/images/<n>`` 取图。
        "prompt_images",
        # ``typing_extends_used``：输入即延长计数，仅服务端用，不序列化到 GET。
        "typing_extends_used",
    }
)


def _get_task_fields() -> set[str]:
    """Import Task model 并返回 model_fields 集合。"""
    from ai_intervention_agent.task_queue import Task

    return set(Task.model_fields.keys())


TASK_GET_ENDPOINTS = (
    "/api/tasks",
    "/api/tasks/<task_id>",
    "/api/tasks/export",
)


def _get_all_task_get_docstrings() -> str:
    """聚合 3 个 task GET endpoint 的 docstring（拼成单字符串）。

    USER_VISIBLE field 在任一 GET 出现即视为"已曝光", 因为前端 UI 整
    体由这 3 个 endpoint 联合驱动（列表 + 详情 + 导出）。
    """
    py_file = REPO_ROOT / "src" / "ai_intervention_agent" / "web_ui_routes" / "task.py"
    tree = ast.parse(py_file.read_text(encoding="utf-8"))
    docs: list[str] = []
    for node in ast.walk(tree):
        if not isinstance(node, (ast.FunctionDef, ast.AsyncFunctionDef)):
            continue
        for dec in node.decorator_list:
            if not isinstance(dec, ast.Call):
                continue
            if not (isinstance(dec.func, ast.Attribute) and dec.func.attr == "route"):
                continue
            if not dec.args:
                continue
            first = dec.args[0]
            if not isinstance(first, ast.Constant):
                continue
            if first.value not in TASK_GET_ENDPOINTS:
                continue
            has_get = False
            for kw in dec.keywords:
                if kw.arg == "methods" and isinstance(kw.value, ast.List):
                    for elt in kw.value.elts:
                        if isinstance(elt, ast.Constant) and elt.value == "GET":
                            has_get = True
            if has_get:
                docs.append(ast.get_docstring(node) or "")
    assert len(docs) >= 2, (
        f"expected to find >= 2 task GET endpoints, got "
        f"{len(docs)}; check TASK_GET_ENDPOINTS list freshness"
    )
    return "\n\n".join(docs)


def _get_tasks_get_docstring() -> str:
    """向后兼容 alias，聚合多个 endpoint 的 docstring。"""
    return _get_all_task_get_docstrings()


class TestLayer1Anchor:
    """Layer 1: Task model 可加载，model_fields 非空。"""

    def test_task_loadable(self):
        fields = _get_task_fields()
        assert len(fields) >= 8, (
            f"Task model has only {len(fields)} fields, "
            f"expected >= 8. Likely import broken or model gutted."
        )

    def test_tasks_get_docstring_loadable(self):
        doc = _get_tasks_get_docstring()
        assert "responses:" in doc, (
            "/api/tasks GET docstring missing OpenAPI block (responses: YAML)"
        )


class TestLayer2ClassificationCompleteness:
    """Layer 2: Task 每个 field ∈ USER_VISIBLE ∪ INTERNAL。"""

    def test_no_orphan_fields(self):
        fields = _get_task_fields()
        classified = USER_VISIBLE_FIELDS | INTERNAL_FIELDS
        orphans = fields - classified
        if orphans:
            raise AssertionError(
                f"{len(orphans)} Task field(s) not classified:\n"
                + "\n".join(f"  - {f}" for f in sorted(orphans))
                + "\nFix: add to either USER_VISIBLE_FIELDS (if it "
                "appears in /api/tasks GET schema) or INTERNAL_FIELDS "
                "(if it's internal storage). Forces explicit decision "
                "about API contract on every new field."
            )

    def test_no_stale_classification(self):
        fields = _get_task_fields()
        classified = USER_VISIBLE_FIELDS | INTERNAL_FIELDS
        stale = classified - fields
        if stale:
            raise AssertionError(
                f"{len(stale)} classified field(s) no longer "
                f"exist on Task model:\n"
                + "\n".join(f"  - {f}" for f in sorted(stale))
                + "\nFix: remove from USER_VISIBLE_FIELDS or "
                "INTERNAL_FIELDS — Task model was refactored and "
                "these are now orphan classifications."
            )


class TestLayer3UserVisibleForwardExposure:
    """Layer 3: 每个 USER_VISIBLE field 必须在 GET docstring 出现。"""

    def test_every_user_visible_in_docstring(self, subtests):
        doc = _get_tasks_get_docstring()
        missing: list[str] = []
        for field in sorted(USER_VISIBLE_FIELDS):
            with subtests.test(field=field):
                # 字面 substring check；docstring 是 YAML, field
                # 名作为 key 出现的形式是 ``field_name:`` 或 ``- field_name``
                if f"{field}:" not in doc and f"- {field}" not in doc:
                    missing.append(field)
        if missing:
            raise AssertionError(
                f"{len(missing)} USER_VISIBLE field(s) NOT "
                f"found in /api/tasks GET docstring:\n"
                + "\n".join(f"  - {f}" for f in missing)
                + "\nFix: either add the field to the OpenAPI schema "
                "in the docstring (preferred), or reclassify it as "
                "INTERNAL with rationale."
            )


class TestLayer4InternalWhitelistMeaningful:
    """Layer 4: INTERNAL 不为空（机制运转证明）。"""

    def test_internal_not_empty(self):
        assert len(INTERNAL_FIELDS) > 0, (
            "INTERNAL_FIELDS is empty. Classification "
            "mechanism must have non-zero usage; if Task really "
            "exposes 100% of fields, document it explicitly."
        )

    def test_internal_fields_exist_on_model(self):
        fields = _get_task_fields()
        for f in sorted(INTERNAL_FIELDS):
            assert f in fields, (
                f"INTERNAL field {f!r} not on Task model "
                f"(stale classification or rename without update)"
            )

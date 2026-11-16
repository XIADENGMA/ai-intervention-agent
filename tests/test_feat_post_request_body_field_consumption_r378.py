"""R378 · POST endpoint request body field consumption invariant
(cycle-43 #A1, **API contract 5th 应用 — 工业化深化期巩固**)。

API contract 应用 lineage
-------------------------

- R355 (cycle-40 #B1): 1st — OpenAPI 三件套覆盖
- R358 (cycle-41 #A1): 2nd — POST error response 覆盖
- R364 (cycle-41 #D1): 3rd — tag taxonomy 封闭集合
- R368 (cycle-42 #A1): 4th — Task model ↔ response schema 反向校验
- **R378 (本 commit, cycle-43)**: **5th — 工业化深化期巩固** — POST
  request body 文档字段必须被 handler 真实消费 (orphan param 检测)

R378 audit 目标
---------------

OpenAPI ``parameters:`` block 内的 ``name:`` field (whether ``in:
body`` JSON schema property or ``in: formData``) 必须被 endpoint
handler 真实读取 (``request.form.get("X")`` / ``request.files["X"]``
/ ``data.get("X")``)。

为什么这个 invariant 重要
-------------------------

- 用户读 Swagger 看到 ``parameters.X``, 写代码传 X → handler 不读, 字
  段被静默忽略 → 用户 baffled "why my X didn't work";
- handler 重构删除字段消费但忘了更新 OpenAPI 文档 → orphan param 长
  期残留, 文档失实;
- R368 锁的是 response 字段曝光, R378 是镜像锁 request 字段消费, 形
  成 **request + response 双向 schema 完整性**。

R378 invariant (3 层)
---------------------

1. **Layer 1 (Anchor)**: 至少 3 个 POST endpoint 含 ``parameters:``
   ``name:`` 字段
2. **Layer 2 (Forward consumption)**: 每个文档化的 param ``name`` 必
   须在 handler 函数体内被引用 (作为 ``request.form.get`` /
   ``request.files`` / ``data.get`` 等的 string literal arg)
3. **Layer 3 (Whitelist)**: 显式列出豁免 param (e.g., ``body`` 作为
   通用 wrapper 名占位, 不是真实字段), whitelist 不为空 (机制运转
   证明)

R1071 修订 (两个漏洞)
---------------------

- ``_extract_param_names`` 原来按行找 ``name:`` 开头的行, 漏掉了写成 ``- name: X`` 的参数:
  ``task.py`` 的 ``submit_task_feedback`` 整个没被检查过。现在按 YAML 读 ``parameters``。
- 原来 "被消费" 的意思是 "函数体里有这个字符串常量"。文档写 ``images`` (``type: file``),
  处理函数里恰好有 ``result["images"] = ...``, 守卫就放行了, 而真正读文件的 ``extract_uploaded_images``
  只读字段名以 ``image_`` 开头的文件: 文档教人用的字段名, 服务端根本不读 (请求照样 200)。
  ``type: file`` 的参数现在按上传读取的规则查 (``_file_field_violations``): 名字要以
  ``IMAGE_FIELD_PREFIX`` 开头, 处理函数要调用 ``extract_uploaded_images``。

R1095 修订 (登记表读取)
-----------------------

- Bark 的可选参数有十个以上，两个处理函数都是按 ``bark_options`` 里的登记表逐个读的：
  参数名是登记表的键（``test_bark_notification``）或它的驼峰写法（``update_notification_config``），
  不会作为字符串字面量出现在函数体里。逐个写进 ``PARAM_NAME_WHITELIST`` 要二十来行，
  而且登记表加一个键就要再改一次。现在函数体里**引用了登记表**（``BARK_OPTION_NORMALIZERS`` 或
  ``BARK_OPTION_DEFAULTS``）时，登记表的键和它们的驼峰写法算被读了
  （``_names_read_from_the_registry``）；不再引用登记表的处理函数，文档里的这些参数照样查出来。
"""

from __future__ import annotations

import ast
from pathlib import Path

import yaml

from ai_intervention_agent import bark_options
from ai_intervention_agent.web_ui_routes._upload_helpers import is_image_field

REPO_ROOT = Path(__file__).resolve().parent.parent
ROUTES_DIR = REPO_ROOT / "src" / "ai_intervention_agent" / "web_ui_routes"

# Whitelist: param name 不是真实字段, 而是 OpenAPI 占位结构
PARAM_NAME_WHITELIST: set[str] = {
    # ``in: body`` schema 的 wrapper 名 (Flasgger 习惯写法), schema 内
    # 的 properties 才是真实字段
    "body",
    # path parameter (e.g., ``/api/tasks/<task_id>``), 已通过 Flask
    # routing 自动绑定到 handler signature, 不在 request body 内
    "task_id",
    "id",
    # query parameter, 由 ``request.args.get`` 消费, 不锁
    "format",
    "include_images",
    "since",
}


def _iter_post_endpoints() -> list[tuple[str, ast.FunctionDef, str]]:
    """返回 ``[(filename, function_node, docstring), ...]`` for POSTs."""
    results: list[tuple[str, ast.FunctionDef, str]] = []
    for py_file in sorted(ROUTES_DIR.glob("*.py")):
        if py_file.name == "__init__.py":
            continue
        tree = ast.parse(py_file.read_text(encoding="utf-8"))
        for node in ast.walk(tree):
            if not isinstance(node, (ast.FunctionDef, ast.AsyncFunctionDef)):
                continue
            if not isinstance(node, ast.FunctionDef):
                continue
            is_post = False
            for dec in node.decorator_list:
                if not isinstance(dec, ast.Call):
                    continue
                func = dec.func
                if isinstance(func, ast.Attribute) and func.attr == "route":
                    for kw in dec.keywords:
                        if kw.arg == "methods" and isinstance(kw.value, ast.List):
                            for elt in kw.value.elts:
                                if (
                                    isinstance(elt, ast.Constant)
                                    and elt.value == "POST"
                                ):
                                    is_post = True
            if not is_post:
                continue
            doc = ast.get_docstring(node) or ""
            results.append((py_file.name, node, doc))
    return results


def _documented_params(docstring: str) -> list[tuple[str, str, str]]:
    """``parameters:`` 块里的字段: ``[(name, 位置, 类型), ...]``。

    Flasgger 把 docstring 里 ``---`` 之后的部分当 YAML 读, 这里也一样。``in: body`` 的参数
    本身只是个 wrapper (名字多半是 ``body``), 真实字段是 ``schema.properties`` 的键 (位置记为
    ``body``); 其余参数 (``formData`` / ``query`` / ``path``) 取 ``name`` 和 ``type``。
    """
    if "---" not in docstring:
        return []
    spec = yaml.safe_load(docstring.split("---", 1)[1]) or {}
    found: list[tuple[str, str, str]] = []
    for param in spec.get("parameters") or []:
        if not isinstance(param, dict):
            continue
        where = str(param.get("in", ""))
        if where == "body":
            properties = (param.get("schema") or {}).get("properties") or {}
            for key, definition in properties.items():
                kind = (definition or {}).get("type", "")
                found.append((str(key), "body", str(kind)))
            continue
        name = param.get("name")
        if name:
            found.append((str(name), where, str(param.get("type", ""))))
    return found


def _extract_param_names(docstring: str) -> list[str]:
    """从 docstring 内提取 ``parameters:`` 块下的字段名。"""
    return [name for name, _where, _kind in _documented_params(docstring)]


def _calls(fn: ast.FunctionDef, name: str) -> bool:
    """函数体里有没有 ``name(...)`` 或 ``something.name(...)`` 这样的调用。"""
    for node in ast.walk(fn):
        if not isinstance(node, ast.Call):
            continue
        func = node.func
        if isinstance(func, ast.Name) and func.id == name:
            return True
        if isinstance(func, ast.Attribute) and func.attr == name:
            return True
    return False


def _file_field_violations(
    label: str, fn: ast.FunctionDef, params: list[tuple[str, str, str]]
) -> list[str]:
    """``type: file`` 的参数要按上传读取的规则查, 不能只看函数体里有没有这个字符串。

    上传的图片由 ``extract_uploaded_images`` 读, 它只读字段名以 ``IMAGE_FIELD_PREFIX`` 开头的
    文件。所以文档里的文件字段名必须是这样的名字, 并且处理函数确实调用了那个读取函数。
    """
    violations: list[str] = []
    for name, where, kind in params:
        if where != "formData" or kind != "file":
            continue
        if not is_image_field(name):
            violations.append(
                f"  {label}: documented file field {name!r} is not read: "
                f"extract_uploaded_images only reads fields that start with image_"
            )
        elif not _calls(fn, "extract_uploaded_images"):
            violations.append(
                f"  {label}: documented file field {name!r}, but the handler "
                f"never calls extract_uploaded_images"
            )
    return violations


REGISTRY_NAMES = frozenset({"BARK_OPTION_NORMALIZERS", "BARK_OPTION_DEFAULTS"})
"""R1095：``bark_options`` 里按键登记 Bark 可选参数的两张表。"""


def _names_read_from_the_registry(fn: ast.FunctionDef) -> set[str]:
    """函数体引用了 Bark 参数的登记表时，登记表的键和它们的驼峰写法。

    这些名字是按表逐个读的，不会作为字符串字面量出现在函数体里；没引用登记表就一个也不算。
    """
    used = {node.attr for node in ast.walk(fn) if isinstance(node, ast.Attribute)}
    if not used & REGISTRY_NAMES:
        return set()
    keys = set(bark_options.BARK_OPTION_DEFAULTS)
    return keys | {bark_options.camel_case_name(key) for key in keys}


def _extract_consumed_strings(fn: ast.FunctionDef) -> set[str]:
    """提取函数体内所有 string literal (用作 dict key / kwarg)，加上按登记表读取的参数名。"""
    consumed: set[str] = set()
    for node in ast.walk(fn):
        if isinstance(node, ast.Constant) and isinstance(node.value, str):
            consumed.add(node.value)
    return consumed | _names_read_from_the_registry(fn)


class TestLayer1Anchor:
    """Layer 1: 至少 3 个 POST endpoint 含 ``parameters: name:`` 字段。"""

    def test_at_least_3_posts_have_param_names(self):
        eps = _iter_post_endpoints()
        with_params = []
        for filename, fn, doc in eps:
            if _extract_param_names(doc):
                with_params.append((filename, fn.name))
        assert len(with_params) >= 3, (
            f"R378-L1: only {len(with_params)} POST endpoints with "
            f"``parameters: name:`` block — expected >= 3. AST collector "
            f"may be broken."
        )


class TestLayer2ForwardConsumption:
    """Layer 2: 文档化的 param 必须在 handler 函数体内被引用。"""

    def test_every_documented_param_consumed(self, subtests):
        eps = _iter_post_endpoints()
        violations: list[str] = []
        for filename, fn, doc in eps:
            documented = _documented_params(doc)
            if not documented:
                continue
            violations.extend(
                _file_field_violations(f"{filename}:{fn.name}", fn, documented)
            )
            consumed = _extract_consumed_strings(fn)
            for param, _where, kind in documented:
                with subtests.test(file=filename, fn=fn.name, param=param):
                    if param in PARAM_NAME_WHITELIST:
                        continue
                    if kind == "file":
                        # 上面按上传读取的规则查过了, 函数体里有没有这个字符串说明不了什么
                        continue
                    if param not in consumed:
                        violations.append(
                            f"  {filename}:{fn.name}: documented param "
                            f"{param!r} not referenced as string literal "
                            f"in handler body"
                        )
        if violations:
            raise AssertionError(
                f"R378-L2: {len(violations)} documented POST param(s) "
                f"not consumed by handler:\n"
                + "\n".join(violations)
                + "\nFix: either consume the param in handler "
                "(e.g., ``request.form.get('X')``) or remove from "
                "OpenAPI ``parameters:`` block (orphan documentation), "
                "or add to PARAM_NAME_WHITELIST with rationale."
            )


class TestLayer3WhitelistMeaningful:
    """Layer 3: PARAM_NAME_WHITELIST 不为空 (机制运转证明)。"""

    def test_whitelist_not_empty(self):
        assert len(PARAM_NAME_WHITELIST) > 0, (
            "R378-L3: PARAM_NAME_WHITELIST should not be empty; at "
            "least the ``body`` wrapper name needs whitelisting as "
            "evidence the mechanism is in active use."
        )

    def test_whitelist_contains_body_wrapper(self):
        assert "body" in PARAM_NAME_WHITELIST, (
            "R378-L3: ``body`` must be in whitelist (it's a common "
            "Flasgger wrapper name for ``in: body`` schema and isn't "
            "a real consumed field)"
        )


class TestR378LineageMarker:
    def test_this_file_contains_r378_marker(self):
        text = Path(__file__).read_text(encoding="utf-8")
        assert "R378" in text

    def test_this_file_references_api_contract_lineage(self):
        text = Path(__file__).read_text(encoding="utf-8")
        for prior in ("R355", "R358", "R364", "R368"):
            assert prior in text, f"R378: must cite API contract lineage: {prior}"

    def test_this_file_marks_fifth_application(self):
        text = Path(__file__).read_text(encoding="utf-8")
        for kw in ("5th 应用", "工业化深化期巩固"):
            assert kw in text, f"R378: missing keyword: {kw!r}"

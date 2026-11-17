"""POST handler 必须真实消费 OpenAPI ``parameters`` 里文档化的字段名。

三层：至少三个 POST 带 ``parameters``；每个文档化 ``name`` 在 handler 体内被读取；
``PARAM_NAME_WHITELIST`` 非空。``type: file`` 按 ``extract_uploaded_images`` 规则查；
引用 ``BARK_OPTION_*`` 登记表时，表键及其驼峰名算已消费。
"""

from __future__ import annotations

import ast
from pathlib import Path

import yaml

from ai_intervention_agent import bark_options
from ai_intervention_agent.web_ui_routes._upload_helpers import is_image_field

REPO_ROOT = Path(__file__).resolve().parent.parent
ROUTES_DIR = REPO_ROOT / "src" / "ai_intervention_agent" / "web_ui_routes"

# Whitelist: param name 为 OpenAPI 占位结构，不是真实字段
PARAM_NAME_WHITELIST: set[str] = {
    # ``in: body`` schema 的 wrapper 名（Flasgger 习惯写法），schema 内
    # 的 properties 才是真实字段
    "body",
    # path parameter (e.g., ``/api/tasks/<task_id>``)，已通过 Flask
    # routing 自动绑定到 handler signature，不在 request body 内
    "task_id",
    "id",
    # query parameter，由 ``request.args.get`` 消费，不锁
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
    """``parameters:`` 块里的字段：``[(name, 位置, 类型), ...]``。

    Flasgger 把 docstring 里 ``---`` 之后的部分当 YAML 读，这里也一样。``in: body`` 的参数
    本身只是个 wrapper（名字多半是 ``body``），真实字段是 ``schema.properties`` 的键 (位置记为
    ``body``)；其余参数 (``formData`` / ``query`` / ``path``) 取 ``name`` 和 ``type``。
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
    """``type: file`` 的参数要按上传读取的规则查，不能只看函数体里有没有这个字符串。

    上传的图片由 ``extract_uploaded_images`` 读，它只读字段名以 ``IMAGE_FIELD_PREFIX`` 开头的
    文件。所以文档里的文件字段名必须是这样的名字，并且处理函数确实调用了那个读取函数。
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
"""``bark_options`` 里登记 Bark 可选参数名的两张表名。"""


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
    """提取函数体内所有 string literal（用作 dict key / kwarg），加上按登记表读取的参数名。"""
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
            f"only {len(with_params)} POST endpoints with "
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
                        # 上面按上传读取的规则查过了，函数体里有没有这个字符串说明不了什么
                        continue
                    if param not in consumed:
                        violations.append(
                            f"  {filename}:{fn.name}: documented param "
                            f"{param!r} not referenced as string literal "
                            f"in handler body"
                        )
        if violations:
            raise AssertionError(
                f"{len(violations)} documented POST param(s) "
                f"not consumed by handler:\n"
                + "\n".join(violations)
                + "\nFix: either consume the param in handler "
                "(e.g., ``request.form.get('X')``) or remove from "
                "OpenAPI ``parameters:`` block (orphan documentation), "
                "or add to PARAM_NAME_WHITELIST with rationale."
            )


class TestLayer3WhitelistMeaningful:
    """Layer 3: PARAM_NAME_WHITELIST 不为空（机制运转证明）。"""

    def test_whitelist_not_empty(self):
        assert len(PARAM_NAME_WHITELIST) > 0, (
            "PARAM_NAME_WHITELIST should not be empty; at "
            "least the ``body`` wrapper name needs whitelisting as "
            "evidence the mechanism is in active use."
        )

    def test_whitelist_contains_body_wrapper(self):
        assert "body" in PARAM_NAME_WHITELIST, (
            "``body`` must be in whitelist (it's a common "
            "Flasgger wrapper name for ``in: body`` schema and isn't "
            "a real consumed field)"
        )

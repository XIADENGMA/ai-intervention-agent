"""``/api/...`` 路由函数的 docstring 必须含 Flasgger OpenAPI 块。

每个 endpoint 的 docstring 需要 ``---``、``tags:``、``responses:``。
Flasgger 靠这三项生成 Swagger；缺了则 Web 和 VS Code 客户端只能翻源码。

三层检查：``web_ui_routes/`` 与四个路由文件存在；每个 endpoint 含三件套；
``DOCSTRING_WHITELIST`` 必须为空（无永久豁免）。
"""

from __future__ import annotations

import ast
from pathlib import Path

REPO_ROOT = Path(__file__).resolve().parent.parent
ROUTES_DIR = REPO_ROOT / "src" / "ai_intervention_agent" / "web_ui_routes"

# Whitelist: endpoints 豁免 OpenAPI 注解的合理原因（理想情况是空集合）
DOCSTRING_WHITELIST: dict[str, str] = {
    # (endpoint, reason)
    # 当前为空：要求 100% endpoint 都有完整 OpenAPI 注解
}


def _extract_route_path(decorator: ast.expr) -> str | None:
    """从 ``@self.app.route("/api/...", methods=[...])`` 装饰器 AST 节点
    抽取 endpoint 字符串。返回 ``None`` 如果不是 route 装饰器。"""
    if not isinstance(decorator, ast.Call):
        return None
    func = decorator.func
    if not isinstance(func, ast.Attribute):
        return None
    if func.attr != "route":
        return None
    if not decorator.args:
        return None
    first_arg = decorator.args[0]
    if not isinstance(first_arg, ast.Constant):
        return None
    if not isinstance(first_arg.value, str):
        return None
    if not first_arg.value.startswith("/api/"):
        return None
    return first_arg.value


def _collect_endpoints() -> list[tuple[str, str, str, str]]:
    """返回 ``[(file, endpoint, fn_name, docstring), ...]`` via AST walk."""
    results: list[tuple[str, str, str, str]] = []
    for py_file in sorted(ROUTES_DIR.glob("*.py")):
        if py_file.name == "__init__.py":
            continue
        tree = ast.parse(py_file.read_text(encoding="utf-8"), filename=str(py_file))
        for node in ast.walk(tree):
            if not isinstance(node, (ast.FunctionDef, ast.AsyncFunctionDef)):
                continue
            for dec in node.decorator_list:
                path = _extract_route_path(dec)
                if path is None:
                    continue
                doc = ast.get_docstring(node) or ""
                results.append((py_file.name, path, node.name, doc))
                break
    return results


class TestLayer1AnchorRoutesDirAndFiles:
    """routes 目录存在，且含 feedback、task、system、notification 四个模块。"""

    def test_routes_dir_exists(self):
        assert ROUTES_DIR.is_dir()

    def test_four_route_files_present(self):
        names = {p.name for p in ROUTES_DIR.glob("*.py")}
        for required in ("feedback.py", "task.py", "system.py", "notification.py"):
            assert required in names, f"missing {required}"


class TestLayer2OpenAPICoverage:
    """每个 endpoint docstring 含 ``---``、``tags:``、``responses:``。"""

    def test_every_endpoint_has_openapi_docs(self, subtests):
        endpoints = _collect_endpoints()
        assert len(endpoints) >= 20, (
            f"route regex only matched {len(endpoints)} endpoints "
            f"— expected >= 20. Regex likely broken."
        )
        missing: list[str] = []
        for file, endpoint, fn_name, docstring in endpoints:
            with subtests.test(file=file, endpoint=endpoint):
                if endpoint in DOCSTRING_WHITELIST:
                    continue
                violations: list[str] = []
                if "---" not in docstring:
                    violations.append("missing ``---`` YAML separator")
                if "tags:" not in docstring:
                    violations.append("missing ``tags:`` field")
                if "responses:" not in docstring:
                    violations.append("missing ``responses:`` field")
                if violations:
                    missing.append(
                        f"  {file}:{fn_name} ({endpoint}): " + ", ".join(violations)
                    )
        if missing:
            raise AssertionError(
                f"{len(missing)} endpoint(s) lack OpenAPI "
                f"docstring annotations:\n"
                + "\n".join(missing)
                + "\nFix: add ``---\\ntags:\\n  - Group\\nresponses:\\n  "
                "200:\\n    description: ...\\n    schema: ...`` block "
                "to docstring (Flasgger picks this up to generate "
                "Swagger UI)."
            )


class TestLayer3WhitelistMustBeEmpty:
    """``DOCSTRING_WHITELIST`` 必须为空。"""

    def test_whitelist_is_empty(self):
        if DOCSTRING_WHITELIST:
            raise AssertionError(
                f"DOCSTRING_WHITELIST has {len(DOCSTRING_WHITELIST)} "
                f"entries; ideal is 0. Either fix the endpoints to add "
                f"OpenAPI docstring annotations or document why a "
                f"persistent exemption is justified.\n"
                f"Current whitelist: {DOCSTRING_WHITELIST}"
            )

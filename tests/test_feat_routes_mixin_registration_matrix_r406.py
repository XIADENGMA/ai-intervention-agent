"""Flask Mixin 路由注册矩阵不变量。

Web 路由由五个 Mixin（Task / Feedback / Notification / Static / System）经多重继承挂到
``WebFeedbackUI``。每个 Mixin 提供 ``_setup_<name>_routes``，``setup_routes`` 显式调用它们。

四方须一致：``web_ui_routes/__init__.py`` 的 ``__all__``、``WebFeedbackUI`` 父类、
``setup_routes`` 里的 ``self._setup_X_routes()`` 调用、各 Mixin 文件中的 setup 方法定义。
漏注册时 handler 存在但 Flask 未登记，访问返回 404。
"""

from __future__ import annotations

import ast
import re
from pathlib import Path

REPO_ROOT = Path(__file__).resolve().parent.parent
ROUTES_INIT = (
    REPO_ROOT / "src" / "ai_intervention_agent" / "web_ui_routes" / "__init__.py"
)
WEB_UI_PY = REPO_ROOT / "src" / "ai_intervention_agent" / "web_ui.py"
ROUTES_DIR = REPO_ROOT / "src" / "ai_intervention_agent" / "web_ui_routes"

# Mixin 名称约定：<Name>RoutesMixin 对应 _setup_<name>_routes 方法。
# 转换规则：TaskRoutesMixin → _setup_task_routes
_MIXIN_SUFFIX = "RoutesMixin"
_SETUP_PREFIX = "_setup_"
_SETUP_SUFFIX = "_routes"


def _mixin_to_setup_name(mixin_name: str) -> str:
    """``TaskRoutesMixin`` → ``_setup_task_routes``."""
    base = mixin_name.removesuffix(_MIXIN_SUFFIX)
    return f"{_SETUP_PREFIX}{base.lower()}{_SETUP_SUFFIX}"


def _setup_to_mixin_name(setup_name: str) -> str:
    """``_setup_task_routes`` → ``TaskRoutesMixin``."""
    base = setup_name.removeprefix(_SETUP_PREFIX).removesuffix(_SETUP_SUFFIX)
    return f"{base.capitalize()}{_MIXIN_SUFFIX}"


def _parse_all_from_init() -> list[str]:
    """从 web_ui_routes/__init__.py 提取 __all__ 列表（只含 ...RoutesMixin）。"""
    text = ROUTES_INIT.read_text(encoding="utf-8")
    tree = ast.parse(text)
    for node in ast.walk(tree):
        if (
            isinstance(node, ast.Assign)
            and any(isinstance(t, ast.Name) and t.id == "__all__" for t in node.targets)
            and isinstance(node.value, (ast.List, ast.Tuple))
        ):
            return [
                elt.value
                for elt in node.value.elts
                if isinstance(elt, ast.Constant)
                and isinstance(elt.value, str)
                and elt.value.endswith(_MIXIN_SUFFIX)
            ]
    return []


def _parse_webfeedbackui_parents() -> list[str]:
    """从 web_ui.py 的 ``class WebFeedbackUI(...)`` 提取所有 ...RoutesMixin 父类。"""
    text = WEB_UI_PY.read_text(encoding="utf-8")
    tree = ast.parse(text)
    for node in ast.walk(tree):
        if isinstance(node, ast.ClassDef) and node.name == "WebFeedbackUI":
            return [
                base.id
                for base in node.bases
                if isinstance(base, ast.Name) and base.id.endswith(_MIXIN_SUFFIX)
            ]
    return []


def _parse_setup_calls_in_setup_routes() -> list[str]:
    """从 web_ui.py 的 ``setup_routes`` 方法提取所有 self._setup_X_routes() 调用。"""
    text = WEB_UI_PY.read_text(encoding="utf-8")
    pattern = re.compile(r"self\.(_setup_\w+_routes)\s*\(")
    return list(dict.fromkeys(pattern.findall(text)))


def _find_setup_methods_in_mixin_files() -> dict[str, str]:
    """扫描 web_ui_routes/*.py，返回 {method_name: file_name}。"""
    out: dict[str, str] = {}
    for py_file in sorted(ROUTES_DIR.glob("*.py")):
        if py_file.name in {"__init__.py", "_upload_helpers.py"}:
            continue
        try:
            text = py_file.read_text(encoding="utf-8")
            tree = ast.parse(text)
        except (OSError, SyntaxError):
            continue
        for node in ast.walk(tree):
            if (
                isinstance(node, (ast.FunctionDef, ast.AsyncFunctionDef))
                and node.name.startswith(_SETUP_PREFIX)
                and node.name.endswith(_SETUP_SUFFIX)
            ):
                out[node.name] = py_file.name
    return out


class TestLayer1Anchor:
    """``__all__`` 至少列出五个 RoutesMixin。"""

    def test_at_least_5_mixins_in_all(self):
        mixins = _parse_all_from_init()
        assert len(mixins) >= 5, (
            f"__init__.py __all__ has only {len(mixins)} Mixin(s) "
            f"({mixins}), expected >= 5. AST parsing may be broken or "
            f"Mixin 命名约定改变。"
        )

    def test_webfeedbackui_class_found(self):
        parents = _parse_webfeedbackui_parents()
        assert len(parents) >= 5, (
            f"WebFeedbackUI has only {len(parents)} ...RoutesMixin "
            f"parent(s) ({parents}), expected >= 5. AST extraction may be "
            f"broken or class structure changed."
        )

    def test_setup_calls_found(self):
        calls = _parse_setup_calls_in_setup_routes()
        assert len(calls) >= 5, (
            f"web_ui.py setup_routes() has only {len(calls)} "
            f"_setup_X_routes() call(s) ({calls}), expected >= 5."
        )


class TestLayer2AllVsParentConsistency:
    """``__all__`` 与 ``WebFeedbackUI`` 父类列表一致。"""

    def test_all_mixins_in_parent_classes(self):
        all_mixins = set(_parse_all_from_init())
        parent_mixins = set(_parse_webfeedbackui_parents())
        missing_in_parents = all_mixins - parent_mixins
        assert not missing_in_parents, (
            f"Mixin(s) in __all__ but not in WebFeedbackUI parents: "
            f"{sorted(missing_in_parents)}\n"
            f"This causes the Mixin to be exported but never integrated → "
            f"its routes are never registered."
        )

    def test_parent_mixins_in_all(self):
        all_mixins = set(_parse_all_from_init())
        parent_mixins = set(_parse_webfeedbackui_parents())
        missing_in_all = parent_mixins - all_mixins
        assert not missing_in_all, (
            f"Mixin(s) in WebFeedbackUI parents but not in "
            f"__all__: {sorted(missing_in_all)}\n"
            f"This causes IDE autocomplete to miss the Mixin and external "
            f"importers (e.g., tests) to face ImportError on `from "
            f"web_ui_routes import XRoutesMixin`."
        )


class TestLayer3SetupCallsVsMethodExistence:
    """``setup_routes`` 每次调用都有对应 Mixin 方法。"""

    def test_every_setup_call_has_method_definition(self, subtests):
        setup_calls = _parse_setup_calls_in_setup_routes()
        defined_methods = _find_setup_methods_in_mixin_files()
        violations: list[str] = []
        for call in setup_calls:
            with subtests.test(call=call):
                if call not in defined_methods:
                    violations.append(
                        f"  {call}: called in WebFeedbackUI.setup_routes "
                        f"but no Mixin file defines this method"
                    )
        if violations:
            raise AssertionError(
                f"{len(violations)} setup call(s) without "
                f"backing method:\n" + "\n".join(violations) + "\n"
                "\nThis causes AttributeError at startup when "
                "setup_routes() is invoked."
            )

    def test_every_setup_call_corresponds_to_a_parent_mixin(self, subtests):
        setup_calls = _parse_setup_calls_in_setup_routes()
        parent_mixins = set(_parse_webfeedbackui_parents())
        violations: list[str] = []
        for call in setup_calls:
            with subtests.test(call=call):
                expected_mixin = _setup_to_mixin_name(call)
                if expected_mixin not in parent_mixins:
                    violations.append(
                        f"  {call} → expected Mixin {expected_mixin} not in "
                        f"WebFeedbackUI parents (parents: {sorted(parent_mixins)})"
                    )
        if violations:
            raise AssertionError(
                f"{len(violations)} setup call(s) without "
                f"corresponding Mixin in parent classes:\n" + "\n".join(violations)
            )


class TestLayer4NoOrphanSetupMethods:
    """每个 Mixin 的 setup 方法都被 ``setup_routes`` 调用。"""

    def test_every_defined_setup_method_is_called(self, subtests):
        setup_calls = set(_parse_setup_calls_in_setup_routes())
        defined_methods = _find_setup_methods_in_mixin_files()
        violations: list[str] = []
        for method, file_name in defined_methods.items():
            with subtests.test(method=method, file=file_name):
                if method not in setup_calls:
                    violations.append(
                        f"  {file_name}::{method}: defined but never called "
                        f"in WebFeedbackUI.setup_routes (dead code, routes "
                        f"are silently not registered)"
                    )
        if violations:
            raise AssertionError(
                f"{len(violations)} orphan setup method(s):\n"
                + "\n".join(violations)
                + "\n"
                "\nFix: add `self.{method}()` to WebFeedbackUI."
                "setup_routes(), or remove the orphan method if it's dead "
                "code."
            )

    def test_each_mixin_has_exactly_one_setup_method(self, subtests):
        all_mixins = _parse_all_from_init()
        defined_methods = _find_setup_methods_in_mixin_files()
        defined_method_names = set(defined_methods.keys())
        violations: list[str] = []
        for mixin in all_mixins:
            expected_setup = _mixin_to_setup_name(mixin)
            with subtests.test(mixin=mixin, expected=expected_setup):
                if expected_setup not in defined_method_names:
                    violations.append(
                        f"  {mixin}: expected setup method "
                        f"{expected_setup} not defined in any Mixin file"
                    )
        if violations:
            raise AssertionError(
                f"{len(violations)} Mixin(s) violating "
                f"naming convention (<Name>RoutesMixin should have "
                f"_setup_<name>_routes method):\n" + "\n".join(violations)
            )

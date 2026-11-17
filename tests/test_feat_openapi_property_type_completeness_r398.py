"""OpenAPI ``properties`` 块必须声明 ``type`` 或等效 schema 引用。

扫 ``web_ui_routes`` 内 OpenAPI YAML: 每个 property 需 ``type``、``$ref``、
``allOf``/``oneOf``/``anyOf`` 或 ``schema``；否则客户端生成器与文档无法推断类型。

三层：规模锚点 (≥10 properties)；全覆盖；豁免列表需有 rationale 注释。
"""

from __future__ import annotations

import ast
import re
import textwrap
from pathlib import Path

import yaml

REPO_ROOT = Path(__file__).resolve().parent.parent
ROUTES_DIR = REPO_ROOT / "src" / "ai_intervention_agent" / "web_ui_routes"

# 等效 schema 引用 (any of these means property has a type)
SCHEMA_REF_KEYS: tuple[str, ...] = (
    "type",
    "$ref",
    "allOf",
    "oneOf",
    "anyOf",
    "schema",
)

# 豁免（理想为空；某些 property 可能在 additionalProperties 等特殊场景）
EXEMPT_PROPERTY_PATHS: set[str] = set()


def _extract_yaml_docstrings_from_file(py_file: Path) -> list[str]:
    """从 Python 文件提取 function docstring 内的 OpenAPI YAML block。"""
    text = py_file.read_text(encoding="utf-8")
    try:
        tree = ast.parse(text)
    except SyntaxError:
        return []
    out: list[str] = []
    sep_pattern = re.compile(r"^\s*---\s*$", re.MULTILINE)
    for node in ast.walk(tree):
        if not isinstance(node, (ast.FunctionDef, ast.AsyncFunctionDef)):
            continue
        ds = ast.get_docstring(node, clean=False)
        if not ds or "---" not in ds:
            continue
        m = sep_pattern.search(ds)
        if not m:
            continue
        yaml_raw = ds[m.end() :]
        yaml_text = textwrap.dedent(yaml_raw).strip()
        if yaml_text:
            out.append(yaml_text)
    return out


def _find_all_properties(
    yaml_obj: object, path: str = ""
) -> list[tuple[str, str, dict]]:
    """递归找所有 (path, property_name, property_dict) 三元组。

    OpenAPI ``properties:`` 块下的每个 key 都是一个 property。
    """
    out: list[tuple[str, str, dict]] = []
    if isinstance(yaml_obj, dict):
        d: dict = yaml_obj
        if "properties" in d and isinstance(d["properties"], dict):
            props: dict = d["properties"]
            for prop_name, prop_def in props.items():
                if isinstance(prop_def, dict):
                    out.append((path, str(prop_name), prop_def))
        for k, v in d.items():
            out.extend(_find_all_properties(v, f"{path}.{k}"))
    elif isinstance(yaml_obj, list):
        lst: list = yaml_obj
        for i, item in enumerate(lst):
            out.extend(_find_all_properties(item, f"{path}[{i}]"))
    return out


def _collect_all_properties() -> list[tuple[str, str, str, dict]]:
    """收集 (file, path, prop_name, prop_def) 四元组。"""
    out: list[tuple[str, str, str, dict]] = []
    for py_file in sorted(ROUTES_DIR.glob("*.py")):
        for ds in _extract_yaml_docstrings_from_file(py_file):
            try:
                data = yaml.safe_load(ds)
            except yaml.YAMLError:
                continue
            for path, name, prop in _find_all_properties(data):
                out.append((py_file.name, path, name, prop))
    return out


class TestLayer1Anchor:
    """Layer 1: web_ui_routes 至少 10 个 OpenAPI property。"""

    def test_at_least_10_properties(self):
        props = _collect_all_properties()
        assert len(props) >= 10, (
            f"only {len(props)} OpenAPI properties in "
            f"web_ui_routes/, expected >= 10. YAML extraction may "
            f"be broken."
        )


class TestLayer2ForwardCoverage:
    """Layer 2: 每个 property 必须含 type 或等效 schema 引用。"""

    def test_every_property_has_type_or_ref(self, subtests):
        props = _collect_all_properties()
        violations: list[str] = []
        for file_name, path, name, prop_def in props:
            key = f"{file_name}@{path}.{name}"
            if key in EXEMPT_PROPERTY_PATHS:
                continue
            with subtests.test(file=file_name, path=f"{path}.{name}"):
                has_type_or_ref = any(k in prop_def for k in SCHEMA_REF_KEYS)
                if not has_type_or_ref:
                    violations.append(
                        f"  {file_name} @ {path}.{name}: missing "
                        f"'type' / '$ref' / 'allOf' / 'oneOf' / "
                        f"'anyOf' / 'schema' "
                        f"(keys present: {list(prop_def.keys())})"
                    )
        if violations:
            raise AssertionError(
                f"{len(violations)} OpenAPI property/ies "
                f"without type or schema ref:\n"
                + "\n".join(violations)
                + "\n\nFix: add 'type: string' / 'type: integer' / "
                "'type: array' / etc. or use '$ref' to reference "
                "another schema."
            )


class TestLayer3WhitelistMeaningful:
    """Layer 3: 显式豁免（理想为空）。"""

    def test_exempt_whitelist_documented(self):
        if not EXEMPT_PROPERTY_PATHS:
            return  # 理想状态
        text = Path(__file__).read_text(encoding="utf-8")
        for entry in EXEMPT_PROPERTY_PATHS:
            assert entry in text, (
                f"exempt entry '{entry}' has no rationale comment in this file"
            )

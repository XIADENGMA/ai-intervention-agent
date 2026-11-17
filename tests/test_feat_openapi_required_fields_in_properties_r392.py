"""OpenAPI docstrings: every name in ``required`` must appear under sibling ``properties``.

Scans Flasgger YAML in ``web_ui_routes/*.py``. Missing keys break Swagger UI and generators.

Layers: enough ``required`` blocks exist; each required field is declared in ``properties``;
exemptions in ``EXEMPT_REQUIRED_NAMES`` must be documented in this file.
"""

from __future__ import annotations

import ast
import re
import textwrap
from pathlib import Path

import yaml

REPO_ROOT = Path(__file__).resolve().parent.parent
ROUTES_DIR = REPO_ROOT / "src" / "ai_intervention_agent" / "web_ui_routes"

# 豁免：required name 在 nested schema / $ref / inherited 处，不在 same-level properties
# (理想状态为空; 当前为 0)
EXEMPT_REQUIRED_NAMES: set[str] = set()


def _extract_yaml_docstrings_from_file(py_file: Path) -> list[str]:
    """从 Python 文件提取所有 function/method docstring 内的 OpenAPI YAML block。

    Flasgger 规范：docstring 中以 ``---`` 单独一行（允许任意缩进）起始的
    部分是 OpenAPI YAML。
    """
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
        # 取 --- 之后的内容
        yaml_raw = ds[m.end() :]
        # docstring 内部统一缩进（函数体缩进 12 spaces 等），dedent 去掉
        yaml_text = textwrap.dedent(yaml_raw).strip()
        if yaml_text:
            out.append(yaml_text)
    return out


def _find_required_properties_pairs(
    yaml_obj: object, path: str = ""
) -> list[tuple[str, list[str], dict]]:
    """递归遍历 OpenAPI dict 找所有 (path, required-list, properties-dict) 三元组。

    返回每个有 ``required`` 块的 schema 同级 ``properties`` 字典。
    """
    out: list[tuple[str, list[str], dict]] = []
    if isinstance(yaml_obj, dict):
        d: dict = yaml_obj
        if "required" in d and "properties" in d:
            req = d.get("required")
            props = d.get("properties")
            if isinstance(req, list) and isinstance(props, dict):
                out.append((path, [str(x) for x in req], props))
        for k, v in d.items():
            out.extend(_find_required_properties_pairs(v, f"{path}.{k}"))
    elif isinstance(yaml_obj, list):
        lst: list = yaml_obj
        for i, item in enumerate(lst):
            out.extend(_find_required_properties_pairs(item, f"{path}[{i}]"))
    return out


def _collect_all_pairs() -> list[tuple[str, str, list[str], dict]]:
    """遍历 web_ui_routes/*.py 收集 (file, path, required, properties) 四元组。"""
    out: list[tuple[str, str, list[str], dict]] = []
    for py_file in sorted(ROUTES_DIR.glob("*.py")):
        for ds in _extract_yaml_docstrings_from_file(py_file):
            try:
                data = yaml.safe_load(ds)
            except yaml.YAMLError:
                continue
            for path, req, props in _find_required_properties_pairs(data):
                out.append((py_file.name, path, req, props))
    return out


class TestLayer1Anchor:
    """Layer 1: web_ui_routes 至少 3 个 required/properties 对（整体规模检查）。"""

    def test_at_least_3_required_blocks(self):
        pairs = _collect_all_pairs()
        assert len(pairs) >= 3, (
            f"only {len(pairs)} required/properties pair(s) "
            f"in web_ui_routes/, expected >= 3. OpenAPI docstring "
            f"discovery / YAML extraction may be broken."
        )


class TestLayer2ForwardCoverage:
    """Layer 2: 每个 required 列出的字段必须在同级 properties 内被声明。"""

    def test_every_required_field_in_properties(self, subtests):
        pairs = _collect_all_pairs()
        violations: list[str] = []
        for file_name, path, required, properties in pairs:
            for field in required:
                if field in EXEMPT_REQUIRED_NAMES:
                    continue
                with subtests.test(file=file_name, path=path, field=field):
                    if field not in properties:
                        violations.append(
                            f"  {file_name} @ {path}: required field "
                            f"'{field}' not in properties "
                            f"(props keys: {list(properties.keys())})"
                        )
        if violations:
            raise AssertionError(
                f"{len(violations)} required field(s) missing "
                f"from properties:\n"
                + "\n".join(violations)
                + "\n\nFix: either add the field to the same-level "
                "properties block, or remove it from required, or "
                "add to EXEMPT_REQUIRED_NAMES with rationale."
            )


class TestLayer3WhitelistMeaningful:
    """Layer 3: EXEMPT_REQUIRED_NAMES 必须有 rationale（当前为空，future-proof）。"""

    def test_exempt_whitelist_is_empty_or_documented(self):
        if not EXEMPT_REQUIRED_NAMES:
            return  # 理想状态
        # 如果有豁免，必须有对应的 rationale 文档
        text = Path(__file__).read_text(encoding="utf-8")
        for entry in EXEMPT_REQUIRED_NAMES:
            assert entry in text, (
                f"exempt name '{entry}' has no rationale comment in this test file"
            )

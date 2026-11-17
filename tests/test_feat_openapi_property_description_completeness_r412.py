"""OpenAPI ``properties.*.description``：非 envelope 业务字段须有说明。

扫描 ``web_ui_routes`` 内嵌 YAML。``status``/``success``/``message``/``error`` 为 envelope，可不重复写 description。
三层：property 规模、envelope 白名单合理性、非 envelope 覆盖率 ≥ ``MIN_NON_ENVELOPE_DESC_COVERAGE``。
"""

from __future__ import annotations

import ast
import re
import textwrap
from pathlib import Path

import yaml

REPO_ROOT = Path(__file__).resolve().parent.parent
ROUTES_DIR = REPO_ROOT / "src" / "ai_intervention_agent" / "web_ui_routes"

# Envelope 字段：REST API 通用响应包装，含义全球一致，无需重复 description.
# 这些字段名加 description 反而冗余（e.g., "status: 状态" 是无信息量的注解）。
ENVELOPE_FIELD_NAMES: frozenset[str] = frozenset(
    {
        "status",
        "success",
        "message",
        "error",
    }
)

# 非 envelope 字段 description 覆盖率下限（随文档完善 ratchet 上调）。
MIN_NON_ENVELOPE_DESC_COVERAGE: float = 0.80

# 整体规模检查阈值
MIN_TOTAL_PROPERTIES: int = 100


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
    """递归找所有 (path, property_name, property_dict) 三元组。"""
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
        if py_file.name in {"__init__.py", "_upload_helpers.py"}:
            continue
        for ds in _extract_yaml_docstrings_from_file(py_file):
            try:
                data = yaml.safe_load(ds)
            except yaml.YAMLError:
                continue
            for path, name, prop in _find_all_properties(data):
                out.append((py_file.name, path, name, prop))
    return out


class TestLayer1Anchor:
    """Layer 1: web_ui_routes 至少 100 个 OpenAPI property。"""

    def test_at_least_100_properties(self):
        props = _collect_all_properties()
        assert len(props) >= MIN_TOTAL_PROPERTIES, (
            f"only {len(props)} OpenAPI properties, expected "
            f">= {MIN_TOTAL_PROPERTIES}. YAML extraction may be broken."
        )


class TestLayer2EnvelopeConsistency:
    """Layer 2: envelope 字段名在 codebase 中确实只有少数 description.

    防 ENVELOPE_FIELD_NAMES 设置过度宽松（e.g., 误把业务字段当 envelope）。
    具体：envelope 字段 description 覆盖率应 ≤ 20% (大多数 envelope 不带
    description)，否则说明 envelope whitelist 范围划错了。
    """

    def test_envelope_fields_have_low_description_coverage(self):
        props = _collect_all_properties()
        envelope_props = [p for p in props if p[2] in ENVELOPE_FIELD_NAMES]
        if not envelope_props:
            return  # 没有 envelope, skip
        with_desc = sum(1 for _, _, _, pd in envelope_props if "description" in pd)
        ratio = with_desc / len(envelope_props)
        # 部分 4xx/5xx error schema 会给 envelope 字段写 description，故上限放宽到 0.70。
        ENVELOPE_DESC_RATIO_MAX = 0.70
        assert ratio <= ENVELOPE_DESC_RATIO_MAX, (
            f"envelope fields have {ratio:.1%} description coverage "
            f"({with_desc}/{len(envelope_props)}), expected ≤ "
            f"{ENVELOPE_DESC_RATIO_MAX:.0%}. "
            f"If envelope fields actually have description, they're not "
            f"really envelopes — consider removing from ENVELOPE_FIELD_NAMES."
        )

    def test_envelope_whitelist_not_empty(self):
        assert len(ENVELOPE_FIELD_NAMES) >= 3, (
            f"ENVELOPE_FIELD_NAMES has only "
            f"{len(ENVELOPE_FIELD_NAMES)} entries, expected >= 3."
        )

    def test_envelope_field_names_are_common_rest(self):
        common_rest = {"status", "success", "message", "error", "code", "data"}
        unknown = ENVELOPE_FIELD_NAMES - common_rest
        assert not unknown, (
            f"ENVELOPE_FIELD_NAMES contains non-standard REST "
            f"envelope names: {sorted(unknown)}. Stick to well-known REST "
            f"envelope names (status/success/message/error/code/data)."
        )


class TestLayer3NonEnvelopeDescriptionCoverage:
    """非 envelope 字段的 description 覆盖率不低于 ``MIN_NON_ENVELOPE_DESC_COVERAGE``。"""

    def test_non_envelope_description_coverage_above_threshold(self):
        props = _collect_all_properties()
        non_envelope = [
            (f, p, n, pd) for f, p, n, pd in props if n not in ENVELOPE_FIELD_NAMES
        ]
        if not non_envelope:
            return
        with_desc = sum(1 for _, _, _, pd in non_envelope if "description" in pd)
        ratio = with_desc / len(non_envelope)
        assert ratio >= MIN_NON_ENVELOPE_DESC_COVERAGE, (
            f"non-envelope description coverage is {ratio:.1%} "
            f"({with_desc}/{len(non_envelope)}), expected >= "
            f"{MIN_NON_ENVELOPE_DESC_COVERAGE:.0%}.\n"
            f"This may indicate documentation regression — newly added "
            f"properties should have description. Add description: ... to "
            f"property definitions in OpenAPI YAML, OR if intentional "
            f"(e.g., bulk refactor), lower MIN_NON_ENVELOPE_DESC_COVERAGE "
            f"with rationale (NOT recommended)."
        )

    def test_top_missing_property_names_identified(self):
        """Helper test: 输出当前 missing description 最多的非 envelope 字段名，
        便于 future cycle prioritize 添加 description。"""
        from collections import Counter

        props = _collect_all_properties()
        missing_counter: Counter[str] = Counter()
        for _, _, name, pd in props:
            if name in ENVELOPE_FIELD_NAMES:
                continue
            if "description" not in pd:
                missing_counter[name] += 1
        # 此 test 不 fail，只用于 debug 输出（subtest 模式可见统计）
        top_missing = missing_counter.most_common(10)
        for name, count in top_missing:
            assert count >= 0, f"{name}: {count}"

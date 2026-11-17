r"""``config.toml.default`` 注释里的数值范围须与 ``SECTION_MODELS`` 钳位一致。

只覆盖 TOML 模板（v1.5+ 随包分发 TOML；JSONC 样例已移除，旧文件仍可由
``config_manager`` 迁移）。

- 复用 ``test_config_docs_range_parity._introspect_field_bounds``，不硬编码边界。
- 注释形如 ``range [lo, hi]`` 或 ``范围 [lo, hi]``，其后 5 行内找 ``key = val``。
- 注释未写范围的字段跳过；写了范围的必须与 introspect 结果一致。
"""

from __future__ import annotations

import re
import sys
import unittest
from pathlib import Path

REPO_ROOT = Path(__file__).resolve().parent.parent
if str(REPO_ROOT) not in sys.path:
    sys.path.insert(0, str(REPO_ROOT))

from ai_intervention_agent.shared_types import SECTION_MODELS
from tests.test_config_docs_range_parity import (
    _introspect_field_bounds,
)

DEFAULT_FILES = {
    "toml": REPO_ROOT / "config.toml.default",
}

# 接受英文 ``range [lo, hi]`` 与中文 ``范围 [lo, hi]``，整数 / 简单浮点都兼容
RANGE_RE = re.compile(
    r"(?:range|范围)\s*[`'\"]?\[\s*([\d.]+)\s*,\s*([\d.]+)\s*\][`'\"]?",
    re.IGNORECASE,
)
# TOML 风格 ``key = val``
KEY_TOML_RE = re.compile(r"^\s*([a-z_][a-z0-9_]*)\s*=")
# section header：TOML 是 ``[section]`` 或 ``[[section]]``
SECTION_TOML_RE = re.compile(r"^\s*\[\[?([a-z_][a-z0-9_]*)\]\]?\s*$")

# 单行最多向后看几行找紧邻的字段定义：覆盖跨多行注释，但不跨越到下一个字段
KEY_LOOKAHEAD_LINES = 6


def _parse_default_ranges(
    path: Path, fmt: str
) -> dict[str, dict[str, tuple[float, float]]]:
    r"""扫一份 default 文件，输出 ``{section: {key: (lo, hi)}}``，仅覆盖注释里写了范围的字段。"""
    if fmt != "toml":
        raise ValueError(
            f"仅支持 toml 模板解析；收到 fmt={fmt!r}（仅作为接口安全网）",
        )
    text = path.read_text(encoding="utf-8")
    lines = text.splitlines()
    section_re = SECTION_TOML_RE
    key_re = KEY_TOML_RE

    sections: dict[str, dict[str, tuple[float, float]]] = {}
    current_section: str | None = None

    for i, raw in enumerate(lines):
        sm = section_re.match(raw)
        if sm:
            current_section = sm.group(1)
            sections.setdefault(current_section, {})
            continue
        rm = RANGE_RE.search(raw)
        if rm and current_section is not None:
            lo_str, hi_str = rm.group(1), rm.group(2)
            lo: float = float(lo_str) if "." in lo_str else int(lo_str)
            hi: float = float(hi_str) if "." in hi_str else int(hi_str)
            for j in range(i + 1, min(i + 1 + KEY_LOOKAHEAD_LINES, len(lines))):
                km = key_re.match(lines[j])
                if km:
                    sections[current_section][km.group(1)] = (lo, hi)
                    break
    return sections


class TestDefaultConfigRangeParity(unittest.TestCase):
    """``config.toml.default`` 注释里 ``range/范围 [..]`` 必须 = ``SECTION_MODELS`` 反推边界。"""

    def setUp(self) -> None:
        self.code_bounds = {
            section: _introspect_field_bounds(model)
            for section, model in SECTION_MODELS.items()
        }
        # Sanity check：introspect 至少要拿到一些字段，否则我们没有在测真实 invariant
        total_bounded = sum(len(b) for b in self.code_bounds.values())
        self.assertGreater(total_bounded, 0)

    def _assert_default_matches(self, fmt: str) -> None:
        path = DEFAULT_FILES[fmt]
        default_ranges = _parse_default_ranges(path, fmt)

        # Sanity check：至少要从 default 里抽到几条 range 注释，否则 _parse 算法可能错
        total_ranges = sum(len(v) for v in default_ranges.values())
        self.assertGreater(
            total_ranges,
            5,
            f"{path.name} 抽到的 range 注释数量异常少（{total_ranges}）—— "
            f"_parse_default_ranges 可能解析错了，请先检查正则",
        )

        for section, code_kvs in self.code_bounds.items():
            for key, (lo, hi) in code_kvs.items():
                default_kvs = default_ranges.get(section, {})
                if key not in default_kvs:
                    # default 注释里没写范围（比如 host、language）则静默跳过
                    continue
                default_lo, default_hi = default_kvs[key]
                with self.subTest(fmt=fmt, section=section, key=key):
                    self.assertEqual(
                        (default_lo, default_hi),
                        (lo, hi),
                        f"{path.name}::[{section}].{key}: default 注释 "
                        f"range/范围 [{default_lo}, {default_hi}] but "
                        f"shared_types.SECTION_MODELS::{section}.{key} clamps to "
                        f"[{lo}, {hi}]. Either update the default-config inline "
                        f"comment or update _clamp_int(...) bounds so they stay "
                        f"in lockstep.",
                    )

    def test_toml_default_matches_introspected_ranges(self) -> None:
        self._assert_default_matches("toml")


if __name__ == "__main__":
    unittest.main()

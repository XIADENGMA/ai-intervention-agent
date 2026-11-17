"""OpenAPI 非 envelope 字段的 description 覆盖率 ratchet（≥ 70%）。

1. ``MIN_NON_ENVELOPE_DESC_COVERAGE``（见 completeness 测试模块）≥ 0.70，不得回退。
2. 当前代码库实际非 envelope 字段带 description 的比例 ≥ 70%。
"""

from __future__ import annotations

import importlib
import sys
from pathlib import Path

REPO_ROOT = Path(__file__).resolve().parent.parent
TESTS_DIR = REPO_ROOT / "tests"

sys.path.insert(0, str(TESTS_DIR))


def _import_module():
    """Import completeness test module for MIN_NON_ENVELOPE_DESC_COVERAGE."""
    return importlib.import_module(
        "test_feat_openapi_property_description_completeness_r412"
    )


class TestLayer1RatchetThresholdUplifted:
    """Layer 1: MIN_NON_ENVELOPE_DESC_COVERAGE ≥ 0.70。"""

    def test_min_coverage_ratcheted_to_70_percent(self):
        ratchet_module = _import_module()
        actual = ratchet_module.MIN_NON_ENVELOPE_DESC_COVERAGE
        assert actual >= 0.70, (
            f"MIN_NON_ENVELOPE_DESC_COVERAGE is {actual:.2f}, "
            f"expected >= 0.70. Do not lower the ratchet without documenting why "
            f"in a separate commit."
        )


class TestLayer2ActualCoverageMeetsNewThreshold:
    """Layer 2: 当前 codebase 实际 coverage ≥ 0.70。"""

    def test_actual_coverage_above_70_percent(self):
        ratchet_module = _import_module()
        props = ratchet_module._collect_all_properties()
        envelope = ratchet_module.ENVELOPE_FIELD_NAMES
        non_env = [(f, p, n, pd) for f, p, n, pd in props if n not in envelope]
        if not non_env:
            return
        with_desc = sum(1 for _, _, _, pd in non_env if "description" in pd)
        ratio = with_desc / len(non_env)
        assert ratio >= 0.70, (
            f"actual non-envelope description coverage is "
            f"{ratio:.1%} ({with_desc}/{len(non_env)}), expected >= 70%. "
            f"Add more descriptions or lower MIN_NON_ENVELOPE_DESC_COVERAGE "
            f"with rationale."
        )


def teardown_module(_module):
    if str(TESTS_DIR) in sys.path:
        sys.path.remove(str(TESTS_DIR))

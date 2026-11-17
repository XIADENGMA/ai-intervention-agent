"""OpenAPI 非 envelope 字段 description 覆盖率 ratchet（第二次上调）。

锁住：实测 coverage ≥ 0.83（相对 0.80 阈值留缓冲）；
``MIN_NON_ENVELOPE_DESC_COVERAGE`` ≥ 0.80。主要补全 ``notification.py``、
``feedback.py``、``system.py`` 中客户端常查的配置字段 description。
"""

from __future__ import annotations

import unittest

from tests.test_feat_openapi_property_description_completeness_r412 import (
    ENVELOPE_FIELD_NAMES,
    MIN_NON_ENVELOPE_DESC_COVERAGE,
    _collect_all_properties,
)


class TestR426CoverageUpliftToEightyPlus(unittest.TestCase):
    """实测非 envelope description 覆盖率应 ≥ 0.83。"""

    def test_actual_coverage_above_83_percent(self) -> None:
        props = _collect_all_properties()
        non_envelope = [
            (f, p, n, pd) for f, p, n, pd in props if n not in ENVELOPE_FIELD_NAMES
        ]
        with_desc = sum(1 for _, _, _, pd in non_envelope if "description" in pd)
        coverage = with_desc / max(len(non_envelope), 1)
        self.assertGreaterEqual(
            coverage,
            0.83,
            f"Layer 1: 实测 coverage = {coverage:.2%} "
            f"({with_desc}/{len(non_envelope)}) < 0.83 sanity. "
            f"期望实测 ≥ 0.83; 如果掉到此线下 "
            f"说明有人删了 description 或加了大量无 description 的新字段。",
        )


class TestR426RatchetThresholdUplift(unittest.TestCase):
    """``MIN_NON_ENVELOPE_DESC_COVERAGE`` 阈值至少 0.80。"""

    def test_ratchet_threshold_at_least_80_percent(self) -> None:
        self.assertGreaterEqual(
            MIN_NON_ENVELOPE_DESC_COVERAGE,
            0.80,
            f"Layer 2: MIN_NON_ENVELOPE_DESC_COVERAGE = "
            f"{MIN_NON_ENVELOPE_DESC_COVERAGE} < 0.80. "
            f"ratchet 要求把阈值从 0.70 推到 0.80; 此 invariant "
            f"防止日后误把它下调回 0.70。",
        )

    def test_ratchet_threshold_not_above_one(self) -> None:
        self.assertLessEqual(MIN_NON_ENVELOPE_DESC_COVERAGE, 1.0)


if __name__ == "__main__":
    unittest.main()

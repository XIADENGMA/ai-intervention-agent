"""OpenAPI 4xx/5xx 响应 schema 覆盖率与 ratchet 阈值 ≥80%。

涵盖 notification reset/test-bark 与 system rotate-token 等端点的 error schema。
Layer 1 断言实际覆盖率 ≥0.80；Layer 2 断言 ``MIN_ERROR_RESPONSE_SCHEMA_COVERAGE`` ≥0.80。
"""

from __future__ import annotations

import unittest

from tests.test_feat_openapi_error_response_schema_parity_r422 import (
    MIN_ERROR_RESPONSE_SCHEMA_COVERAGE,
    _collect_all_error_responses,
)


class TestR446CoverageUpliftTo80Plus(unittest.TestCase):
    """实测 OpenAPI error schema 覆盖率 ≥0.80。"""

    def test_actual_coverage_above_80_percent(self) -> None:
        items = _collect_all_error_responses()
        with_schema = sum(1 for _, _, _, hs in items if hs)
        coverage = with_schema / len(items) if items else 0.0
        self.assertGreaterEqual(
            coverage,
            0.80,
            f"OpenAPI 4xx/5xx response schema coverage 应 ≥ 80%，实际 "
            f"{with_schema}/{len(items)} = {coverage:.2%}。若低于 80%，"
            f"检查是否有 endpoint 的 schema 被移除，或新增 endpoint 时未加 "
            f"schema。",
        )


class TestR446RatchetThresholdUplift(unittest.TestCase):
    """``MIN_ERROR_RESPONSE_SCHEMA_COVERAGE`` ≥0.80。"""

    def test_ratchet_threshold_at_least_80_percent(self) -> None:
        self.assertGreaterEqual(
            MIN_ERROR_RESPONSE_SCHEMA_COVERAGE,
            0.80,
            f"MIN_ERROR_RESPONSE_SCHEMA_COVERAGE 应 ≥ 0.80，实际 = "
            f"{MIN_ERROR_RESPONSE_SCHEMA_COVERAGE}。阈值不可回退至 "
            f"< 0.80；ratchet baseline 只能上调，不能下调。",
        )

    def test_ratchet_threshold_not_above_one(self) -> None:
        """ratchet 阈值不得超过 1.0。"""
        self.assertLessEqual(MIN_ERROR_RESPONSE_SCHEMA_COVERAGE, 1.0)


if __name__ == "__main__":
    unittest.main()

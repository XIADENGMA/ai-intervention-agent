"""OpenAPI error-response schema coverage ratchet (1st uplift on feedback/task routes).

Adds schemas on ``feedback.py`` and ``task.py`` error responses (e.g.
``/api/update-feedback``, ``/api/tasks``, ``/api/tasks/download``).

Invariants:
- Measured schema coverage ≥ 0.20 (buffer below current baseline).
- ``MIN_ERROR_RESPONSE_SCHEMA_COVERAGE`` ≥ 0.15.
"""

from __future__ import annotations

import unittest

from tests.test_feat_openapi_error_response_schema_parity_r422 import (
    MIN_ERROR_RESPONSE_SCHEMA_COVERAGE,
    _collect_all_error_responses,
)


class TestR428CoverageUpliftToTwentyPlus(unittest.TestCase):
    """实测 OpenAPI error-response schema coverage ≥ 0.20。"""

    def test_actual_coverage_above_20_percent(self) -> None:
        all_r = _collect_all_error_responses()
        total = len(all_r)
        with_schema = sum(1 for _, _, _, hs in all_r if hs)
        coverage = with_schema / max(total, 1)
        self.assertGreaterEqual(
            coverage,
            0.20,
            f"Layer 1: 实测 coverage = {coverage:.2%} "
            f"({with_schema}/{total}) < 0.20 sanity. "
            f"有 schema 的 error response 比例应 ≥ 0.20；低于此线 "
            f"说明有人删了 schema 或新增了大量无 schema 的 error response。",
        )


class TestR428RatchetThresholdUplift(unittest.TestCase):
    """``MIN_ERROR_RESPONSE_SCHEMA_COVERAGE`` ≥ 0.15。"""

    def test_ratchet_threshold_at_least_15_percent(self) -> None:
        self.assertGreaterEqual(
            MIN_ERROR_RESPONSE_SCHEMA_COVERAGE,
            0.15,
            f"Layer 2: MIN_ERROR_RESPONSE_SCHEMA_COVERAGE = "
            f"{MIN_ERROR_RESPONSE_SCHEMA_COVERAGE} < 0.15；常量阈值应 ≥ 0.15，"
            f"防止后续改动把它下调回 0.05 或更低。",
        )

    def test_ratchet_threshold_not_above_one(self) -> None:
        self.assertLessEqual(MIN_ERROR_RESPONSE_SCHEMA_COVERAGE, 1.0)


if __name__ == "__main__":
    unittest.main()

"""OpenAPI error-response schema coverage ratchet (2nd uplift on notification routes).

Adds schemas on ``notification.py`` error responses (bark test, triggers,
config GET/POST, feedback config).

Invariants:
- Measured schema coverage ≥ 0.35.
- ``MIN_ERROR_RESPONSE_SCHEMA_COVERAGE`` ≥ 0.30.
"""

from __future__ import annotations

import unittest

from tests.test_feat_openapi_error_response_schema_parity_r422 import (
    MIN_ERROR_RESPONSE_SCHEMA_COVERAGE,
    _collect_all_error_responses,
)


class TestR432CoverageUpliftToThirtyFivePlus(unittest.TestCase):
    """实测 OpenAPI error-response schema coverage ≥ 0.35。"""

    def test_actual_coverage_above_35_percent(self) -> None:
        all_r = _collect_all_error_responses()
        total = len(all_r)
        with_schema = sum(1 for _, _, _, hs in all_r if hs)
        coverage = with_schema / max(total, 1)
        self.assertGreaterEqual(
            coverage,
            0.35,
            f"Layer 1: 实测 coverage = {coverage:.2%} "
            f"({with_schema}/{total}) < 0.35 sanity. "
            f"期望实测 ≥ 0.35；若低于此线，说明有人删了 schema 或 "
            f"加了大量无 schema 的新 error response。",
        )


class TestR432RatchetThresholdUplift(unittest.TestCase):
    """``MIN_ERROR_RESPONSE_SCHEMA_COVERAGE`` ≥ 0.30。"""

    def test_ratchet_threshold_at_least_30_percent(self) -> None:
        self.assertGreaterEqual(
            MIN_ERROR_RESPONSE_SCHEMA_COVERAGE,
            0.30,
            f"Layer 2: MIN_ERROR_RESPONSE_SCHEMA_COVERAGE = "
            f"{MIN_ERROR_RESPONSE_SCHEMA_COVERAGE} < 0.30. 阈值应从 0.15 "
            f"提高到 0.30，且不应再被下调到 0.15。",
        )

    def test_ratchet_threshold_not_above_one(self) -> None:
        self.assertLessEqual(MIN_ERROR_RESPONSE_SCHEMA_COVERAGE, 1.0)


if __name__ == "__main__":
    unittest.main()

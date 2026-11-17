"""OpenAPI 4xx/5xx 响应 schema 覆盖率 ratchet 升至 ≥70%。

实际覆盖率与 ``MIN_ERROR_RESPONSE_SCHEMA_COVERAGE`` 均不低于 0.70。
本批新增 9 个 error schema，例如：

- ``task.py`` POST ``/api/tasks/<id>/extend``：400 / 404 / 422 / 500
- ``task.py`` POST ``/api/tasks/<id>/freeze``：400 / 404 / 409 / 500
- ``feedback.py`` POST ``/api/submit``：429（含 retry_after）
"""

from __future__ import annotations

import unittest

from tests.test_feat_openapi_error_response_schema_parity_r422 import (
    MIN_ERROR_RESPONSE_SCHEMA_COVERAGE,
    _collect_all_error_responses,
)


class TestR440CoverageUpliftTo70Plus(unittest.TestCase):
    """实测 OpenAPI error response schema 覆盖率 ≥ 0.70。"""

    def test_actual_coverage_above_70_percent(self) -> None:
        items = _collect_all_error_responses()
        with_schema = sum(1 for _, _, _, hs in items if hs)
        coverage = with_schema / len(items) if items else 0.0
        self.assertGreaterEqual(
            coverage,
            0.70,
            f"OpenAPI 4xx/5xx response schema coverage 须 ≥ 70%，"
            f"实际 {with_schema}/{len(items)} = {coverage:.2%}。"
            f"若低于 70%，检查 endpoint schema 是否被移除，"
            f"或新 endpoint 是否未加 schema。",
        )


class TestR440RatchetThresholdUplift(unittest.TestCase):
    """``MIN_ERROR_RESPONSE_SCHEMA_COVERAGE`` ≥ 0.70。"""

    def test_ratchet_threshold_at_least_70_percent(self) -> None:
        self.assertGreaterEqual(
            MIN_ERROR_RESPONSE_SCHEMA_COVERAGE,
            0.70,
            f"MIN_ERROR_RESPONSE_SCHEMA_COVERAGE 须 ≥ 0.70，"
            f"实际 = {MIN_ERROR_RESPONSE_SCHEMA_COVERAGE}。"
            f"阈值不得回退到 0.70 以下；ratchet baseline 只允许上调。",
        )

    def test_ratchet_threshold_not_above_one(self) -> None:
        """物理上限校验。"""
        self.assertLessEqual(MIN_ERROR_RESPONSE_SCHEMA_COVERAGE, 1.0)


if __name__ == "__main__":
    unittest.main()

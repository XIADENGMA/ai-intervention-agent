"""OpenAPI 错误响应 schema 覆盖率第三次上调（admin 端点 + task 收尾）。

新增 schema 覆盖：

- ``system.py``：``POST /api/open-config-file`` 400/403/500；``GET /api/healthz`` 503；
  ``POST /api/set-log-level`` 400/403
- ``task.py``：``GET /api/tasks/<id>`` 404/500

不变量：实测 coverage ≥ 0.52（留 1% buffer）；``MIN_ERROR_RESPONSE_SCHEMA_COVERAGE`` ≥ 0.50。
"""

from __future__ import annotations

import unittest

from tests.test_feat_openapi_error_response_schema_parity_r422 import (
    MIN_ERROR_RESPONSE_SCHEMA_COVERAGE,
    _collect_all_error_responses,
)


class TestR436CoverageUpliftToFiftyPlus(unittest.TestCase):
    """实测 OpenAPI 错误响应 schema coverage ≥ 0.52（留 1% buffer）。"""

    def test_actual_coverage_above_52_percent(self) -> None:
        all_r = _collect_all_error_responses()
        total = len(all_r)
        with_schema = sum(1 for _, _, _, hs in all_r if hs)
        coverage = with_schema / max(total, 1)
        self.assertGreaterEqual(
            coverage,
            0.52,
            f"Layer 1: 实测 coverage = {coverage:.2%} "
            f"({with_schema}/{total}) < 0.52 sanity. "
            f"期望实测 ≥ 0.52；低于此说明有人删了 schema "
            f"或加了大量无 schema 的新 error response。",
        )


class TestR436RatchetThresholdUplift(unittest.TestCase):
    """``MIN_ERROR_RESPONSE_SCHEMA_COVERAGE`` 阈值 ≥ 0.50。"""

    def test_ratchet_threshold_at_least_50_percent(self) -> None:
        self.assertGreaterEqual(
            MIN_ERROR_RESPONSE_SCHEMA_COVERAGE,
            0.50,
            f"Layer 2: MIN_ERROR_RESPONSE_SCHEMA_COVERAGE = "
            f"{MIN_ERROR_RESPONSE_SCHEMA_COVERAGE} < 0.50；ratchet 要求阈值 ≥ 0.50 "
            f"（此前为 0.30）。此 invariant "
            f"防止日后误把它下调回 0.30。",
        )


if __name__ == "__main__":
    unittest.main()

r"""``server_config`` 运行时钳位常量须与 ``SECTION_MODELS`` Pydantic 边界一致。

覆盖 ``feedback`` 四个模块常量与 ``WebUIConfig`` 六个 ClassVar。二次 clamp 若比 Pydantic 更严会
静默截断合法配置。边界自 introspection 读取，不硬编码数字。
"""

from __future__ import annotations

import sys
import unittest
from pathlib import Path

REPO_ROOT = Path(__file__).resolve().parent.parent
if str(REPO_ROOT) not in sys.path:
    sys.path.insert(0, str(REPO_ROOT))

from ai_intervention_agent.server_config import (
    AUTO_RESUBMIT_TIMEOUT_MAX,
    AUTO_RESUBMIT_TIMEOUT_MIN,
    FEEDBACK_TIMEOUT_MAX,
    FEEDBACK_TIMEOUT_MIN,
    WebUIConfig,
)
from ai_intervention_agent.shared_types import SECTION_MODELS
from tests.test_config_docs_range_parity import (
    _introspect_field_bounds,
)


class TestServerConfigSharedTypesParity(unittest.TestCase):
    """``server_config`` 顶部的 4 个 runtime clamp 常量必须 = ``SECTION_MODELS::feedback`` Pydantic 边界。"""

    def setUp(self) -> None:
        self.feedback_bounds = _introspect_field_bounds(SECTION_MODELS["feedback"])
        # Sanity check：introspect 至少要拿到我们关心的两个字段，否则
        # 说明 _clamp_int 实现细节变了，本测试自身逻辑需要先随之更新
        for key in ("backend_max_wait", "frontend_countdown"):
            self.assertIn(
                key,
                self.feedback_bounds,
                "introspect_field_bounds 没找到 SECTION_MODELS::feedback 中的 "
                f"`{key}`——说明 shared_types._clamp_int 工厂签名变了，"
                "本测试需要先更新 introspection 逻辑",
            )

    def test_feedback_timeout_matches_backend_max_wait(self) -> None:
        """``FEEDBACK_TIMEOUT_MIN/MAX`` ↔ ``SECTION_MODELS::feedback.backend_max_wait``"""
        py_min, py_max = self.feedback_bounds["backend_max_wait"]
        self.assertEqual(
            (FEEDBACK_TIMEOUT_MIN, FEEDBACK_TIMEOUT_MAX),
            (py_min, py_max),
            f"server_config.FEEDBACK_TIMEOUT_MIN/MAX = "
            f"({FEEDBACK_TIMEOUT_MIN}, {FEEDBACK_TIMEOUT_MAX}) "
            f"but shared_types.SECTION_MODELS::feedback.backend_max_wait clamps to "
            f"({py_min}, {py_max}). "
            f"Update server_config.py top-level constants OR shared_types.py "
            f"_clamp_int(...) bounds so they stay in lockstep.",
        )

    def test_auto_resubmit_timeout_matches_frontend_countdown(self) -> None:
        """``AUTO_RESUBMIT_TIMEOUT_MIN/MAX`` ↔ ``SECTION_MODELS::feedback.frontend_countdown``"""
        py_min, py_max = self.feedback_bounds["frontend_countdown"]
        self.assertEqual(
            (AUTO_RESUBMIT_TIMEOUT_MIN, AUTO_RESUBMIT_TIMEOUT_MAX),
            (py_min, py_max),
            f"server_config.AUTO_RESUBMIT_TIMEOUT_MIN/MAX = "
            f"({AUTO_RESUBMIT_TIMEOUT_MIN}, {AUTO_RESUBMIT_TIMEOUT_MAX}) "
            f"but shared_types.SECTION_MODELS::feedback.frontend_countdown clamps to "
            f"({py_min}, {py_max}). "
            f"Update server_config.py top-level constants OR shared_types.py "
            f"_clamp_int_allow_zero(...) bounds so they stay in lockstep.",
        )


class TestWebUIConfigSharedTypesParity(unittest.TestCase):
    """``WebUIConfig`` 六个 ClassVar 钳位须与 ``SECTION_MODELS::web_ui`` 一致，避免二次 clamp 比 Pydantic 更严。"""

    def setUp(self) -> None:
        self.web_ui_bounds = _introspect_field_bounds(SECTION_MODELS["web_ui"])
        for key in ("http_request_timeout", "http_max_retries", "http_retry_delay"):
            self.assertIn(
                key,
                self.web_ui_bounds,
                "introspect_field_bounds 没找到 SECTION_MODELS::web_ui 中的 "
                f"`{key}`——说明 shared_types._clamp_int / _clamp_float 工厂"
                "签名变了，本测试需要先更新 introspection 逻辑",
            )

    def test_http_timeout_matches_pydantic(self) -> None:
        """``WebUIConfig.TIMEOUT_MIN/MAX`` ↔ ``SECTION_MODELS::web_ui.http_request_timeout``"""
        py_min, py_max = self.web_ui_bounds["http_request_timeout"]
        self.assertEqual(
            (WebUIConfig.TIMEOUT_MIN, WebUIConfig.TIMEOUT_MAX),
            (py_min, py_max),
            f"WebUIConfig.TIMEOUT_MIN/MAX = "
            f"({WebUIConfig.TIMEOUT_MIN}, {WebUIConfig.TIMEOUT_MAX}) "
            f"but shared_types.SECTION_MODELS::web_ui.http_request_timeout "
            f"clamps to ({py_min}, {py_max}). "
            f"Update server_config.py WebUIConfig.ClassVar OR shared_types.py "
            f"_clamp_int(...) bounds so they stay in lockstep.",
        )

    def test_http_max_retries_matches_pydantic(self) -> None:
        """``WebUIConfig.MAX_RETRIES_MIN/MAX`` ↔ ``SECTION_MODELS::web_ui.http_max_retries``"""
        py_min, py_max = self.web_ui_bounds["http_max_retries"]
        self.assertEqual(
            (WebUIConfig.MAX_RETRIES_MIN, WebUIConfig.MAX_RETRIES_MAX),
            (py_min, py_max),
            f"WebUIConfig.MAX_RETRIES_MIN/MAX = "
            f"({WebUIConfig.MAX_RETRIES_MIN}, {WebUIConfig.MAX_RETRIES_MAX}) "
            f"but shared_types.SECTION_MODELS::web_ui.http_max_retries "
            f"clamps to ({py_min}, {py_max}). "
            f"Update server_config.py WebUIConfig.ClassVar OR shared_types.py "
            f"_clamp_int(...) bounds so they stay in lockstep.",
        )

    def test_http_retry_delay_matches_pydantic(self) -> None:
        """``WebUIConfig.RETRY_DELAY_MIN/MAX`` ↔ ``SECTION_MODELS::web_ui.http_retry_delay``"""
        py_min, py_max = self.web_ui_bounds["http_retry_delay"]
        self.assertEqual(
            (WebUIConfig.RETRY_DELAY_MIN, WebUIConfig.RETRY_DELAY_MAX),
            (py_min, py_max),
            f"WebUIConfig.RETRY_DELAY_MIN/MAX = "
            f"({WebUIConfig.RETRY_DELAY_MIN}, {WebUIConfig.RETRY_DELAY_MAX}) "
            f"but shared_types.SECTION_MODELS::web_ui.http_retry_delay "
            f"clamps to ({py_min}, {py_max}). "
            f"Update server_config.py WebUIConfig.ClassVar OR shared_types.py "
            f"_clamp_float(...) bounds so they stay in lockstep.",
        )


if __name__ == "__main__":
    unittest.main()

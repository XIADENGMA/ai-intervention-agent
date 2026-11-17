r"""``server_config`` 的 feedback ``*_DEFAULT`` 与 ``SECTION_MODELS::feedback`` 的 Pydantic default 一致。

用 ``model_fields`` 内省，避免硬编码数字漂移；与 min/max parity 测试互补。
"""

from __future__ import annotations

import sys
import unittest
from pathlib import Path

REPO_ROOT = Path(__file__).resolve().parent.parent
if str(REPO_ROOT) not in sys.path:
    sys.path.insert(0, str(REPO_ROOT))

from ai_intervention_agent.server_config import (
    AUTO_RESUBMIT_TIMEOUT_DEFAULT,
    FEEDBACK_TIMEOUT_DEFAULT,
    PROMPT_SUFFIX_DEFAULT,
    RESUBMIT_PROMPT_DEFAULT,
)
from ai_intervention_agent.shared_types import SECTION_MODELS


class TestServerConfigDefaultsParity(unittest.TestCase):
    """``server_config`` 的 4 个 ``*_DEFAULT`` 常量必须 = ``SECTION_MODELS::feedback`` 各字段的 ``default`` 值。"""

    def setUp(self) -> None:
        feedback_model = SECTION_MODELS["feedback"]
        self.field_defaults: dict[str, object] = {
            name: info.default for name, info in feedback_model.model_fields.items()
        }
        # Sanity check：4 个字段的 default 都不是 PydanticUndefined（Pydantic
        # 用这个特殊哨兵值表示「无默认值」）；不存在则说明字段的声明方式变了
        for key in (
            "backend_max_wait",
            "frontend_countdown",
            "resubmit_prompt",
            "prompt_suffix",
        ):
            self.assertIn(
                key,
                self.field_defaults,
                f"SECTION_MODELS::feedback.{key} 字段不存在 —— 模型重构了，"
                "测试需要先随之更新",
            )

    def test_backend_max_wait_default(self) -> None:
        """``FEEDBACK_TIMEOUT_DEFAULT`` ↔ ``SECTION_MODELS::feedback.backend_max_wait``"""
        self.assertEqual(
            FEEDBACK_TIMEOUT_DEFAULT,
            self.field_defaults["backend_max_wait"],
            f"server_config.FEEDBACK_TIMEOUT_DEFAULT={FEEDBACK_TIMEOUT_DEFAULT} "
            f"but SECTION_MODELS::feedback.backend_max_wait default="
            f"{self.field_defaults['backend_max_wait']}. "
            "POST /api/reset-feedback-config writes the former; first-time "
            "config load returns the latter — they MUST agree.",
        )

    def test_frontend_countdown_default(self) -> None:
        """``AUTO_RESUBMIT_TIMEOUT_DEFAULT`` ↔ ``SECTION_MODELS::feedback.frontend_countdown``"""
        self.assertEqual(
            AUTO_RESUBMIT_TIMEOUT_DEFAULT,
            self.field_defaults["frontend_countdown"],
            f"server_config.AUTO_RESUBMIT_TIMEOUT_DEFAULT="
            f"{AUTO_RESUBMIT_TIMEOUT_DEFAULT} but "
            f"SECTION_MODELS::feedback.frontend_countdown default="
            f"{self.field_defaults['frontend_countdown']}.",
        )

    def test_resubmit_prompt_default(self) -> None:
        """``RESUBMIT_PROMPT_DEFAULT`` ↔ ``SECTION_MODELS::feedback.resubmit_prompt``"""
        self.assertEqual(
            RESUBMIT_PROMPT_DEFAULT,
            self.field_defaults["resubmit_prompt"],
            f"server_config.RESUBMIT_PROMPT_DEFAULT={RESUBMIT_PROMPT_DEFAULT!r} "
            f"but SECTION_MODELS::feedback.resubmit_prompt default="
            f"{self.field_defaults['resubmit_prompt']!r}.",
        )

    def test_prompt_suffix_default(self) -> None:
        """``PROMPT_SUFFIX_DEFAULT`` ↔ ``SECTION_MODELS::feedback.prompt_suffix``"""
        self.assertEqual(
            PROMPT_SUFFIX_DEFAULT,
            self.field_defaults["prompt_suffix"],
            f"server_config.PROMPT_SUFFIX_DEFAULT={PROMPT_SUFFIX_DEFAULT!r} "
            f"but SECTION_MODELS::feedback.prompt_suffix default="
            f"{self.field_defaults['prompt_suffix']!r}.",
        )


if __name__ == "__main__":
    unittest.main()

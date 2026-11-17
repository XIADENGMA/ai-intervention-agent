r"""``NotificationConfig`` 二次 clamp 范围必须与 ``SECTION_MODELS::notification`` Pydantic 范围一致。

四个字段经 ``coerce_*`` / ``clamp_sound_volume`` 再限幅。Pydantic 用
``BeforeValidator(_clamp_int(...))`` 维护另一份边界；二者须一致，否则配置会在
两端被 silent-truncate。

黑盒传越界值，断言 clamp 结果等于 ``_introspect_field_bounds`` 读出的上下界。
``sound_volume``：Pydantic ``[0, 100]``，``NotificationConfig`` ``[0.0, 1.0]``（÷100）。
"""

from __future__ import annotations

import sys
import unittest
from pathlib import Path

REPO_ROOT = Path(__file__).resolve().parent.parent
if str(REPO_ROOT) not in sys.path:
    sys.path.insert(0, str(REPO_ROOT))

from ai_intervention_agent.notification_manager import NotificationConfig
from ai_intervention_agent.shared_types import SECTION_MODELS
from tests.test_config_docs_range_parity import _introspect_field_bounds


class TestNotificationConfigParity(unittest.TestCase):
    """``NotificationConfig`` 二次 clamp 上界必须 = ``SECTION_MODELS::notification`` Pydantic 上界。"""

    def setUp(self) -> None:
        self.notif_bounds = _introspect_field_bounds(SECTION_MODELS["notification"])
        for key in ("retry_count", "retry_delay", "bark_timeout", "sound_volume"):
            self.assertIn(
                key,
                self.notif_bounds,
                f"introspect_field_bounds 没找到 SECTION_MODELS::notification 中的 `{key}`"
                "——说明 shared_types._clamp_int 工厂签名变了，本测试需要先更新",
            )

    def _assert_max_matches(self, field: str, oversized_input: int) -> None:
        """构造 ``NotificationConfig`` 传越界整数，看 clamp 后是否 = Pydantic 上界。

        用 ``model_validate(dict)`` 而非 ``**dict`` 解包，是为了让静态类型检查
        （``ty check``）不去尝试匹配每个 BaseModel 字段的精确类型；动态字段名
        本来就走 dict 验证更合适。
        """
        cfg = NotificationConfig.model_validate({field: oversized_input})
        actual = getattr(cfg, field)
        py_max = self.notif_bounds[field][1]
        self.assertEqual(
            actual,
            py_max,
            f"NotificationConfig.{field}({oversized_input}) clamped to {actual}, "
            f"but shared_types.SECTION_MODELS::notification.{field} max is {py_max}. "
            f"Update notification_manager.py coerce_{field} OR shared_types.py "
            f"_clamp_int(...) bounds so they stay in lockstep.",
        )

    def _assert_min_matches(self, field: str, undersized_input: int) -> None:
        """构造 ``NotificationConfig`` 传越界负数，看 clamp 后是否 = Pydantic 下界。"""
        cfg = NotificationConfig.model_validate({field: undersized_input})
        actual = getattr(cfg, field)
        py_min = self.notif_bounds[field][0]
        self.assertEqual(
            actual,
            py_min,
            f"NotificationConfig.{field}({undersized_input}) clamped to {actual}, "
            f"but shared_types.SECTION_MODELS::notification.{field} min is {py_min}. "
            f"Update notification_manager.py coerce_{field} OR shared_types.py "
            f"_clamp_int(...) bounds so they stay in lockstep.",
        )

    def test_retry_count_max_matches_pydantic(self) -> None:
        self._assert_max_matches("retry_count", 99999)

    def test_retry_count_min_matches_pydantic(self) -> None:
        self._assert_min_matches("retry_count", -100)

    def test_retry_delay_max_matches_pydantic(self) -> None:
        self._assert_max_matches("retry_delay", 99999)

    def test_retry_delay_min_matches_pydantic(self) -> None:
        self._assert_min_matches("retry_delay", -100)

    def test_bark_timeout_max_matches_pydantic(self) -> None:
        self._assert_max_matches("bark_timeout", 99999)

    def test_bark_timeout_min_matches_pydantic(self) -> None:
        self._assert_min_matches("bark_timeout", -100)

    def test_sound_volume_max_matches_pydantic_normalised(self) -> None:
        """``sound_volume``：Pydantic ``[0, 100]`` ÷ 100 = ``NotificationConfig`` ``[0.0, 1.0]``"""
        cfg_overshoot = NotificationConfig.model_validate({"sound_volume": 10.0})
        self.assertEqual(
            cfg_overshoot.sound_volume,
            NotificationConfig.SOUND_VOLUME_MAX,
            f"NotificationConfig.sound_volume(10.0) clamped to "
            f"{cfg_overshoot.sound_volume}, expected SOUND_VOLUME_MAX="
            f"{NotificationConfig.SOUND_VOLUME_MAX}",
        )
        # Pydantic 上界 100 ÷ 100 = ClassVar 1.0
        py_max_pct = self.notif_bounds["sound_volume"][1]
        self.assertEqual(
            NotificationConfig.SOUND_VOLUME_MAX,
            py_max_pct / 100.0,
            f"NotificationConfig.SOUND_VOLUME_MAX={NotificationConfig.SOUND_VOLUME_MAX} "
            f"vs shared_types Pydantic max={py_max_pct} ÷ 100 = {py_max_pct / 100.0}. "
            "NotificationConfig works in [0.0, 1.0] (decimals) while Pydantic works in "
            "[0, 100] (percentages); from_config_file divides by 100. If either side "
            "moves, also update the other.",
        )

    def test_sound_volume_min_matches_pydantic_normalised(self) -> None:
        cfg = NotificationConfig.model_validate({"sound_volume": -5.0})
        self.assertEqual(
            cfg.sound_volume,
            NotificationConfig.SOUND_VOLUME_MIN,
            f"NotificationConfig.sound_volume(-5.0) clamped to {cfg.sound_volume}, "
            f"expected SOUND_VOLUME_MIN={NotificationConfig.SOUND_VOLUME_MIN}",
        )
        py_min_pct = self.notif_bounds["sound_volume"][0]
        self.assertEqual(
            NotificationConfig.SOUND_VOLUME_MIN,
            py_min_pct / 100.0,
            f"NotificationConfig.SOUND_VOLUME_MIN={NotificationConfig.SOUND_VOLUME_MIN} "
            f"vs shared_types Pydantic min={py_min_pct} ÷ 100 = {py_min_pct / 100.0}. "
            "Same percentage/decimal scale invariant as the max test.",
        )


if __name__ == "__main__":
    unittest.main()

"""``GET /api/system/health`` exposes git build metadata under ``build``.

``_safe_build_info()`` wraps ``process_meta.resolve_build_info()`` for the handler.
无 ``.git`` 时字段为 ``unknown`` 不算错误；失败返回 null。测试覆盖 handler 字段、
helper 容错，以及不直接调用 resolve 的既有约束。
"""

from __future__ import annotations

import re
import sys
import unittest
from pathlib import Path
from unittest.mock import patch

REPO_ROOT = Path(__file__).resolve().parent.parent
if str(REPO_ROOT) not in sys.path:
    sys.path.insert(0, str(REPO_ROOT))

from ai_intervention_agent.web_ui_routes import system as system_module

SOURCE = Path(system_module.__file__).read_text(encoding="utf-8")


def _system_health_body() -> str:
    """提取 ``system_health()`` handler 源码片段。"""
    m = re.search(
        r"def system_health\(\).*?(?=\n        @self\.app\.route|\nclass )",
        SOURCE,
        re.DOTALL,
    )
    if not m:
        raise AssertionError("无法在 system.py 里定位 system_health() handler 体")
    return m.group(0)


# ---------------------------------------------------------------------------
# 1. handler 顶层暴露
# ---------------------------------------------------------------------------


class TestBuildInfoExposedInHandler(unittest.TestCase):
    def setUp(self) -> None:
        self.body = _system_health_body()

    def test_handler_emits_build_top_level_field(self) -> None:
        # payload 字典字面量里必须有 ``"build":`` 键，与 ``version`` /
        # ``uptime_seconds`` / ``config_file_path`` 同一个 dict
        self.assertIn(
            '"build"',
            self.body,
            "/api/system/health payload 必须含顶层 build 字段",
        )

    def test_handler_uses_safe_build_info_helper(self) -> None:
        self.assertIn(
            "_safe_build_info()",
            self.body,
            "build 字段必须走 _safe_build_info() helper（避免 handler 直接调 process_meta.resolve_build_info）",
        )

    def test_handler_does_not_call_resolve_build_info_directly(self) -> None:
        # handler 不能绕过 helper 直接调 ``process_meta.resolve_build_info``，
        # 否则任何抛异常的修改都会让 health 端点 5xx
        self.assertNotIn(
            "resolve_build_info()",
            self.body,
            "handler 不能直接调 process_meta.resolve_build_info()，必须走 _safe_build_info helper",
        )

    def test_swagger_doc_describes_build_field(self) -> None:
        # flasgger 读 handler docstring；``build`` 须在 OpenAPI 文本中出现
        self.assertRegex(
            self.body,
            r"``build``",
            "system_health docstring 必须提到 build 字段",
        )
        self.assertIn("git_commit", self.body)


# ---------------------------------------------------------------------------
# 2. helper 行为契约
# ---------------------------------------------------------------------------


class TestSafeBuildInfoHelper(unittest.TestCase):
    def test_helper_defined_at_module_level(self) -> None:
        self.assertTrue(
            hasattr(system_module, "_safe_build_info"),
            "_safe_build_info 必须在 module 级别可调用（与其它 _safe_* helper 同级）",
        )

    def test_returns_dict_with_three_fields_when_healthy(self) -> None:
        result = system_module._safe_build_info()
        self.assertIsNotNone(result, "正常情况下应返回 dict（即便字段值是 'unknown'）")
        assert result is not None
        self.assertIsInstance(result, dict)
        self.assertEqual(
            set(result.keys()),
            {"git_commit", "git_branch", "git_dirty"},
            "build 字段必须严格是 git_commit / git_branch / git_dirty 三件套",
        )
        for key, value in result.items():
            self.assertIsInstance(
                value, str, f"build.{key} 必须是字符串（含 'unknown' 兜底）"
            )

    def test_returns_none_when_resolve_build_info_returns_non_dict(self) -> None:
        with patch(
            "ai_intervention_agent.process_meta.resolve_build_info",
            return_value="not a dict",
        ):
            result = system_module._safe_build_info()
            self.assertIsNone(
                result,
                "resolve_build_info 返回非 dict 时必须 graceful 返回 None",
            )

    def test_returns_none_on_resolve_exception(self) -> None:
        with patch(
            "ai_intervention_agent.process_meta.resolve_build_info",
            side_effect=RuntimeError("simulated git subprocess failure"),
        ):
            result = system_module._safe_build_info()
            self.assertIsNone(
                result,
                "resolve_build_info 抛异常时必须 graceful 返回 None（health 端点不应 5xx）",
            )

    def test_unknown_values_pass_through_when_dot_git_missing(self) -> None:
        # 无 .git 时全 "unknown" 仍应返回 dict，不算失败
        fake_info = {
            "git_commit": "unknown",
            "git_branch": "unknown",
            "git_dirty": "unknown",
        }
        with patch(
            "ai_intervention_agent.process_meta.resolve_build_info",
            return_value=fake_info,
        ):
            result = system_module._safe_build_info()
            self.assertEqual(
                result,
                fake_info,
                "全 'unknown' 是合法值，helper 不能把它当失败处理",
            )


# 3. 与既有 health 字段的兼容


class TestNoExistingContractsBroken(unittest.TestCase):
    def setUp(self) -> None:
        self.body = _system_health_body()

    def test_existing_top_level_fields_still_present(self) -> None:
        for field in ('"version"', '"uptime_seconds"', '"config_file_path"'):
            self.assertIn(
                field,
                self.body,
                f"不应破坏既有的 {field} 字段",
            )

    def test_no_new_get_config_in_handler_body(self) -> None:
        # handler 不应新增 ``get_config()`` 调用
        self.assertNotIn(
            "get_config()",
            self.body,
            "不应破坏既有契约（handler 不直接调 get_config）",
        )

    def test_status_enum_unchanged(self) -> None:
        for value in ('"healthy"', '"degraded"', '"unhealthy"'):
            self.assertIn(
                value,
                self.body,
                f"不应改变 status enum：{value}",
            )

    def test_503_decision_intact(self) -> None:
        self.assertRegex(
            self.body,
            r'503\s+if\s+status\s*==\s*"unhealthy"',
            "不应破坏 503 ↔ unhealthy 决策",
        )


if __name__ == "__main__":
    unittest.main()

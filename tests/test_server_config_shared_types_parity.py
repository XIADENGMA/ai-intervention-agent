r"""``constants.rs`` 的反馈超时常量须与 ``config/sections.rs`` 的 ``feedback`` 规则一致。

``FEEDBACK_TIMEOUT_MIN/MAX`` 对应 ``backend_max_wait``，``AUTO_RESUBMIT_TIMEOUT_MIN/MAX`` 对应
``frontend_countdown``。``mcp/settings.rs`` 里 web_ui 的三个 clamp 须与 ``web_ui`` 规则一致。二次 clamp 若比规则更严会静默截断合法配置。边界自 Rust 源码读取，不硬编码数字。

The Rust cutover removed the Python code that this file tested. The two copies that each test compares
are now the two Rust ones. The record is docs/rust-rewrite/cutover/tests-done-b.tsv.
"""

from __future__ import annotations

import re
import unittest
from pathlib import Path

REPO_ROOT = Path(__file__).resolve().parent.parent
SRC = REPO_ROOT / "crates" / "ai-intervention-agent" / "src"
SECTIONS_RS = SRC / "config" / "sections.rs"
CONSTANTS_RS = SRC / "constants.rs"
SETTINGS_RS = SRC / "mcp" / "settings.rs"


def _number(text: str) -> float:
    return float(text.replace("_", ""))


def _rule_bounds(field: str) -> tuple[float, float]:
    """``("backend_max_wait", Rule::Int(10, 7200, 600))`` 里的下界与上界。"""
    match = re.search(
        rf'\("{field}", Rule::(?:Int|IntOrOff|Float)\(([\d_.]+), ([\d_.]+), [\d_.]+\)\)',
        SECTIONS_RS.read_text(encoding="utf-8"),
    )
    assert match, f"sections.rs 没有 `{field}` 的 Rule::Int / IntOrOff / Float"
    return _number(match.group(1)), _number(match.group(2))


def _clamp_bounds(field: str) -> tuple[float, float]:
    """``clamp_int(web_ui.http_max_retries, 0, 20, "web_ui.http_max_retries")`` 里的下界与上界。"""
    match = re.search(
        rf'web_ui\.{field},\s*([\d_.]+),\s*([\d_.]+),\s*"web_ui\.{field}",?',
        SETTINGS_RS.read_text(encoding="utf-8"),
    )
    assert match, f"mcp/settings.rs 没有 clamp `web_ui.{field}`"
    return _number(match.group(1)), _number(match.group(2))


def _constant(name: str) -> float:
    match = re.search(
        rf"pub const {name}: i64 = ([\d_]+);", CONSTANTS_RS.read_text(encoding="utf-8")
    )
    assert match, f"constants.rs 没有 `{name}`"
    return _number(match.group(1))


class TestFeedbackConstantsMatchTheRules(unittest.TestCase):
    """``constants.rs`` 的 4 个 runtime clamp 常量必须 = ``feedback`` 规则边界。"""

    def test_feedback_timeout_matches_backend_max_wait(self) -> None:
        """``FEEDBACK_TIMEOUT_MIN/MAX`` ↔ ``feedback.backend_max_wait``"""
        constants = (
            _constant("FEEDBACK_TIMEOUT_MIN"),
            _constant("FEEDBACK_TIMEOUT_MAX"),
        )
        self.assertEqual(
            constants,
            _rule_bounds("backend_max_wait"),
            f"constants.rs FEEDBACK_TIMEOUT_MIN/MAX = {constants} but sections.rs "
            f"allows {_rule_bounds('backend_max_wait')} for backend_max_wait. "
            "Update one of them so they stay in lockstep.",
        )

    def test_auto_resubmit_timeout_matches_frontend_countdown(self) -> None:
        """``AUTO_RESUBMIT_TIMEOUT_MIN/MAX`` ↔ ``feedback.frontend_countdown``"""
        constants = (
            _constant("AUTO_RESUBMIT_TIMEOUT_MIN"),
            _constant("AUTO_RESUBMIT_TIMEOUT_MAX"),
        )
        self.assertEqual(
            constants,
            _rule_bounds("frontend_countdown"),
            f"constants.rs AUTO_RESUBMIT_TIMEOUT_MIN/MAX = {constants} but sections.rs "
            f"allows {_rule_bounds('frontend_countdown')} for frontend_countdown. "
            "Update one of them so they stay in lockstep.",
        )


class TestWebUiClampsMatchTheRules(unittest.TestCase):
    """``mcp/settings.rs`` 的 web_ui clamp 不得比 ``web_ui`` 规则更严。"""

    def _assert_same(self, field: str) -> None:
        self.assertEqual(
            _clamp_bounds(field),
            _rule_bounds(field),
            f"mcp/settings.rs clamps web_ui.{field} to {_clamp_bounds(field)} but "
            f"sections.rs allows {_rule_bounds(field)}. "
            "Update one of them so they stay in lockstep.",
        )

    def test_http_timeout_matches_the_rule(self) -> None:
        self._assert_same("http_request_timeout")

    def test_http_max_retries_matches_the_rule(self) -> None:
        self._assert_same("http_max_retries")

    def test_http_retry_delay_matches_the_rule(self) -> None:
        self._assert_same("http_retry_delay")


if __name__ == "__main__":
    unittest.main()

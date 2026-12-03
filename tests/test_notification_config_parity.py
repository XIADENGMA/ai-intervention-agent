r"""通知设置的二次 clamp 范围必须与 ``config/sections.rs`` 的 ``NOTIFICATION`` 规则一致。

四个字段（``retry_count``、``retry_delay``、``bark_timeout``、``sound_volume``）在
``config/sections.rs`` 里有一份边界，在 ``notify/settings.rs`` 的 ``normalize`` 里再 clamp 一次。
二者须一致，否则配置会在两处被 silent-truncate。边界自 Rust 源码读取，不硬编码数字。

The Rust cutover removed the Python code that this file tested. The Python models are gone, so the
two copies that the test compares are now the two Rust ones. The record is
docs/rust-rewrite/cutover/tests-done-b.tsv.
"""

from __future__ import annotations

import re
import unittest
from pathlib import Path

REPO_ROOT = Path(__file__).resolve().parent.parent
SRC = REPO_ROOT / "crates" / "ai-intervention-agent" / "src"
SECTIONS_RS = SRC / "config" / "sections.rs"
SETTINGS_RS = SRC / "notify" / "settings.rs"


def _number(text: str) -> int:
    return int(text.replace("_", ""))


def _rule_bounds(field: str) -> tuple[int, int]:
    """``("retry_count", Rule::Int(0, 10, 3))`` 里的下界与上界。"""
    match = re.search(
        rf'\("{field}", Rule::Int\(([\d_]+), ([\d_]+), [\d_]+\)\)',
        SECTIONS_RS.read_text(encoding="utf-8"),
    )
    assert match, f"sections.rs 没有 `{field}` 的 Rule::Int"
    return _number(match.group(1)), _number(match.group(2))


def _clamp_bounds(field: str) -> tuple[int, int]:
    """``config.retry_count = config.retry_count.clamp(0, 10);`` 里的下界与上界。"""
    match = re.search(
        rf"config\.{field} = config\.{field}\.clamp\(([\d_]+), ([\d_]+)\);",
        SETTINGS_RS.read_text(encoding="utf-8"),
    )
    assert match, f"settings.rs 的 normalize 没有 clamp `{field}`"
    return _number(match.group(1)), _number(match.group(2))


class TestNotificationClampsMatchTheRules(unittest.TestCase):
    """``normalize`` 的二次 clamp 必须 = ``sections.rs`` 的规则边界。"""

    def _assert_same(self, field: str) -> None:
        self.assertEqual(
            _clamp_bounds(field),
            _rule_bounds(field),
            f"notify/settings.rs clamps `{field}` to {_clamp_bounds(field)} but "
            f"config/sections.rs allows {_rule_bounds(field)}. "
            "Update one of them so they stay in lockstep.",
        )

    def test_retry_count_matches_the_rule(self) -> None:
        self._assert_same("retry_count")

    def test_retry_delay_matches_the_rule(self) -> None:
        self._assert_same("retry_delay")

    def test_bark_timeout_matches_the_rule(self) -> None:
        self._assert_same("bark_timeout")

    def test_sound_volume_matches_the_rule(self) -> None:
        self._assert_same("sound_volume")

    def test_the_scanners_read_what_is_there(self) -> None:
        # a scanner that reads nothing would make every other test fail, not pass; this pins the
        # numbers once so that a moved bound is a decision, not a drift
        self.assertEqual(_rule_bounds("retry_count"), (0, 10))
        self.assertEqual(_rule_bounds("sound_volume"), (0, 100))


if __name__ == "__main__":
    unittest.main()

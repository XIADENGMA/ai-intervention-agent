"""Dependency pin and runtime: ``fastmcp`` major must stay at 3 or higher.

1. ``pyproject.toml`` lists ``fastmcp>=3.0.0`` (or a higher major floor).
2. The installed package reports ``major >= 3``.

These tests guard the floor only. The real pin in ``pyproject.toml`` is higher than 3 and
carries an upper bound.
"""

from __future__ import annotations

import importlib.metadata
import re
import unittest
from pathlib import Path

PYPROJECT_PATH = Path(__file__).resolve().parent.parent / "pyproject.toml"


def _read_fastmcp_pin() -> str | None:
    text = PYPROJECT_PATH.read_text(encoding="utf-8")
    m = re.search(r'"fastmcp([><=!~][^"]+)"', text)
    return m.group(1) if m else None


def _read_fastmcp_major() -> int:
    """返回当前安装 fastmcp 的 major 版本号。"""
    raw = importlib.metadata.version("fastmcp")
    # PEP 440: major.minor.patch[.postN][.devN][.aN][bN][rcN]
    m = re.match(r"^(\d+)", raw)
    assert m is not None, f"无法解析 fastmcp 版本号: {raw!r}"
    return int(m.group(1))


class TestFastmcpBaselinePin(unittest.TestCase):
    """``pyproject.toml`` must pin ``fastmcp>=3.0.0``."""

    def test_pyproject_has_fastmcp_3_pin(self) -> None:
        pin = _read_fastmcp_pin()
        self.assertIsNotNone(
            pin,
            "pyproject.toml 里找不到 fastmcp 依赖（baseline 要求 fastmcp 3+）",
        )
        assert pin is not None
        m = re.match(r">=(\d+)\.", pin)
        self.assertIsNotNone(
            m,
            f"fastmcp pin {pin!r} 不是 '>=X.Y.Z' 形式，"
            f"至少应为 '>=3.x.y'（避免无意义放宽到 ~=3.0 等）",
        )
        assert m is not None
        self.assertGreaterEqual(
            int(m.group(1)),
            3,
            f"fastmcp pin {pin!r} major 低于 3；baseline 要求 >=3.0.0，"
            f"AIIA 已先于 upstream 3+ 个 minor 采用，禁止回退",
        )


class TestFastmcpRuntimeMajor(unittest.TestCase):
    """Installed ``fastmcp`` major must be >= 3."""

    def test_installed_major_is_3_or_higher(self) -> None:
        major = _read_fastmcp_major()
        self.assertGreaterEqual(
            major,
            3,
            f"实际安装 fastmcp major={major} < 3 — 与 pyproject.toml pin 不一致，"
            f"可能是 venv 出问题或 lockfile 漂移",
        )


if __name__ == "__main__":
    unittest.main()

"""Status 色不得在组件 CSS 规则里硬编码 hex；须通过 ``var(--*-500)`` 等 token。

允许在 ``:root`` / ``[data-theme]`` 的 token 定义行写 hex；注释与少数 baseline 测试中的字面量除外。
扫描旧版 status hex 及 ``rgba(R,G,B,1)`` 是否在 token 定义之外出现。
"""

from __future__ import annotations

import re
import unittest
from pathlib import Path

CSS_PATH = (
    Path(__file__).resolve().parent.parent
    / "src"
    / "ai_intervention_agent"
    / "static"
    / "css"
    / "main.css"
)

# WCAG 升级前遗留的 status hex（须从规则体中清除）
OLD_STATUS_HEXES = {
    "dark-error": "#ef4444",  # → #f87171
    "dark-info": "#3b82f6",  # → #60a5fa
    "light-success": "#788c5d",  # → #506840
    "light-warning": "#f59e0b",  # → #825005
    "light-error": "#c54d47",  # → #b03d38
    "light-info": "#6a9bcc",  # → #2e5e8c
}

# 当前 token 定义中的 status hex（只允许出现在 ``--token: #...`` 行）
NEW_STATUS_HEXES = {
    "dark-error": "#f87171",
    "dark-info": "#60a5fa",
    "light-success": "#506840",
    "light-warning": "#825005",
    "light-error": "#b03d38",
    "light-info": "#2e5e8c",
}


def _hex_to_rgb(hex_value: str) -> tuple[int, int, int]:
    """``#ef4444`` → (239, 68, 68)"""
    h = hex_value.lstrip("#")
    return (int(h[0:2], 16), int(h[2:4], 16), int(h[4:6], 16))


def _strip_comments(css: str) -> str:
    """剥 ``/* ... */`` 注释，避免误命中。"""
    return re.sub(r"/\*.*?\*/", "", css, flags=re.DOTALL)


def _hex_outside_token_defs(css: str, hex_value: str) -> list[str]:
    r"""返回 ``hex_value`` 在 CSS 中非 ``--xxx: HEX;`` token 定义行的
    所有引用上下文。

    Strategy：
    1. 剥注释
    2. 用 regex 切分所有"行"
    3. 过滤掉匹配 ``--token:\s*HEX`` 的 token 定义行
    4. 返回剩下含 HEX 的行（这些是潜在 hardcode 泄漏）

    case-insensitive 匹配。
    """
    stripped = _strip_comments(css)
    pattern = re.compile(re.escape(hex_value), re.IGNORECASE)
    token_def_pattern = re.compile(
        r"--[a-zA-Z0-9_-]+:\s*" + re.escape(hex_value),
        re.IGNORECASE,
    )
    # rgba(rgb) 形式也是合法的间接引用（如 --error-bg: rgba(248, 113, 113, 0.15)）
    # 但 rgba 不含 ``#``，所以不会被这里捕获
    offenders: list[str] = []
    for line_num, line in enumerate(stripped.split("\n"), start=1):
        if pattern.search(line) and not token_def_pattern.search(line):
            offenders.append(f"line {line_num}: {line.strip()}")
    return offenders


class TestNoOldStatusHexHardcoded(unittest.TestCase):
    """旧版 status hex 不应出现在 token 定义之外的 CSS 规则里。"""

    @classmethod
    def setUpClass(cls) -> None:
        cls.css = CSS_PATH.read_text(encoding="utf-8")

    def test_old_dark_error_hex_not_hardcoded(self) -> None:
        offenders = _hex_outside_token_defs(self.css, OLD_STATUS_HEXES["dark-error"])
        self.assertEqual(
            offenders,
            [],
            f"旧 dark error hex {OLD_STATUS_HEXES['dark-error']} 不应再有硬编码"
            f"（应使用 token {NEW_STATUS_HEXES['dark-error']} 或 var(--error-500)）；"
            f"用 var(--error-500) 替换：\n  " + "\n  ".join(offenders),
        )

    def test_old_dark_info_hex_not_hardcoded(self) -> None:
        offenders = _hex_outside_token_defs(self.css, OLD_STATUS_HEXES["dark-info"])
        self.assertEqual(
            offenders,
            [],
            f"旧 dark info hex {OLD_STATUS_HEXES['dark-info']} 不应再有硬编码"
            f"（应使用 token {NEW_STATUS_HEXES['dark-info']} 或 var(--info-500)）；"
            f"用 var(--info-500) 替换：\n  " + "\n  ".join(offenders),
        )

    def test_old_light_warning_hex_not_hardcoded(self) -> None:
        offenders = _hex_outside_token_defs(self.css, OLD_STATUS_HEXES["light-warning"])
        # warning 旧值 #f59e0b 同时是 dark 主题的 warning（dark 没升级），
        # 所以 :root 内有 1 处合法 token 定义。_hex_outside_token_defs
        # 已过滤 token 行，offenders 应为空。
        self.assertEqual(
            offenders,
            [],
            f"旧 light warning hex {OLD_STATUS_HEXES['light-warning']} 不应再有"
            f"硬编码（light 主题应使用 {NEW_STATUS_HEXES['light-warning']} token）；"
            f"\n  " + "\n  ".join(offenders),
        )

    def test_old_light_error_hex_not_hardcoded(self) -> None:
        offenders = _hex_outside_token_defs(self.css, OLD_STATUS_HEXES["light-error"])
        self.assertEqual(
            offenders,
            [],
            f"旧 light error hex {OLD_STATUS_HEXES['light-error']} 不应再有硬编码"
            f"（light 主题应使用 {NEW_STATUS_HEXES['light-error']} token）；"
            f"\n  " + "\n  ".join(offenders),
        )


class TestNewStatusHexOnlyInTokenDefs(unittest.TestCase):
    """新版 status hex 只允许出现在 token 定义行。"""

    @classmethod
    def setUpClass(cls) -> None:
        cls.css = CSS_PATH.read_text(encoding="utf-8")

    def test_new_status_hexes_only_in_token_defs(self) -> None:
        """每个新 hex 只允许出现在 ``--token: HEX;`` 形式中。"""
        for name, hex_value in NEW_STATUS_HEXES.items():
            offenders = _hex_outside_token_defs(self.css, hex_value)
            self.assertEqual(
                offenders,
                [],
                f"新 status hex {hex_value} ({name}) 在 token 定义外硬编码 = "
                f"漂移源。请用 var(--xxx-500) 替换：\n  " + "\n  ".join(offenders),
            )


# alpha=1 的 rgba 与 hex 等价，也须在 token 定义之外禁止硬编码（仅检测 alpha=1 / 1.0）。


def _rgba_alpha_one_outside_token_defs(css: str, hex_value: str) -> list[str]:
    """搜索 ``rgba(R, G, B, 1)`` / ``rgba(R, G, B, 1.0)`` 形式（alpha=1，
    等价于 hex_value），但排除 token 定义行（保持与 hex 检测一致语义）。

    返回潜在 hardcode 泄漏行（含行号 + 内容）。
    """
    r, g, b = _hex_to_rgb(hex_value)
    stripped = _strip_comments(css)
    pattern = re.compile(
        rf"rgba\(\s*{r}\s*,\s*{g}\s*,\s*{b}\s*,\s*1(?:\.0+)?\s*\)",
        re.IGNORECASE,
    )
    token_def_pattern = re.compile(
        rf"--[a-zA-Z0-9_-]+:\s*rgba\(\s*{r}\s*,\s*{g}\s*,\s*{b}\s*,\s*1(?:\.0+)?\s*\)",
        re.IGNORECASE,
    )
    offenders: list[str] = []
    for line_num, line in enumerate(stripped.split("\n"), start=1):
        if pattern.search(line) and not token_def_pattern.search(line):
            offenders.append(f"line {line_num}: {line.strip()}")
    return offenders


class TestNoOldStatusRgbaAlphaOneHardcoded(unittest.TestCase):
    """旧 status 色对应的 ``rgba(R,G,B,1)`` 不得在 token 定义之外硬编码。"""

    @classmethod
    def setUpClass(cls) -> None:
        cls.css = CSS_PATH.read_text(encoding="utf-8")

    def test_old_dark_error_rgba_alpha_one_not_hardcoded(self) -> None:
        offenders = _rgba_alpha_one_outside_token_defs(
            self.css, OLD_STATUS_HEXES["dark-error"]
        )
        self.assertEqual(
            offenders,
            [],
            "旧 dark error rgba(239, 68, 68, 1) 不应再硬编码（=旧 #ef4444 漂移）；"
            "用 var(--error-500) 替换：\n  " + "\n  ".join(offenders),
        )

    def test_old_dark_info_rgba_alpha_one_not_hardcoded(self) -> None:
        offenders = _rgba_alpha_one_outside_token_defs(
            self.css, OLD_STATUS_HEXES["dark-info"]
        )
        self.assertEqual(
            offenders,
            [],
            "旧 dark info rgba(59, 130, 246, 1) 不应再硬编码；\n  "
            + "\n  ".join(offenders),
        )

    def test_old_light_warning_rgba_alpha_one_not_hardcoded(self) -> None:
        offenders = _rgba_alpha_one_outside_token_defs(
            self.css, OLD_STATUS_HEXES["light-warning"]
        )
        self.assertEqual(
            offenders,
            [],
            "旧 light warning rgba(245, 158, 11, 1) 不应再硬编码；\n  "
            + "\n  ".join(offenders),
        )

    def test_old_light_error_rgba_alpha_one_not_hardcoded(self) -> None:
        offenders = _rgba_alpha_one_outside_token_defs(
            self.css, OLD_STATUS_HEXES["light-error"]
        )
        self.assertEqual(
            offenders,
            [],
            "旧 light error rgba(197, 77, 71, 1) 不应再硬编码；\n  "
            + "\n  ".join(offenders),
        )


if __name__ == "__main__":
    unittest.main()

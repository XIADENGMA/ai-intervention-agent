"""``web_ui.html`` 里装饰性 SVG 必须带 ``aria-hidden="true"`` 和 ``focusable="false"``。

未隐藏的 SVG 会让读屏器先报 "graphic" 再读按钮文案，纯噪声。``btn-icon`` / ``section-icon`` /
``theme-icon`` 旁已有文本或 ``aria-label``，应用双属性从无障碍树摘掉并避免 legacy 浏览器给 SVG 焦点。

语义型 SVG 不加 ``MEANINGFUL_SVG_CLASSES`` 白名单就必须可读（``role="img"``、``aria-label`` 或
``<title>``）。白名单现为空。
"""

from __future__ import annotations

import re
import unittest
from pathlib import Path

REPO_ROOT = Path(__file__).resolve().parent.parent
HTML_PATH = REPO_ROOT / "src" / "ai_intervention_agent" / "templates" / "web_ui.html"

MEANINGFUL_SVG_CLASSES: set[str] = set()


def _read_html() -> str:
    return HTML_PATH.read_text(encoding="utf-8")


def _enumerate_svgs(html: str) -> list[tuple[int, str, str]]:
    """返回 (line_no, opening_tag, class_attr) 三元组。"""
    results: list[tuple[int, str, str]] = []
    for match in re.finditer(r"<svg\b[^>]*>", html):
        opening_tag = match.group(0)
        line_no = html[: match.start()].count("\n") + 1
        class_match = re.search(r'class="([^"]*)"', opening_tag)
        class_attr = class_match.group(1) if class_match else ""
        results.append((line_no, opening_tag, class_attr))
    return results


class TestAllSvgsHaveAriaHidden(unittest.TestCase):
    def test_every_svg_has_aria_hidden_true(self) -> None:
        html = _read_html()
        svgs = _enumerate_svgs(html)
        missing: list[tuple[int, str]] = []
        for line_no, opening_tag, class_attr in svgs:
            classes = set(class_attr.split())
            if classes & MEANINGFUL_SVG_CLASSES:
                continue
            if 'aria-hidden="true"' not in opening_tag:
                missing.append((line_no, class_attr or "(no class)"))
        self.assertEqual(
            missing,
            [],
            msg=(
                "web_ui.html 中所有装饰性 <svg> 必须包含 "
                'aria-hidden="true"（否则屏幕阅读器会宣读 "graphic" 噪声）。'
                "缺失列表（行号，class）："
                f"{missing}。修复：给每个 SVG opening tag 加 "
                '`aria-hidden="true" focusable="false"`；若 SVG 真的承载语义，'
                "请加到本测试的 MEANINGFUL_SVG_CLASSES allowlist 并配上 "
                'role="img" + aria-label。'
            ),
        )


class TestAllSvgsHaveFocusableFalse(unittest.TestCase):
    def test_every_svg_has_focusable_false(self) -> None:
        html = _read_html()
        svgs = _enumerate_svgs(html)
        missing: list[tuple[int, str]] = []
        for line_no, opening_tag, class_attr in svgs:
            classes = set(class_attr.split())
            if classes & MEANINGFUL_SVG_CLASSES:
                continue
            if 'focusable="false"' not in opening_tag:
                missing.append((line_no, class_attr or "(no class)"))
        self.assertEqual(
            missing,
            [],
            msg=(
                "web_ui.html 中所有装饰性 <svg> 必须包含 "
                'focusable="false"（IE/legacy Edge 行为：SVG 默认可 focus, '
                "AT 仍会读出，aria-hidden 救不了）。缺失列表（行号，class）："
                f"{missing}。"
            ),
        )


class TestExistingPatternUnchanged(unittest.TestCase):
    """L340 / L1695 的 ``aria-hidden`` + ``focusable="false"`` 模式保持不变。"""

    def test_reference_pattern_intact(self) -> None:
        html = _read_html()
        svgs = _enumerate_svgs(html)
        with_both_attrs = [
            (line_no, class_attr)
            for line_no, opening_tag, class_attr in svgs
            if 'aria-hidden="true"' in opening_tag
            and 'focusable="false"' in opening_tag
        ]
        self.assertGreaterEqual(
            len(with_both_attrs),
            2,
            msg=(
                "至少有 2 个 <svg> 同时含 aria-hidden + "
                "focusable, 作为模式参考。如果数量低于 2, 说明 reference 实现"
                "被误删，应当回滚。"
            ),
        )


class TestExpectedTotalSvgCount(unittest.TestCase):
    """SVG 总数不应意外大跌；删模板某块时应显式更新这个 baseline。"""

    EXPECTED_MIN_SVG_COUNT = 25

    def test_total_svg_count_within_band(self) -> None:
        html = _read_html()
        svgs = _enumerate_svgs(html)
        self.assertGreaterEqual(
            len(svgs),
            self.EXPECTED_MIN_SVG_COUNT,
            msg=(
                f"web_ui.html SVG 数量 ({len(svgs)}) "
                f"明显低于 baseline ({self.EXPECTED_MIN_SVG_COUNT}). "
                "如果是有意删模板部分，请同步更新 EXPECTED_MIN_SVG_COUNT。"
                "如果是意外回滚，请检查 git history."
            ),
        )


if __name__ == "__main__":
    unittest.main()

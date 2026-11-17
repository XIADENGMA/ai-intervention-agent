"""Icon-only buttons in ``web_ui.html`` need ``aria-label`` or ``aria-labelledby`` (WCAG 4.1.2).

``title`` alone is not enough. Close/icon-only class patterns are included.
``#open-config-file-btn`` must use ``data-i18n-aria-label="settings.openConfigInIde"``.
"""

from __future__ import annotations

import re
import unittest
from pathlib import Path

HTML_PATH = (
    Path(__file__).resolve().parent.parent
    / "src"
    / "ai_intervention_agent"
    / "templates"
    / "web_ui.html"
)

ICON_BUTTON_CLASS_RE = re.compile(
    # Treat ``*-close`` buttons as icon-only, not only ``close-btn``.
    r"class=\"[^\"]*(?:btn-icon-only|close-btn|tab-close|btn-circle|\w+-close\b)[^\"]*\"",
    re.IGNORECASE,
)
HAS_ARIA_LABEL_RE = re.compile(r"\baria-label\s*=|aria-labelledby\s*=", re.IGNORECASE)
BUTTON_TAG_RE = re.compile(r"<button\b([^>]*)>", re.IGNORECASE)


def _find_icon_buttons_without_aria_label(html: str) -> list[str]:
    """Returns list of icon-style button opening tags without aria-label/aria-labelledby."""
    offenders: list[str] = []
    for m in BUTTON_TAG_RE.finditer(html):
        attrs = m.group(1)
        if ICON_BUTTON_CLASS_RE.search(attrs) and not HAS_ARIA_LABEL_RE.search(attrs):
            summary = re.sub(r"\s+", " ", m.group(0)).strip()[:200]
            offenders.append(summary)
    return offenders


class TestIconButtonsHaveAriaLabel(unittest.TestCase):
    """Icon-style buttons must have an accessible name."""

    @classmethod
    def setUpClass(cls) -> None:
        cls.html = HTML_PATH.read_text(encoding="utf-8")

    def test_no_icon_only_button_without_aria_label(self) -> None:
        offenders = _find_icon_buttons_without_aria_label(self.html)
        self.assertEqual(
            offenders,
            [],
            "· 以下 icon-style <button> 缺少 aria-label 或 aria-labelledby"
            "（WCAG 4.1.2 violation，title 单独不充分）:\n  - "
            + "\n  - ".join(offenders),
        )


class TestOpenConfigButtonI18nAriaLabel(unittest.TestCase):
    """``#open-config-file-btn`` must declare ``data-i18n-aria-label``."""

    @classmethod
    def setUpClass(cls) -> None:
        cls.html = HTML_PATH.read_text(encoding="utf-8")

    def test_btn_has_data_i18n_aria_label(self) -> None:
        # 截取 open-config-file-btn 整个 opening tag（跨多行）
        tag_match = re.search(
            r"<button\b[^>]*?id=\"open-config-file-btn\"[^>]*?>",
            self.html,
            re.DOTALL,
        )
        self.assertIsNotNone(
            tag_match,
            "找不到 #open-config-file-btn；页面应包含该按钮。",
        )
        assert tag_match is not None
        attrs = tag_match.group(0)
        self.assertIn(
            'data-i18n-aria-label="settings.openConfigInIde"',
            attrs,
            "#open-config-file-btn 缺少 data-i18n-aria-label，aria-label 不会跟随语言切换",
        )
        self.assertIn(
            "aria-label=",
            attrs,
            "#open-config-file-btn 缺少 aria-label 默认值 (WCAG 4.1.2)",
        )


if __name__ == "__main__":
    unittest.main()

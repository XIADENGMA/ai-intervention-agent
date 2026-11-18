"""``#image-modal`` 须符合 WCAG 4.1.2 / ARIA Dialog Pattern.

``#image-modal`` 需要 ``role=dialog``、``aria-modal=true``、可访问名称 (``aria-label`` /
``aria-labelledby``)，以及 ``data-i18n-aria-label="page.imagePreview"``.
``.image-modal-close`` 仅有 ``×`` 字符，须有 ``aria-label``.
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


def _extract_tag_by_id(html: str, tag_id: str) -> str | None:
    """提取 ``id=tag_id`` 的开标签（跨多行）。"""
    m = re.search(
        rf"<(?:div|section|aside|dialog)\b[^>]*?\bid=\"{re.escape(tag_id)}\"[^>]*?>",
        html,
        re.DOTALL,
    )
    return m.group(0) if m else None


def _extract_button_by_class(html: str, cls: str) -> str | None:
    """提取 ``class*=cls`` 的第一个 button 开标签（跨多行）。"""
    m = re.search(
        rf"<button\b[^>]*?\bclass=\"[^\"]*\b{re.escape(cls)}\b[^\"]*\"[^>]*?>",
        html,
        re.DOTALL,
    )
    return m.group(0) if m else None


class TestImageModalDialogSemantics(unittest.TestCase):
    """``#image-modal`` 须有完整 dialog pattern (WCAG 4.1.2)。"""

    @classmethod
    def setUpClass(cls) -> None:
        cls.html = HTML_PATH.read_text(encoding="utf-8")

    def test_has_role_dialog(self) -> None:
        tag = _extract_tag_by_id(self.html, "image-modal")
        self.assertIsNotNone(tag, "找不到 #image-modal；image modal 必须存在")
        assert tag is not None
        self.assertRegex(
            tag,
            r'role\s*=\s*"dialog"',
            '#image-modal 缺 role="dialog" (WCAG 4.1.2 + ARIA Dialog Pattern)',
        )

    def test_has_aria_modal_true(self) -> None:
        tag = _extract_tag_by_id(self.html, "image-modal")
        assert tag is not None
        self.assertRegex(
            tag,
            r'aria-modal\s*=\s*"true"',
            '#image-modal 缺 aria-modal="true" (ARIA Dialog Pattern)',
        )

    def test_has_aria_label_or_labelledby(self) -> None:
        tag = _extract_tag_by_id(self.html, "image-modal")
        assert tag is not None
        self.assertRegex(
            tag,
            r"aria-label\s*=|aria-labelledby\s*=",
            "#image-modal 缺 aria-label 或 aria-labelledby (WCAG 4.1.2)",
        )

    def test_has_i18n_aria_label_for_locale_change(self) -> None:
        tag = _extract_tag_by_id(self.html, "image-modal")
        assert tag is not None
        self.assertIn(
            'data-i18n-aria-label="page.imagePreview"',
            tag,
            "#image-modal 缺 data-i18n-aria-label，切换语言时 aria-label 不会更新",
        )


class TestImageModalCloseButton(unittest.TestCase):
    """``.image-modal-close`` 须有 ``aria-label``（内容仅 ``×``）。"""

    @classmethod
    def setUpClass(cls) -> None:
        cls.html = HTML_PATH.read_text(encoding="utf-8")

    def test_close_button_has_aria_label(self) -> None:
        tag = _extract_button_by_class(self.html, "image-modal-close")
        self.assertIsNotNone(tag, "找不到 .image-modal-close button；关闭按钮必须存在")
        assert tag is not None
        self.assertRegex(
            tag,
            r"aria-label\s*=|aria-labelledby\s*=",
            ".image-modal-close 缺 accessible name (内容仅 × 字符，"
            "screen reader 朗读为 'multiplication sign')",
        )

    def test_close_button_has_type_button(self) -> None:
        # 在 <form> 内 button 默认 type=submit，须写 type="button"
        tag = _extract_button_by_class(self.html, "image-modal-close")
        assert tag is not None
        self.assertRegex(
            tag,
            r'type\s*=\s*"button"',
            '.image-modal-close 缺 type="button"，'
            "在 form 上下文里默认 type=submit 会触发意外提交",
        )


class TestImagePreviewI18nKeyExists(unittest.TestCase):
    """``page.imagePreview`` 须在 en / zh-CN / zh-TW 三个 locale 都存在。"""

    LOCALES_DIR = (
        Path(__file__).resolve().parent.parent
        / "src"
        / "ai_intervention_agent"
        / "static"
        / "locales"
    )

    def test_key_in_all_required_locales(self) -> None:
        import json

        missing: list[str] = []
        for lang in ("en", "zh-CN", "zh-TW"):
            path = self.LOCALES_DIR / f"{lang}.json"
            data = json.loads(path.read_text(encoding="utf-8"))
            if "imagePreview" not in data.get("page", {}):
                missing.append(lang)
        self.assertEqual(
            missing,
            [],
            f"page.imagePreview 缺失于 locale(s): {missing}。"
            "三个语言文件必须同步（见 .github/CONTRIBUTING.md 的 Translations 一节）",
        )


if __name__ == "__main__":
    unittest.main()

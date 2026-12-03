"""iOS Safari「添加到主屏幕」提示横幅：JS、CSS、i18n、静态资源与模板注册。

After the cutover the Python product and the page scripts are gone. This file keeps the tests that read files that stay: the page template, the stylesheets, the locales, the guides and the VS Code panel.
"""

from __future__ import annotations

import json
import re
import unittest
from pathlib import Path

_REPO_ROOT = Path(__file__).resolve().parent.parent
_SRC_DIR = _REPO_ROOT / "src" / "ai_intervention_agent"
_STATIC_DIR = _SRC_DIR / "static"
_CSS_DIR = _STATIC_DIR / "css"
_LOCALES_DIR = _STATIC_DIR / "locales"


def _read(path: Path) -> str:
    return path.read_text(encoding="utf-8")


# ---------------------------------------------------------------------------
# §2 CSS
# ---------------------------------------------------------------------------
class TestCssStyles(unittest.TestCase):
    def setUp(self) -> None:
        self.css = _read(_CSS_DIR / "main.css")

    def test_banner_style_present(self) -> None:
        self.assertIn(".ios-a2hs-banner {", self.css)
        self.assertIn(".ios-a2hs-banner.ios-a2hs-banner--visible", self.css)
        self.assertIn(".ios-a2hs-banner__title", self.css)
        self.assertIn(".ios-a2hs-banner__desc", self.css)
        self.assertIn(".ios-a2hs-banner__dismiss", self.css)

    def test_position_fixed_bottom(self) -> None:
        m = re.search(r"\.ios-a2hs-banner \{[^}]+\}", self.css, re.DOTALL)
        assert m is not None
        block = m.group(0)
        self.assertIn("position: fixed", block)
        self.assertIn("bottom:", block)

    def test_safe_area_inset_support(self) -> None:
        # iOS notch / home-bar 安全区
        m = re.search(r"\.ios-a2hs-banner \{[^}]+\}", self.css, re.DOTALL)
        assert m is not None
        block = m.group(0)
        self.assertIn("env(safe-area-inset", block, "必须支持 iOS 安全区")

    def test_light_theme_overrides_present(self) -> None:
        self.assertIn('[data-theme="light"] .ios-a2hs-banner', self.css)

    def test_prefers_reduced_motion_disabled_anim(self) -> None:
        # 必须 honor prefers-reduced-motion
        m = re.search(
            r"@media \(prefers-reduced-motion: reduce\) \{[^}]*?\.ios-a2hs-banner[^}]*\}",
            self.css,
            re.DOTALL,
        )
        assert m is not None, "prefers-reduced-motion 必须 disable 上滑动画"

    def test_uses_brand_accent(self) -> None:
        # 品牌强调色：陶土橙 rgb(217, 119, 87)
        m = re.search(r"\.ios-a2hs-banner \{[^}]+\}", self.css, re.DOTALL)
        assert m is not None
        block = m.group(0)
        self.assertIn("217, 119, 87", block, "border 必须用品牌陶土橙 accent")


# ---------------------------------------------------------------------------
# §3 i18n
# ---------------------------------------------------------------------------
_REQUIRED_KEYS = ("title", "desc", "dismissTitle", "dismissAriaLabel")


def _load_locale(name: str) -> dict:
    return json.loads(_read(_LOCALES_DIR / name))


class TestI18nKeys(unittest.TestCase):
    def _assert_block(self, locale: str) -> None:
        data = _load_locale(locale)
        page = data.get("page", {})
        block = page.get("iosA2hs")
        self.assertIsInstance(block, dict, f"{locale} 缺失 page.iosA2hs 块")
        for key in _REQUIRED_KEYS:
            self.assertIn(key, block, f"{locale} 缺失 page.iosA2hs.{key}")
            self.assertTrue(
                isinstance(block[key], str) and block[key].strip(),
                f"{locale} page.iosA2hs.{key} 为空",
            )

    def test_en_block(self) -> None:
        self._assert_block("en.json")

    def test_zh_cn_block(self) -> None:
        self._assert_block("zh-CN.json")

    def test_zh_tw_block(self) -> None:
        self._assert_block("zh-TW.json")

    def test_zh_translated_not_english_passthrough(self) -> None:
        en = _load_locale("en.json")["page"]["iosA2hs"]
        zh = _load_locale("zh-CN.json")["page"]["iosA2hs"]
        for key in _REQUIRED_KEYS:
            self.assertNotEqual(
                en[key],
                zh[key],
                f"zh-CN page.iosA2hs.{key} 未翻译（与英文 fallback 同字）",
            )


if __name__ == "__main__":
    unittest.main()

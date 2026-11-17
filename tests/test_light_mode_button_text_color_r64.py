"""浅色主题下按钮内 ``span`` 继承按钮文字色；hover 不用 iOS 蓝阴影与位移动画。

CSS 须有 ``[data-theme='light'] .btn span { color: inherit }`` 等规则；模板按钮仍包 ``<span data-i18n>``。
"""

from __future__ import annotations

import re
import unittest
from pathlib import Path

REPO_ROOT = Path(__file__).resolve().parents[1]
CSS_FILE = REPO_ROOT / "src" / "ai_intervention_agent" / "static" / "css" / "main.css"
TEMPLATE_FILE = (
    REPO_ROOT / "src" / "ai_intervention_agent" / "templates" / "web_ui.html"
)

# 容忍 single/double quote、theme attr 内随意空白
_THEME_LIGHT_PREFIX = r"\[data-theme=['\"]light['\"]\]"


def _read_css() -> str:
    if not CSS_FILE.exists():
        raise FileNotFoundError(f"main.css 不存在：{CSS_FILE}")
    return CSS_FILE.read_text(encoding="utf-8")


def _read_template() -> str:
    if not TEMPLATE_FILE.exists():
        raise FileNotFoundError(f"web_ui.html 不存在：{TEMPLATE_FILE}")
    return TEMPLATE_FILE.read_text(encoding="utf-8")


class TestR64ButtonSpanInheritsLightColor(unittest.TestCase):
    """浅色模式按钮内 span 使用 ``color: inherit``。"""

    def setUp(self) -> None:
        self.css = _read_css()

    def test_btn_span_color_inherit_rule_exists(self) -> None:
        """``[data-theme='light'] .btn span`` 必须 ``color: inherit``。

        允许 ``.btn`` / ``.btn-secondary`` / ``.btn-primary`` 三系列任一
        以逗号分隔同时出现，只要修复规则块整体存在即可。
        """
        # 匹配整个规则块，规则的选择器列表可包含多个并列项
        pattern = re.compile(
            _THEME_LIGHT_PREFIX
            + r"\s+\.btn(?:-(?:primary|secondary))?\s+span[^{]*\{[^}]*color\s*:\s*inherit\s*[;}]",
            re.DOTALL,
        )
        self.assertRegex(
            self.css,
            pattern,
            "未找到浅色主题修复规则 ``[data-theme='light'] .btn span "
            "{ color: inherit }``。修改 main.css 后须保持该规则。",
        )

    def test_all_three_btn_variants_covered(self) -> None:
        """三种 .btn 变体必须都被覆盖（btn / btn-primary / btn-secondary）。"""
        for variant in ("btn", "btn-primary", "btn-secondary"):
            with self.subTest(variant=variant):
                pattern = re.compile(
                    _THEME_LIGHT_PREFIX + r"\s+\." + re.escape(variant) + r"\s+span",
                    re.IGNORECASE,
                )
                self.assertRegex(
                    self.css,
                    pattern,
                    f"必须显式覆盖 .{variant} span 选择器（找到的规则缺失）。",
                )


class TestR64HoverEffectsLightMode(unittest.TestCase):
    """浅色模式按钮 hover 阴影与 ``::after`` 发光层。"""

    def setUp(self) -> None:
        self.css = _read_css()

    def test_hover_disables_translate_transform(self) -> None:
        """浅色模式 ``.btn:hover`` 必须显式 ``transform: none``。

        防止 ``.btn:hover { transform: translateY(-1px) }`` 默认规则在浅
        色模式下 leak。
        """
        pattern = re.compile(
            _THEME_LIGHT_PREFIX
            + r"\s+\.btn(?:-(?:primary|secondary))?:hover[^{]*\{[^}]*transform\s*:\s*none\s*[;}]",
            re.DOTALL,
        )
        self.assertRegex(
            self.css,
            pattern,
            "修复缺失：浅色模式 .btn:hover 应 ``transform: none``。",
        )

    def test_hover_uses_orange_box_shadow_not_blue(self) -> None:
        """浅色模式 hover 阴影必须是 Anthropic Orange（217, 119, 87），不是 iOS 蓝。"""
        pattern = re.compile(
            _THEME_LIGHT_PREFIX
            + r"\s+\.btn(?:-(?:primary|secondary))?:hover[^{]*\{[^}]*"
            r"box-shadow\s*:[^;}]*rgba\s*\(\s*217\s*,\s*119\s*,\s*87",
            re.DOTALL,
        )
        self.assertRegex(
            self.css,
            pattern,
            "修复缺失：浅色模式 .btn:hover 阴影应使用 Orange (217,119,87)，"
            "而不是默认的 iOS 蓝色 (0,122,255)。",
        )

    def test_hover_disables_after_pseudo_glow(self) -> None:
        """浅色模式 ``.btn:hover::after`` 必须 ``opacity: 0`` 关闭白色发光层。"""
        pattern = re.compile(
            _THEME_LIGHT_PREFIX
            + r"\s+\.btn:hover::after[^{]*\{[^}]*opacity\s*:\s*0\s*[;}]",
            re.DOTALL,
        )
        self.assertRegex(
            self.css,
            pattern,
            "修复缺失：浅色模式 .btn:hover::after 应 ``opacity: 0``，"
            "关闭白色发光层避免在棕红背景上「褪色」。",
        )


class TestR64TemplateButtonsStillUseSpanI18n(unittest.TestCase):
    """按钮文案须在 ``<span data-i18n>`` 内，否则浅色 span 规则不生效。"""

    # 用户最初报告的 5 个 + chrome-devtools 实测发现的 6 个，共 11 个 .btn 按钮
    EXPECTED_BTN_IDS = (
        "close-btn",
        "test-bark-notification-btn",
        "test-notification-btn",
        "reset-settings-btn",
        "reset-feedback-config-btn",
        "insert-code-btn",
        "upload-image-btn",
        "submit-btn",
        "bark-base-url-copy-btn",
        "bark-base-url-recheck-btn",
        "open-config-file-btn",
    )

    def setUp(self) -> None:
        self.html = _read_template()

    def test_all_known_btns_have_data_i18n_span_child(self) -> None:
        """11 个 .btn 系列按钮都应包含 ``<span data-i18n=...>`` 子元素。"""
        # 简单解析：抓出 <button ... id="X"> ... </button> 块（贪婪 + 跨行）
        # web_ui.html 没有嵌套 <button>，所以非贪婪到下一个 </button> 即可。
        for btn_id in self.EXPECTED_BTN_IDS:
            with self.subTest(btn_id=btn_id):
                # 仅断言 <button id="X" ...> 与 </button> 之间存在 <span data-i18n
                pattern = re.compile(
                    r'<button\b[^>]*\bid="' + re.escape(btn_id) + r'"[^>]*>'
                    r"(.*?)"
                    r"</button>",
                    re.DOTALL,
                )
                m = pattern.search(self.html)
                self.assertIsNotNone(
                    m,
                    f"模板中未找到 id={btn_id!r} 的 <button>。"
                    "若已重命名/移除，请同步更新本文件的 EXPECTED_BTN_IDS。",
                )
                assert m is not None
                inner = m.group(1)
                self.assertIn(
                    "data-i18n",
                    inner,
                    f"按钮 id={btn_id!r} 内不再嵌套 data-i18n 元素，"
                    "浅色主题 ``.btn span { color: inherit }`` 规则"
                    "可能无法覆盖该按钮文字节点。"
                    "请重新评估并更新修复范围或本测试。",
                )


if __name__ == "__main__":
    unittest.main()

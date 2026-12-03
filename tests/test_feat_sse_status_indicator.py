"""SSE connection state pill in the header (connected / reconnecting / disconnected).

JS sets ``data-sse-state``; CSS shows the pill only for abnormal states. HTML, CSS, JS hooks,
and ``page.sseStatus`` i18n keys must stay aligned.

After the cutover the Python product and the page scripts are gone. This file keeps the tests that read files that stay: the page template, the stylesheets, the locales, the guides and the VS Code panel.
"""

from __future__ import annotations

import json
import re
import unittest
from pathlib import Path

REPO_ROOT = Path(__file__).resolve().parent.parent
WEB_UI_HTML = REPO_ROOT / "src" / "ai_intervention_agent" / "templates" / "web_ui.html"
MAIN_CSS = REPO_ROOT / "src" / "ai_intervention_agent" / "static" / "css" / "main.css"
EN_JSON = REPO_ROOT / "src" / "ai_intervention_agent" / "static" / "locales" / "en.json"
ZH_JSON = (
    REPO_ROOT / "src" / "ai_intervention_agent" / "static" / "locales" / "zh-CN.json"
)


# ============================================================
# A. HTML
# ============================================================
class TestHtmlStructure(unittest.TestCase):
    def setUp(self) -> None:
        self.html = WEB_UI_HTML.read_text(encoding="utf-8")

    def test_indicator_element_present(self) -> None:
        self.assertIn(
            'id="sse-status-indicator"',
            self.html,
            "web_ui.html 必须含 ``#sse-status-indicator`` 元素",
        )

    def test_indicator_has_class(self) -> None:
        self.assertIn(
            'class="sse-status-indicator"',
            self.html,
            "元素必须带 ``.sse-status-indicator`` class 才能匹配 CSS 状态规则",
        )

    def test_indicator_has_initial_connected_state(self) -> None:
        """初始 ``data-sse-state="connected"`` 必须存在，否则 CSS 默认
        样式不会隐藏元素，会一直显示。"""
        self.assertRegex(
            self.html,
            r'id="sse-status-indicator"[^>]*data-sse-state="connected"',
            "初始 data-sse-state 必须是 connected（隐藏态）",
        )

    def test_indicator_has_aria_live(self) -> None:
        """屏幕阅读器必须能感知状态切换。"""
        m = re.search(
            r'id="sse-status-indicator"([^>]*)>',
            self.html,
            flags=re.DOTALL,
        )
        self.assertIsNotNone(m, "未找到 #sse-status-indicator opening tag")
        assert m is not None
        attrs = m.group(1)
        self.assertIn('role="status"', attrs, "必须 role=status")
        self.assertIn('aria-live="polite"', attrs, "必须 aria-live=polite")

    def test_indicator_has_i18n_attributes(self) -> None:
        """``data-i18n-title`` / ``data-i18n-aria-label`` 必须挂上，初始
        渲染就走 i18n（不依赖 JS 加载顺序）。"""
        m = re.search(
            r'id="sse-status-indicator"([^>]*)>',
            self.html,
            flags=re.DOTALL,
        )
        self.assertIsNotNone(m)
        assert m is not None
        attrs = m.group(1)
        self.assertIn(
            'data-i18n-title="page.sseStatus.connected"',
            attrs,
            "初始 title 必须走 page.sseStatus.connected key",
        )
        self.assertIn(
            'data-i18n-aria-label="page.sseStatus.connected"',
            attrs,
            "初始 aria-label 必须走 page.sseStatus.connected key",
        )

    def test_indicator_has_dot_and_label_children(self) -> None:
        # 圆点 + label 两个子元素，让 CSS 能独立 style
        self.assertIn(
            'class="sse-status-dot"',
            self.html,
            "必须有 .sse-status-dot 子元素",
        )
        self.assertIn(
            'class="sse-status-label"',
            self.html,
            "必须有 .sse-status-label 子元素",
        )

    def test_indicator_inside_header_actions(self) -> None:
        """元素位置：必须在 ``.header-actions`` 容器内（顶部右侧操作区），
        不能放在 footer 或任务列表（顶部操作区信息架构）。"""
        header_match = re.search(
            r'class="header-actions"(.*?)</div>',
            self.html,
            flags=re.DOTALL,
        )
        self.assertIsNotNone(header_match, "未找到 .header-actions 容器")
        assert header_match is not None
        self.assertIn(
            "sse-status-indicator",
            header_match.group(1),
            "SSE 指示器必须放在 .header-actions 内（视觉一致性）",
        )


# ============================================================
# B. CSS
# ============================================================
class TestCssRules(unittest.TestCase):
    def setUp(self) -> None:
        self.css = MAIN_CSS.read_text(encoding="utf-8")

    def test_base_class_present(self) -> None:
        self.assertIn(".sse-status-indicator {", self.css)

    def test_base_class_hidden_by_default(self) -> None:
        # 用 regex 抓 .sse-status-indicator { ... } 整块，确认 display: none
        m = re.search(
            r"\.sse-status-indicator\s*\{([^}]+)\}",
            self.css,
            flags=re.DOTALL,
        )
        self.assertIsNotNone(m, "未找到 .sse-status-indicator 基础规则块")
        assert m is not None
        self.assertIn(
            "display: none",
            m.group(1),
            "基础规则必须 display:none（默认 connected 状态隐藏）",
        )

    def test_three_state_selectors_present(self) -> None:
        for state in ("connected", "reconnecting", "disconnected"):
            self.assertRegex(
                self.css,
                rf'\[data-sse-state="{state}"\]',
                f"必须有 [data-sse-state={state!r}] 状态规则",
            )

    def test_reconnecting_and_disconnected_show_inline_flex(self) -> None:
        """异常态规则必须把 display 翻成 inline-flex，否则 connected 的
        display:none 会覆盖整个元素。"""
        m = re.search(
            r'\.sse-status-indicator\[data-sse-state="reconnecting"\][^{]*,[\s\n]*\.sse-status-indicator\[data-sse-state="disconnected"\]\s*\{([^}]+)\}',
            self.css,
            flags=re.DOTALL,
        )
        self.assertIsNotNone(
            m,
            "必须有合并的 reconnecting + disconnected 显示规则",
        )
        assert m is not None
        self.assertIn("display: inline-flex", m.group(1))

    def test_reconnecting_has_pulse_animation(self) -> None:
        self.assertRegex(
            self.css,
            r"animation:\s*sseStatusPulse",
            "reconnecting 状态必须有 sseStatusPulse 呼吸动画",
        )
        self.assertIn(
            "@keyframes sseStatusPulse",
            self.css,
            "必须定义 @keyframes sseStatusPulse",
        )

    def test_reduce_motion_disables_animation(self) -> None:
        """a11y：用户偏好减少动画时必须关闭呼吸效果。"""
        m = re.search(
            r"@media \(prefers-reduced-motion: reduce\)\s*\{([^@]+?)\.sse-status-indicator\[data-sse-state=\"reconnecting\"\]\s*\.sse-status-dot\s*\{([^}]+)\}",
            self.css,
            flags=re.DOTALL,
        )
        self.assertIsNotNone(
            m,
            "prefers-reduced-motion: reduce 媒体查询里必须 override "
            ".sse-status-dot 动画",
        )
        assert m is not None
        self.assertIn("animation: none", m.group(2))


# ============================================================
# D. i18n
# ============================================================
class TestI18nKeys(unittest.TestCase):
    REQUIRED_KEYS = ["label", "connected", "reconnecting", "disconnected"]

    def _load(self, p: Path) -> dict:
        return json.loads(p.read_text(encoding="utf-8"))

    def test_en_has_all_keys(self) -> None:
        en = self._load(EN_JSON)
        sse = en.get("page", {}).get("sseStatus")
        self.assertIsInstance(
            sse,
            dict,
            "en.json 必须有 page.sseStatus 命名空间",
        )
        for key in self.REQUIRED_KEYS:
            self.assertIn(
                key,
                sse,
                f"en.json page.sseStatus 缺 {key}",
            )
            self.assertIsInstance(sse[key], str)
            self.assertGreater(len(sse[key].strip()), 0)

    def test_zh_has_all_keys(self) -> None:
        zh = self._load(ZH_JSON)
        sse = zh.get("page", {}).get("sseStatus")
        self.assertIsInstance(
            sse,
            dict,
            "zh-CN.json 必须有 page.sseStatus 命名空间",
        )
        for key in self.REQUIRED_KEYS:
            self.assertIn(
                key,
                sse,
                f"zh-CN.json page.sseStatus 缺 {key}",
            )
            self.assertIsInstance(sse[key], str)
            self.assertGreater(len(sse[key].strip()), 0)

    def test_zh_distinct_from_en(self) -> None:
        """zh-CN 翻译不能照抄英文（防止 placeholder 漏译）。"""
        en = self._load(EN_JSON).get("page", {}).get("sseStatus", {})
        zh = self._load(ZH_JSON).get("page", {}).get("sseStatus", {})
        for key in self.REQUIRED_KEYS:
            self.assertNotEqual(
                en.get(key),
                zh.get(key),
                f"page.sseStatus.{key} 中英文必须不同（防 placeholder 漏译）",
            )


# DOM/CSS anchors
class TestDesignAnchors(unittest.TestCase):
    def test_html_has_feat_anchor_comment(self) -> None:
        # 注释锚点已清理，改锁功能的 DOM id 本身
        self.assertIn(
            'id="sse-status-indicator"',
            WEB_UI_HTML.read_text(encoding="utf-8"),
            "web_ui.html 必须有 sse-status-indicator 元素",
        )

    def test_css_has_feat_anchor_comment(self) -> None:
        # 注释清理后锚点改为锁功能的 CSS 选择器本身
        self.assertIn(
            ".sse-status-indicator",
            MAIN_CSS.read_text(encoding="utf-8"),
            "CSS 必须定义 .sse-status-indicator 规则",
        )


if __name__ == "__main__":
    unittest.main()

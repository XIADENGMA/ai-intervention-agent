"""空态 Lottie 直出；倒计时不用 emoji。

``lottie.min.js`` defer 排在 ``app.js`` 前；``initHourglassAnimation`` 直接建 Lottie，
仅加载失败时用 SVG fallback。已删除的 ``countdown-label`` 行不得复活。
"""

from __future__ import annotations

import re
import unittest
from pathlib import Path

REPO_ROOT = Path(__file__).resolve().parent.parent
APP_JS = REPO_ROOT / "src" / "ai_intervention_agent" / "static" / "js" / "app.js"
TEMPLATE = REPO_ROOT / "src" / "ai_intervention_agent" / "templates" / "web_ui.html"
CSS_PATH = REPO_ROOT / "src" / "ai_intervention_agent" / "static" / "css" / "main.css"


def _function_body(source: str, name: str) -> str:
    match = re.search(rf"function\s+{name}\s*\([^)]*\)\s*\{{", source)
    assert match is not None, f"missing function {name}"
    depth = 0
    for idx in range(match.end() - 1, len(source)):
        char = source[idx]
        if char == "{":
            depth += 1
        elif char == "}":
            depth -= 1
            if depth == 0:
                return source[match.end() : idx]
    raise AssertionError(f"could not parse body for {name}")


class TestLottieRuntimeEagerlyLoaded(unittest.TestCase):
    """lottie.min.js 必须随首屏 defer 预加载，且排在 app.js 之前。"""

    def setUp(self) -> None:
        self.template = TEMPLATE.read_text(encoding="utf-8")

    def test_template_has_defer_lottie_script(self) -> None:
        self.assertIn(
            'src="/static/js/lottie.min.js?v={{ lottie_min_version }}"',
            self.template,
        )

    def test_lottie_script_precedes_app_js(self) -> None:
        lottie_idx = self.template.find(
            'src="/static/js/lottie.min.js?v={{ lottie_min_version }}"'
        )
        app_idx = self.template.find('src="/static/js/app.js?v={{ app_version }}"')
        self.assertGreater(lottie_idx, 0)
        self.assertGreater(app_idx, 0)
        self.assertLess(
            lottie_idx,
            app_idx,
            "defer 按文档顺序执行：lottie 运行时必须排在 app.js 之前，"
            "否则 initHourglassAnimation 首跑时 lottie 全局不存在",
        )

    def test_dynamic_loader_fallback_url_kept(self) -> None:
        """AIIA_LOTTIE_JS_URL 动态加载兜底（defer 标签失败时）保留。"""
        app = APP_JS.read_text(encoding="utf-8")
        self.assertIn("window.AIIA_LOTTIE_JS_URL", app)
        self.assertIn(
            'window.AIIA_LOTTIE_JS_URL = "/static/js/lottie.min.js?v={{ lottie_min_version }}";',
            self.template,
        )


class TestInitCreatesLottieDirectly(unittest.TestCase):
    """initHourglassAnimation 不得先渲染降级动画再热切换。"""

    def setUp(self) -> None:
        self.body = _function_body(
            APP_JS.read_text(encoding="utf-8"), "initHourglassAnimation"
        )

    def test_no_visibility_idle_gates(self) -> None:
        self.assertNotIn("IntersectionObserver", self.body)
        self.assertNotIn("requestIdleCallback", self.body)

    def test_fallback_only_for_load_failure(self) -> None:
        # 降级仅出现在运行时加载失败分支，不得先画 fallback 再热切换。
        occurrences = self.body.count("renderSproutFallback(container)")
        self.assertEqual(
            occurrences,
            1,
            "renderSproutFallback 应恰好出现 1 次（仅运行时加载失败）",
        )
        self.assertNotIn(
            "prefers-reduced-motion: reduce",
            self.body,
            "空态动画豁免减弱动态偏好（见 "
            "test_lottie_plays_despite_reduced_motion_r712.py），init "
            "路径不得引入偏好判断",
        )
        # 动画数据与运行时并行加载，两者就绪再创建。
        self.assertIn(
            "Promise.all([_ensureLottieLoaded(), _ensureHourglassData()])", self.body
        )
        self.assertIn(
            "_createLottieAnimation(container, token, animationText)", self.body
        )

    def test_lifecycle_handlers_kept(self) -> None:
        source = APP_JS.read_text(encoding="utf-8")
        self.assertIn('window.addEventListener("pagehide"', source)
        self.assertIn('window.addEventListener("pageshow"', source)
        self.assertIn('document.addEventListener("visibilitychange"', source)
        self.assertIn("disposeHourglassAnimationLifecycle", source)


class TestCountdownLabelIsThemedSvg(unittest.TestCase):
    """倒计时条图标：内联 SVG（currentColor），禁止 emoji。"""

    def setUp(self) -> None:
        self.template = TEMPLATE.read_text(encoding="utf-8")
        self.css = CSS_PATH.read_text(encoding="utf-8")

    def test_no_alarm_clock_emoji(self) -> None:
        self.assertNotIn("⏰", self.template)

    def test_the_retired_countdown_row_is_gone(self) -> None:
        """已删除的 countdown-label 行不得出现在模板或 CSS 中。"""
        self.assertNotIn('class="countdown-label"', self.template)
        self.assertNotIn(".countdown-label", self.css)


if __name__ == "__main__":
    unittest.main()

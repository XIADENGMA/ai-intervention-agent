"""Web Observer API 的 cleanup 不变量。

``ResizeObserver`` 在 ``feedback_textarea_height.js`` 必须可 disconnect；
全站目前不应使用 Intersection/Mutation/PerformanceObserver（若引入需配 cleanup）。

观察者在 cleanup 时必须 ``disconnect``，避免长期持有 DOM 或闭包。
"""

from __future__ import annotations

import re
import unittest
from pathlib import Path

PROJECT_ROOT = Path(__file__).resolve().parent.parent
SRC = PROJECT_ROOT / "src" / "ai_intervention_agent"
JS_DIR = SRC / "static" / "js"
FEEDBACK_HEIGHT_JS = JS_DIR / "feedback_textarea_height.js"


def _read(p: Path) -> str:
    return p.read_text(encoding="utf-8")


def _strip_js_comments(src: str) -> str:
    out = re.sub(r"/\*[\s\S]*?\*/", "", src)
    cleaned: list[str] = []
    for line in out.split("\n"):
        in_str: str | None = None
        i = 0
        n = len(line)
        cut = n
        while i < n:
            c = line[i]
            if in_str:
                if c == "\\" and i + 1 < n:
                    i += 2
                    continue
                if c == in_str:
                    in_str = None
            else:
                if c in ('"', "'", "`"):
                    in_str = c
                elif c == "/" and i + 1 < n and line[i + 1] == "/":
                    cut = i
                    break
            i += 1
        cleaned.append(line[:cut])
    return "\n".join(cleaned)


# ============================================================
# #1: ResizeObserver setupResizeObserver 必须返回 observer 引用
# ============================================================
class TestResizeObserverReturnsHandle(unittest.TestCase):
    """feedback_textarea_height.js setupResizeObserver 必须返回 { observer, mode } 便于 cleanup"""

    def setUp(self) -> None:
        self.js = _strip_js_comments(_read(FEEDBACK_HEIGHT_JS))

    def test_resize_observer_created(self) -> None:
        """必须 new ResizeObserver。"""
        self.assertRegex(
            self.js,
            r"new\s+ResizeObserver\(",
            "feedback_textarea_height.js 必须 new ResizeObserver",
        )

    def test_returns_object_with_observer_field(self) -> None:
        """setupResizeObserver 必须返回带 observer/mode 的 binding 让 caller 可控。"""
        m = re.search(
            r"new\s+ResizeObserver\([\s\S]{0,300}?binding\.observer\s*=\s*\w+"
            r"[\s\S]{0,120}?binding\.mode\s*=\s*['\"]resize_observer['\"]"
            r"[\s\S]{0,120}?return\s+binding",
            self.js,
        )
        self.assertIsNotNone(
            m,
            "setupResizeObserver 必须 return binding，且 binding 包含 observer + mode "
            "— caller 可凭 observer 引用调用 .disconnect() 做 cleanup",
        )


# ============================================================
# #2: ResizeObserver 必须 feature-detect（旧浏览器降级）
# ============================================================
class TestResizeObserverFeatureDetect(unittest.TestCase):
    """ResizeObserver 必须 feature-detect，旧浏览器走 mouseup fallback"""

    def setUp(self) -> None:
        self.js = _strip_js_comments(_read(FEEDBACK_HEIGHT_JS))

    def test_feature_detect_present(self) -> None:
        """必须 if (typeof ResizeObserver !== "undefined") 守护。"""
        m = re.search(
            r"typeof\s+ResizeObserver\s*!==?\s*['\"]undefined['\"]",
            self.js,
        )
        self.assertIsNotNone(
            m,
            "feedback_textarea_height.js 必须 typeof ResizeObserver !== 'undefined' "
            "做 feature detect — 否则旧浏览器抛 ReferenceError 中断 textarea 持久化",
        )

    def test_fallback_path_exists(self) -> None:
        """fallback 必须用 addEventListener mouseup/touchend（非 ResizeObserver 路径）。"""
        m = re.search(
            r"addEventListener\(\s*['\"]mouseup['\"]",
            self.js,
        )
        self.assertIsNotNone(
            m,
            "ResizeObserver 不支持时必须有 mouseup fallback path",
        )
        m2 = re.search(
            r"addEventListener\(\s*['\"]touchend['\"]",
            self.js,
        )
        self.assertIsNotNone(
            m2,
            "ResizeObserver 不支持时必须有 touchend fallback path (移动端 UX 必备)",
        )


# ============================================================
# #3: meta-lint: 全 source 不应出现 Intersection/Mutation/PerformanceObserver
#    (未来如引入须有 cleanup invariant)
# ============================================================
class TestNoMutationObserverYet(unittest.TestCase):
    """整 source tree 当前不应出现 Intersection/Mutation/PerformanceObserver。
    一旦引入须配 cleanup invariant。"""

    def test_no_intersection_observer_in_static_js(self) -> None:
        """扫描 static/js/ 全部 .js 文件不应有 new IntersectionObserver。"""
        violators: list[str] = []
        for js_file in JS_DIR.glob("*.js"):
            if not js_file.is_file():
                continue
            content = _strip_js_comments(_read(js_file))
            if re.search(r"new\s+IntersectionObserver\(", content):
                violators.append(js_file.name)
        self.assertEqual(
            violators,
            [],
            f"{violators} 使用了 IntersectionObserver 但未配 "
            f"disconnect / unobserve cleanup：请补测试或扩展本文件的 lifecycle 不变量",
        )

    def test_no_mutation_observer_in_static_js(self) -> None:
        """扫描 static/js/ 全部 .js 文件不应有 new MutationObserver。"""
        violators: list[str] = []
        for js_file in JS_DIR.glob("*.js"):
            if not js_file.is_file():
                continue
            content = _strip_js_comments(_read(js_file))
            if re.search(r"new\s+MutationObserver\(", content):
                violators.append(js_file.name)
        self.assertEqual(
            violators,
            [],
            f"{violators} 使用了 MutationObserver 但未配 "
            f"disconnect cleanup：请补测试或扩展本文件的 lifecycle 不变量",
        )

    def test_no_performance_observer_in_static_js(self) -> None:
        """扫描 static/js/ 不应有 new PerformanceObserver（同样未审计）。"""
        violators: list[str] = []
        for js_file in JS_DIR.glob("*.js"):
            if not js_file.is_file():
                continue
            content = _strip_js_comments(_read(js_file))
            if re.search(r"new\s+PerformanceObserver\(", content):
                violators.append(js_file.name)
        self.assertEqual(
            violators,
            [],
            f"{violators} 使用了 PerformanceObserver 但未配 "
            f"disconnect cleanup：请补测试或扩展本文件的 lifecycle 不变量",
        )


if __name__ == "__main__":
    unittest.main()

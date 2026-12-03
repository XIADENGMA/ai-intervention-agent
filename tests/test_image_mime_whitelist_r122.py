"""图片上传 MIME 白名单：VS Code 面板拒收 SVG，白名单与约定一致。

VS Code webview 的 ``SUPPORTED_IMAGE_TYPES``：``packages/vscode/webview-ui.js``。
须同时接受 ``image/jpeg`` 与 ``image/jpg``，且不含 SVG（XSS 风险）。

Web UI 的两处白名单（``image-upload.js``、``validation-utils.js``）已被 Rust 页面取代，
后端 ``file_validator.py`` 也不在了；读它们的用例随它们移除。拒收 SVG 的上传检查在 Rust
的向量里。面板这一半仍在，对它的三个用例留在这里。
"""

from __future__ import annotations

import re
import unittest
from pathlib import Path

REPO_ROOT = Path(__file__).resolve().parent.parent

# 统一白名单（按原 image-upload.js 字面顺序）
EXPECTED_MIME_WHITELIST: tuple[str, ...] = (
    "image/jpeg",
    "image/jpg",
    "image/png",
    "image/gif",
    "image/webp",
    "image/bmp",
)

# 面板白名单源文件
WEBVIEW_UI_JS = REPO_ROOT / "packages" / "vscode" / "webview-ui.js"


def _extract_mime_array(source: str, marker: str) -> list[str]:
    """从 JS 源里抓 ``marker`` 之后第一个 ``[...]`` 数组里的 MIME 字符串。

    具体来说，先定位 ``marker``（比如
    ``SUPPORTED_IMAGE_TYPES = [`` 或 ``SUPPORTED_IMAGE_TYPES = [``）的位置，
    再用最朴素的 ``[`` ... 第一个匹配 ``]`` 之间的内容做正则抽取。

    这里故意不调 JS engine 来 eval（保留纯静态、跨语言、秒级跑完）。
    若 MIME 字面量改成 ``"image/" + "jpeg"`` 拼接，本测试扫不到；
    那种写法通常会先被 ESLint / minify 拦住，本测试对此不兜底。
    """
    idx = source.find(marker)
    if idx < 0:
        raise AssertionError(f"在源里找不到锚点字符串 {marker!r}")
    bracket_start = source.find("[", idx)
    if bracket_start < 0:
        raise AssertionError(f"锚点 {marker!r} 之后找不到 '[' 起始")
    bracket_end = source.find("]", bracket_start)
    if bracket_end < 0:
        raise AssertionError(f"锚点 {marker!r} 之后的 '[' 没有匹配的 ']'")
    body = source[bracket_start + 1 : bracket_end]

    return re.findall(r"['\"]([^'\"]+)['\"]", body)


class TestMimeWhitelistOfThePanel(unittest.TestCase):
    """面板的 ``SUPPORTED_IMAGE_TYPES`` 必须与约定白名单严格相等。"""

    @classmethod
    def setUpClass(cls) -> None:
        cls.webview_ui_src = WEBVIEW_UI_JS.read_text(encoding="utf-8")

    def test_webview_ui_js_matches_expected(self) -> None:
        actual = _extract_mime_array(self.webview_ui_src, "const SUPPORTED_IMAGE_TYPES")
        self.assertEqual(
            tuple(actual),
            EXPECTED_MIME_WHITELIST,
            "packages/vscode/webview-ui.js 的 SUPPORTED_IMAGE_TYPES 不再与 "
            "本测试期望白名单一致。VS Code 与 Web UI 共享 /api/submit，"
            "MIME 白名单须一致（避免前端可选类型被服务端拒绝）。"
            f"期望: {EXPECTED_MIME_WHITELIST}, 实际: {actual}",
        )


class TestSvgRejectedByThePanel(unittest.TestCase):
    """面板白名单不得含 ``image/svg+xml``（XSS 风险）。"""

    @classmethod
    def setUpClass(cls) -> None:
        cls.webview_ui_src = WEBVIEW_UI_JS.read_text(encoding="utf-8")

    def test_webview_ui_js_has_no_svg(self) -> None:
        types = _extract_mime_array(self.webview_ui_src, "const SUPPORTED_IMAGE_TYPES")
        self.assertNotIn(
            "image/svg+xml",
            types,
            "VS Code webview-ui.js 不应允许 SVG 上传（XSS 风险）。",
        )


class TestJpgAliasPresentInThePanel(unittest.TestCase):
    """面板白名单必须同时含 ``image/jpeg`` 与 ``image/jpg``。

    why：少数浏览器/上传组件（Edge legacy / Windows 老版本 / 某些剪贴板
    路径）会把 .jpg 文件的 MIME 报作 ``image/jpg`` 而非标准
    ``image/jpeg``。白名单同时包含两者。
    """

    @classmethod
    def setUpClass(cls) -> None:
        cls.webview_ui_src = WEBVIEW_UI_JS.read_text(encoding="utf-8")

    def test_webview_ui_js_has_jpg_alias(self) -> None:
        types = _extract_mime_array(self.webview_ui_src, "const SUPPORTED_IMAGE_TYPES")
        self.assertIn("image/jpeg", types)
        self.assertIn("image/jpg", types)


if __name__ == "__main__":
    unittest.main()

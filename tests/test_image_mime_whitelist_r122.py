"""图片上传 MIME 白名单：Web UI、VS Code、后端一致；三端拒收 SVG。

前端三处 ``SUPPORTED_IMAGE_TYPES``：

1. ``src/ai_intervention_agent/static/js/image-upload.js``（Web UI 主上传逻辑）
2. ``src/ai_intervention_agent/static/js/validation-utils.js``（ValidationUtils）
3. ``packages/vscode/webview-ui.js``（VS Code webview UI）

后端 ``src/ai_intervention_agent/file_validator.py::IMAGE_MAGIC_NUMBERS``
通过魔数识别类型，不支持 SVG。前端须统一拒收 SVG（XSS 风险）；须同时接受
``image/jpeg`` 与 ``image/jpg``。不变量：三端白名单相同；无 SVG；含 jpeg/jpg；
后端 ``IMAGE_MAGIC_NUMBERS`` 无 SVG。
"""

from __future__ import annotations

import re
import unittest
from pathlib import Path

REPO_ROOT = Path(__file__).resolve().parent.parent

# 统一白名单（按 image-upload.js 字面顺序，三端须一致）
EXPECTED_MIME_WHITELIST: tuple[str, ...] = (
    "image/jpeg",
    "image/jpg",
    "image/png",
    "image/gif",
    "image/webp",
    "image/bmp",
)

# 三处前端白名单源文件
IMAGE_UPLOAD_JS = (
    REPO_ROOT / "src" / "ai_intervention_agent" / "static" / "js" / "image-upload.js"
)
VALIDATION_UTILS_JS = (
    REPO_ROOT
    / "src"
    / "ai_intervention_agent"
    / "static"
    / "js"
    / "validation-utils.js"
)
WEBVIEW_UI_JS = REPO_ROOT / "packages" / "vscode" / "webview-ui.js"

# 后端文件
FILE_VALIDATOR_PY = REPO_ROOT / "src" / "ai_intervention_agent" / "file_validator.py"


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


class TestMimeWhitelistThreeSiteParity(unittest.TestCase):
    """前端三处 ``SUPPORTED_IMAGE_TYPES`` 必须严格相等。"""

    @classmethod
    def setUpClass(cls) -> None:
        cls.image_upload_src = IMAGE_UPLOAD_JS.read_text(encoding="utf-8")
        cls.validation_utils_src = VALIDATION_UTILS_JS.read_text(encoding="utf-8")
        cls.webview_ui_src = WEBVIEW_UI_JS.read_text(encoding="utf-8")

    def test_image_upload_js_matches_expected(self) -> None:
        actual = _extract_mime_array(
            self.image_upload_src, "const SUPPORTED_IMAGE_TYPES"
        )
        self.assertEqual(
            tuple(actual),
            EXPECTED_MIME_WHITELIST,
            "src/ai_intervention_agent/static/js/image-upload.js 的 "
            "SUPPORTED_IMAGE_TYPES 不再与本测试期望白名单一致。"
            "如需调整，请同时改三处前端白名单并评估后端 file_validator.py "
            f"是否也需要支持新 MIME。期望: {EXPECTED_MIME_WHITELIST}, 实际: {actual}",
        )

    def test_validation_utils_js_matches_expected(self) -> None:
        actual = _extract_mime_array(
            self.validation_utils_src, "static SUPPORTED_IMAGE_TYPES"
        )
        self.assertEqual(
            tuple(actual),
            EXPECTED_MIME_WHITELIST,
            "src/ai_intervention_agent/static/js/validation-utils.js 的 "
            "SUPPORTED_IMAGE_TYPES 不再与本测试期望白名单一致。"
            "ValidationUtils 是 Web UI 通用工具，image-upload.js 委托它校验，"
            "两者必须严格相等。"
            f"期望: {EXPECTED_MIME_WHITELIST}, 实际: {actual}",
        )

    def test_webview_ui_js_matches_expected(self) -> None:
        actual = _extract_mime_array(self.webview_ui_src, "const SUPPORTED_IMAGE_TYPES")
        self.assertEqual(
            tuple(actual),
            EXPECTED_MIME_WHITELIST,
            "packages/vscode/webview-ui.js 的 SUPPORTED_IMAGE_TYPES 不再与 "
            "本测试期望白名单一致。VS Code 与 Web UI 后端共享 /api/submit，"
            "三端 MIME 白名单须一致（避免前端可选类型被服务端拒绝）。"
            f"期望: {EXPECTED_MIME_WHITELIST}, 实际: {actual}",
        )


class TestSvgRejectedByFrontendThreeSites(unittest.TestCase):
    """三端前端白名单都不得含 ``image/svg+xml``（XSS 风险）。"""

    @classmethod
    def setUpClass(cls) -> None:
        cls.image_upload_src = IMAGE_UPLOAD_JS.read_text(encoding="utf-8")
        cls.validation_utils_src = VALIDATION_UTILS_JS.read_text(encoding="utf-8")
        cls.webview_ui_src = WEBVIEW_UI_JS.read_text(encoding="utf-8")

    def test_image_upload_js_has_no_svg(self) -> None:
        types = _extract_mime_array(
            self.image_upload_src, "const SUPPORTED_IMAGE_TYPES"
        )
        self.assertNotIn(
            "image/svg+xml",
            types,
            "image-upload.js 不应允许 SVG 上传——SVG 是 XML 文本，可携带 "
            "<script>/onload 实现 XSS；后端 file_validator.py 也不识别 "
            "SVG，前端放行只会让用户先选 SVG 再被后端 reject。如需支持 "
            "SVG，请先实现 sanitize 层（DOMPurify 或服务端 SVG sanitizer）"
            "再单独走 R-XXX 计划。",
        )

    def test_validation_utils_js_has_no_svg(self) -> None:
        types = _extract_mime_array(
            self.validation_utils_src, "static SUPPORTED_IMAGE_TYPES"
        )
        self.assertNotIn(
            "image/svg+xml",
            types,
            "validation-utils.js (ValidationUtils.SUPPORTED_IMAGE_TYPES) "
            "不应允许 SVG 上传（XSS 风险，与 image-upload 一致）。",
        )

    def test_webview_ui_js_has_no_svg(self) -> None:
        types = _extract_mime_array(self.webview_ui_src, "const SUPPORTED_IMAGE_TYPES")
        self.assertNotIn(
            "image/svg+xml",
            types,
            "VS Code webview-ui.js 不应允许 SVG 上传（XSS 风险）。",
        )


class TestJpgAliasPresentThreeSites(unittest.TestCase):
    """三端前端白名单都必须同时含 ``image/jpeg`` 与 ``image/jpg``。

    why：少数浏览器/上传组件（Edge legacy / Windows 老版本 / 某些剪贴板
    路径）会把 .jpg 文件的 MIME 报作 ``image/jpg`` 而非标准
    ``image/jpeg``。白名单同时包含两者；后端 magic-byte
    检测仍按 ``image/jpeg`` 一种实际格式识别。
    """

    @classmethod
    def setUpClass(cls) -> None:
        cls.image_upload_src = IMAGE_UPLOAD_JS.read_text(encoding="utf-8")
        cls.validation_utils_src = VALIDATION_UTILS_JS.read_text(encoding="utf-8")
        cls.webview_ui_src = WEBVIEW_UI_JS.read_text(encoding="utf-8")

    def test_image_upload_js_has_jpg_alias(self) -> None:
        types = _extract_mime_array(
            self.image_upload_src, "const SUPPORTED_IMAGE_TYPES"
        )
        self.assertIn("image/jpeg", types)
        self.assertIn("image/jpg", types)

    def test_validation_utils_js_has_jpg_alias(self) -> None:
        types = _extract_mime_array(
            self.validation_utils_src, "static SUPPORTED_IMAGE_TYPES"
        )
        self.assertIn("image/jpeg", types)
        self.assertIn(
            "image/jpg",
            types,
            "validation-utils.js 缺少 image/jpg（少数 Edge legacy / Windows "
            "老版本剪贴板路径上报 image/jpg，会被 ValidationUtils 误判为"
            "不支持格式）。",
        )

    def test_webview_ui_js_has_jpg_alias(self) -> None:
        types = _extract_mime_array(self.webview_ui_src, "const SUPPORTED_IMAGE_TYPES")
        self.assertIn("image/jpeg", types)
        self.assertIn("image/jpg", types)


class TestBackendFileValidatorRejectsSvg(unittest.TestCase):
    """后端 ``file_validator.IMAGE_MAGIC_NUMBERS`` 不得含 SVG mime_type。

    反向锁：如果未来有人在后端加了 SVG magic-byte 支持，必须同步：

    1. 实现服务端 SVG sanitizer（剔除 ``<script>`` / ``on*=`` /
       ``xlink:href`` / 嵌入 JS 的 ``<foreignObject>`` 等）；
    2. 评估并加 CSP ``img-src`` 是否要继续允许 SVG（当前 CSP 是
       ``img-src 'self' data: blob:``，SVG 渲染走的是 ``<img>`` 还是
       直接 inline ``<svg>`` 的 DOM 注入？后者会绕过 CSP）；
    3. 同步前端三处白名单。

    本测试不直接禁止后端添加 SVG，只是要求"加 SVG 时先打破这个测试"，
    强制评审者去 review 上述三件事。
    """

    @classmethod
    def setUpClass(cls) -> None:
        cls.src = FILE_VALIDATOR_PY.read_text(encoding="utf-8")

    def test_image_magic_numbers_table_excludes_svg(self) -> None:
        # IMAGE_MAGIC_NUMBERS 表里每个 entry 的 mime_type 字段不应包含 svg
        # 我们用一个粗粒度的字符串扫描 + 正则锁，避免在未来重构成更复杂的
        # type system 时整个测试就跪了。
        # 表的开始锚点
        idx = self.src.find("IMAGE_MAGIC_NUMBERS")
        self.assertGreaterEqual(
            idx, 0, "在 file_validator.py 里找不到 IMAGE_MAGIC_NUMBERS"
        )
        # 表的结束锚点：定义后第一个顶层 ``}\n``；保守起见，扫到第一个
        # 模块级常量 / 函数定义即可
        next_def = self.src.find("\ndef ", idx)
        next_class = self.src.find("\nclass ", idx)
        end_candidates = [c for c in (next_def, next_class) if c > 0]
        end = len(self.src) if not end_candidates else min(end_candidates)
        table_body = self.src[idx:end]

        self.assertNotIn(
            '"image/svg+xml"',
            table_body,
            "后端 IMAGE_MAGIC_NUMBERS 不应支持 image/svg+xml ——"
            "SVG 安全展示需要 sanitize 层（DOMPurify 或服务端 SVG "
            "sanitizer）。如确实要加，请先实现 sanitize、评估 CSP "
            "img-src 兼容性、同步前端三处白名单，再删掉本测试。",
        )
        self.assertNotIn(
            "'image/svg+xml'",
            table_body,
            "（同上，单引号变体）",
        )


if __name__ == "__main__":
    unittest.main()

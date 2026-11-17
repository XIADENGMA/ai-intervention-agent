"""``translateDOM`` must not overwrite JS-written dynamic text.

``translateDOM`` sets ``textContent`` from ``data-i18n*`` on every pass
(language change and async locale load). Dynamic fields must drop or resync
those attributes before writing real content (description, placeholder,
custom sound status, clipboard hints). Countdown copy is script-only, not
``data-i18n`` in the template.
"""

from __future__ import annotations

import re
import unittest
from pathlib import Path

REPO_ROOT = Path(__file__).resolve().parent.parent
STATIC_JS = REPO_ROOT / "src" / "ai_intervention_agent" / "static" / "js"
APP_JS = STATIC_JS / "app.js"
MULTI_TASK_JS = STATIC_JS / "multi_task.js"
SETTINGS_JS = STATIC_JS / "settings-manager.js"
TEMPLATE = REPO_ROOT / "src" / "ai_intervention_agent" / "templates" / "web_ui.html"


def _function_body(source: str, name: str) -> str:
    match = re.search(rf"(?:async\s+)?function\s+{name}\s*\([^)]*\)\s*\{{", source)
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


class TestDescriptionRenderStripsI18nAttr(unittest.TestCase):
    """两个 prompt 渲染入口都必须在写入前摘掉 data-i18n。"""

    def test_render_markdown_content_removes_attr(self) -> None:
        body = _function_body(
            APP_JS.read_text(encoding="utf-8"), "renderMarkdownContent"
        )
        self.assertIn('element.removeAttribute("data-i18n")', body)

    def test_update_description_display_removes_attr(self) -> None:
        body = _function_body(
            MULTI_TASK_JS.read_text(encoding="utf-8"), "updateDescriptionDisplay"
        )
        self.assertIn('descriptionElement.removeAttribute("data-i18n")', body)

    def test_description_template_keeps_loading_placeholder(self) -> None:
        # 初始占位「加载中…」仍需跟随语言；data-i18n 保留在模板里，
        # 由渲染入口在写入真实内容时摘除。
        template = TEMPLATE.read_text(encoding="utf-8")
        idx = template.find('id="description"')
        self.assertGreater(idx, 0)
        snippet = template[max(0, idx - 200) : idx + 200]
        self.assertIn('data-i18n="page.loading"', snippet)


class TestFeedbackPlaceholderTwoWaySync(unittest.TestCase):
    """per-task placeholder：自定义时摘属性，回默认时恢复。"""

    def setUp(self) -> None:
        self.body = _function_body(
            MULTI_TASK_JS.read_text(encoding="utf-8"), "updateFeedbackPlaceholder"
        )

    def test_custom_placeholder_removes_attr(self) -> None:
        self.assertIn('removeAttribute("data-i18n-placeholder")', self.body)

    def test_default_placeholder_restores_attr(self) -> None:
        self.assertIn('"data-i18n-placeholder"', self.body)
        self.assertIn('"page.feedbackPlaceholder"', self.body)


class TestCustomSoundStatusAttrSync(unittest.TestCase):
    """custom-sound 状态：动态文件名摘属性，静态文案同步 key。"""

    def setUp(self) -> None:
        self.source = SETTINGS_JS.read_text(encoding="utf-8")

    def test_dynamic_filename_removes_attr(self) -> None:
        # refresh() 的 meta 分支：写 `${meta.name} (${kb} KB)` 前 remove
        idx = self.source.find("${meta.name} (${kb} KB)")
        self.assertGreater(idx, 0)
        window = self.source[max(0, idx - 400) : idx]
        self.assertIn('statusEl.removeAttribute("data-i18n")', window)

    def test_static_not_uploaded_restores_attr(self) -> None:
        self.assertIn(
            'statusEl.setAttribute("data-i18n", "settings.customSound.notUploaded")',
            self.source,
        )

    def test_error_branch_syncs_attr_to_msg_key(self) -> None:
        self.assertIn('statusEl.setAttribute("data-i18n", msgKey)', self.source)


class TestClipboardHintKeySync(unittest.TestCase):
    """剪贴板失败提示：返回 {key, text} + 写入时同步 data-i18n。"""

    def setUp(self) -> None:
        self.source = APP_JS.read_text(encoding="utf-8")

    def test_hint_helper_returns_key_and_text(self) -> None:
        body = _function_body(self.source, "getClipboardFailureHint")
        # 每个分支必须同时携带 key（供 data-i18n 同步）与 t（"字面量"）
        # 翻译（供孤儿 key 扫描器 JS_T_CALL_RE 识别）。
        self.assertIn('key: "status.clipboardHttp"', body)
        self.assertIn('t("status.clipboardHttp")', body)
        self.assertIn('key: "status.clipboardDefault"', body)
        self.assertIn('t("status.clipboardDefault")', body)

    def test_modal_syncs_hint_attr(self) -> None:
        body = _function_body(self.source, "openCodePasteModal")
        self.assertIn('hint.setAttribute("data-i18n", hintInfo.key)', body)


class TestCountdownTextHasNoI18nAttr(unittest.TestCase):
    """模板不再有 #countdown-text；倒计时文案由脚本写入标签圆环。"""

    def test_template_has_no_countdown_text(self) -> None:
        template = TEMPLATE.read_text(encoding="utf-8")
        self.assertNotIn('id="countdown-text"', template)
        self.assertNotIn('data-i18n="page.countdown"', template)


class TestSseStatusAttrFollowsState(unittest.TestCase):
    """SSE 指示灯：data-i18n-title 必须跟随当前连接状态的 key。

    模板初始 ``data-i18n-title="page.sseStatus.connected"``；断线期间发生
    语言切换时 translateDOM 会按旧属性把 title 覆盖回「已连接」，与
    真实状态矛盾。_setSseStatus 必须把属性同步到当前状态 key。
    """

    def test_set_sse_status_syncs_attr_keys(self) -> None:
        body = _function_body(
            MULTI_TASK_JS.read_text(encoding="utf-8"), "_setSseStatus"
        )
        self.assertIn('el.setAttribute("data-i18n-title", stateKey)', body)
        self.assertIn('el.setAttribute("data-i18n-aria-label", stateKey)', body)
        self.assertIn('"page.sseStatus.reconnecting"', body)
        self.assertIn('"page.sseStatus.disconnected"', body)


if __name__ == "__main__":
    unittest.main()

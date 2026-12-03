"""自定义通知音效上传契约。

``notification-manager.js`` 提供自定义音效读写；``playSound(null)`` 有自定义缓冲时播
``custom``；``web_ui.html`` 与 ``settings-manager.js`` 接 file picker / Test / Remove。
本文件锁 API、UI 接线、时长上限与错误文案。

After the cutover the Python product and the page scripts are gone. This file keeps the tests that read files that stay: the page template, the stylesheets, the locales, the guides and the VS Code panel.
"""

from __future__ import annotations

import re
import unittest
from pathlib import Path

REPO_ROOT = Path(__file__).resolve().parent.parent
HTML = REPO_ROOT / "src" / "ai_intervention_agent" / "templates" / "web_ui.html"
CSS = REPO_ROOT / "src" / "ai_intervention_agent" / "static" / "css" / "main.css"
LOC_EN = REPO_ROOT / "src" / "ai_intervention_agent" / "static" / "locales" / "en.json"
LOC_ZH_CN = (
    REPO_ROOT / "src" / "ai_intervention_agent" / "static" / "locales" / "zh-CN.json"
)


def _read(p: Path) -> str:
    assert p.is_file(), f"缺失文件 {p}"
    return p.read_text(encoding="utf-8")


# ---------------------------------------------------------------------------
# 5. HTML 包含上传 / 测试 / 清除 三个 control + i18n attribute
# ---------------------------------------------------------------------------


class TestHtmlControls(unittest.TestCase):
    @classmethod
    def setUpClass(cls) -> None:
        cls.src = _read(HTML)

    def test_file_input_present(self) -> None:
        self.assertRegex(
            self.src,
            r'id="custom-sound-input"',
            "必须有 file picker input#custom-sound-input",
        )
        self.assertIn(
            'accept="audio/*"',
            self.src,
            "file picker 必须限定 accept=audio/* 引导用户选音频文件",
        )

    def test_three_buttons_present(self) -> None:
        for ctrl_id in (
            "custom-sound-test",
            "custom-sound-clear",
            "custom-sound-status",
        ):
            self.assertIn(
                f'id="{ctrl_id}"',
                self.src,
                f"必须有 #{ctrl_id}",
            )

    def test_i18n_data_attributes_present(self) -> None:
        # 这是 i18n.js 自动翻译的钩子；缺一个就让某个按钮永远显示英文 fallback
        for key in (
            "settings.customSound.label",
            "settings.customSound.upload",
            "settings.customSound.test",
            "settings.customSound.clear",
            "settings.customSound.notUploaded",
        ):
            self.assertIn(
                f'data-i18n="{key}"',
                self.src,
                f'HTML 必须含 data-i18n="{key}" 才能 runtime 翻译',
            )


# ---------------------------------------------------------------------------
# 7. CSS + i18n locale parity
# ---------------------------------------------------------------------------


class TestCssAndLocales(unittest.TestCase):
    def test_css_has_custom_sound_classes(self) -> None:
        css = _read(CSS)
        for cls in (
            ".custom-sound-row",
            ".custom-sound-status",
            ".custom-sound-input",
            ".upload-btn-label",
            ".custom-sound-btn",
            ".custom-sound-btn-danger",
        ):
            self.assertIn(
                cls,
                css,
                f"CSS 必须含选择器 {cls}",
            )

    def test_css_respects_reduced_motion(self) -> None:
        css = _read(CSS)
        # 按钮过渡必须在 prefers-reduced-motion 时被关掉，保 a11y
        m = re.search(
            r"prefers-reduced-motion[\s\S]*?\.custom-sound-btn\s*\{[\s\S]*?transition:\s*none",
            css,
        )
        if not m:
            # 允许更宽松写法：检查 ``.upload-btn-label,\n  .custom-sound-btn`` 联合规则
            self.assertRegex(
                css,
                r"prefers-reduced-motion[\s\S]*?\.(upload-btn-label|custom-sound-btn)[\s\S]*?transition:\s*none",
                "CSS 必须在 prefers-reduced-motion 时关掉按钮 transition",
            )

    def test_en_locale_has_all_keys(self) -> None:
        en = _read(LOC_EN)
        for key in (
            '"label"',
            '"upload"',
            '"uploadTitle"',
            '"test"',
            '"clear"',
            '"uploaded"',
            '"notUploaded"',
        ):
            self.assertIn(key, en, f"en.json 内 settings.customSound 必须含 {key}")
        for err in (
            '"invalidMime"',
            '"tooLarge"',
            '"storageFailed"',
            '"decodeFailed"',
            # 超长音频的用户可见错误
            '"durationTooLong"',
        ):
            self.assertIn(err, en, f"en.json::settings.customSound.errors 必须含 {err}")

    def test_zh_cn_locale_has_all_keys(self) -> None:
        zh = _read(LOC_ZH_CN)
        # 必含 customSound 字串本体 + 至少 3 个 error code
        self.assertIn('"customSound"', zh)
        self.assertIn('"invalidMime"', zh)
        self.assertIn('"tooLarge"', zh)
        self.assertIn('"decodeFailed"', zh)
        # 超长音频的用户可见错误
        self.assertIn('"durationTooLong"', zh)


if __name__ == "__main__":
    unittest.main()

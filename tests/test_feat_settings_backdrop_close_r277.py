"""``#settings-panel`` 点 backdrop 关闭，与 image-modal、code-paste-panel 一致。

``settings-manager.js::init()`` 在 ``settings-panel`` 上绑 click：``e.target ===
settingsPanel`` 守卫、``dataset.aiiaBackdropWired`` 防重复绑定、调用
``hideSettings()``。settings 自动保存，点 backdrop 直接关合理。
"""

from __future__ import annotations

import unittest
from pathlib import Path

REPO_ROOT = Path(__file__).resolve().parent.parent
SETTINGS_JS = (
    REPO_ROOT
    / "src"
    / "ai_intervention_agent"
    / "static"
    / "js"
    / "settings-manager.js"
)


class TestSettingsBackdropClickHandler(unittest.TestCase):
    src = SETTINGS_JS.read_text(encoding="utf-8")

    def test_addeventlistener_click_on_settings_panel(self) -> None:
        """settings-manager 必须给 settings-panel 绑 click handler。"""
        self.assertRegex(
            self.src,
            r'settingsPanel\.addEventListener\(\s*"click"',
            "settings-panel 必须有 addEventListener('click', ...) "
            "用于 backdrop click 关闭，与 image-modal/code-paste-panel 对齐",
        )

    def test_uses_target_equality_guard(self) -> None:
        """必须 ``e.target === settingsPanel`` 守卫，避免内层 click 误触关闭。"""
        self.assertRegex(
            self.src,
            r"e\.target\s*===\s*settingsPanel",
            "backdrop click handler 必须有 ``e.target === settingsPanel`` "
            "守卫，否则点 settings-content 内部任何元素都会触发关闭",
        )

    def test_delegates_to_hide_settings(self) -> None:
        """backdrop click 必须 delegate 到 ``this.hideSettings()``，不能裸 classList swap。"""
        self.assertRegex(
            self.src,
            r"e\.target\s*===\s*settingsPanel[\s\S]{0,200}this\.hideSettings\(\)",
            "backdrop click 必须 delegate 到 ``this.hideSettings()``，"
            "不能裸 classList.remove",
        )

    def test_uses_dataset_guard(self) -> None:
        """必须含 ``dataset.aiiaBackdropWired`` 防重复绑定。"""
        self.assertRegex(
            self.src,
            r"dataset\.aiiaBackdropWired",
            "必须使用 ``dataset.aiiaBackdropWired`` guard 防止重复绑定，"
            "与 ``aiiaWired`` 及 ``aiiaInited`` 同模式",
        )


class TestModalCloseDelegationConsistency(unittest.TestCase):
    """三个 dialog 的 backdrop click 均委托 canonical close 函数。"""

    def setUp(self) -> None:
        self.settings_src = SETTINGS_JS.read_text(encoding="utf-8")
        self.image_src = (
            REPO_ROOT
            / "src"
            / "ai_intervention_agent"
            / "static"
            / "js"
            / "image-upload.js"
        ).read_text(encoding="utf-8")
        self.app_src = (
            REPO_ROOT / "src" / "ai_intervention_agent" / "static" / "js" / "app.js"
        ).read_text(encoding="utf-8")

    def test_image_modal_backdrop_delegates_to_close(self) -> None:
        """image-modal backdrop → ``closeImageModal()``"""
        self.assertRegex(
            self.image_src,
            r"e\.target\s*===\s*modal[\s\S]{0,200}closeImageModal\(\)",
            "sanity: image-modal backdrop 必须 delegate 到 closeImageModal()",
        )

    def test_code_paste_panel_backdrop_delegates_to_close(self) -> None:
        """code-paste-panel backdrop → ``closeCodePasteModal()``"""
        self.assertRegex(
            self.app_src,
            r"e\.target\s*===\s*codePastePanel[\s\S]{0,200}closeCodePasteModal\(\)",
            "sanity: code-paste-panel backdrop 必须 delegate 到 closeCodePasteModal()",
        )

    def test_settings_panel_backdrop_delegates_to_close(self) -> None:
        """settings-panel backdrop → ``hideSettings()``"""
        self.assertRegex(
            self.settings_src,
            r"e\.target\s*===\s*settingsPanel[\s\S]{0,200}this\.hideSettings\(\)",
            "settings-panel backdrop 必须 delegate 到 this.hideSettings()",
        )


if __name__ == "__main__":
    unittest.main()

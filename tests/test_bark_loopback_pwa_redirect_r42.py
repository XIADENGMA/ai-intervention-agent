"""Bark 打开 PWA 时抑制 loopback URL 并推荐 LAN 地址。

手机无法打开通知里的 loopback ``base_url``：地址会指回手机自己。跨设备场景下
``resolve_external_base_url(for_external_use=True)`` 过滤 loopback；Bark 与
设置面板有相关兜底与诊断 API。本文件覆盖 helper、提供方、路由与前端字面量。

After the cutover the Python product and the page scripts are gone. This file keeps the tests that read files that stay: the page template, the stylesheets, the locales, the guides and the VS Code panel.
"""

from __future__ import annotations

import json
import unittest
from pathlib import Path

REPO_ROOT = Path(__file__).resolve().parent.parent


# ---------------------------------------------------------------------------
# Section 7: 前端字面量契约（PWA + VS Code webview）
# ---------------------------------------------------------------------------


class TestFrontendDiagnosticsLiteralContract(unittest.TestCase):
    """前端字面量级别锁定 ID + API URL + i18n key，避免重构静默丢失。"""

    def test_pwa_template_has_status_block(self) -> None:
        source = (
            REPO_ROOT / "src" / "ai_intervention_agent" / "templates" / "web_ui.html"
        ).read_text(encoding="utf-8")
        self.assertIn('id="bark-base-url-status-item"', source)
        self.assertIn('id="bark-base-url-status-message"', source)
        self.assertIn('id="bark-base-url-copy-btn"', source)
        self.assertIn('id="bark-base-url-recheck-btn"', source)
        self.assertIn(
            "settings.baseUrlStatusTitle",
            source,
            "模板必须暴露 i18n key 供 retranslate 使用",
        )

    def test_vscode_webview_settings_ui_calls_status_endpoint(self) -> None:
        source = (
            REPO_ROOT / "packages" / "vscode" / "webview-settings-ui.js"
        ).read_text(encoding="utf-8")
        self.assertIn("/api/system/network-base-url-status", source)
        self.assertIn("initBarkBaseUrlStatus", source)
        self.assertIn("settingsBarkBaseUrlStatus", source)
        self.assertIn("settingsBarkBaseUrlCopyBtn", source)
        self.assertIn("settingsBarkBaseUrlRecheckBtn", source)
        self.assertIn("settings.bark.baseUrlStatusLoopback", source)
        self.assertIn("settings.bark.baseUrlSuggestLan", source)
        self.assertIn("settings.bark.baseUrlCopied", source)

    def test_vscode_webview_html_has_status_block(self) -> None:
        source = (REPO_ROOT / "packages" / "vscode" / "webview.ts").read_text(
            encoding="utf-8"
        )
        self.assertIn('id="settingsBarkBaseUrlStatus"', source)
        self.assertIn('id="settingsBarkBaseUrlMessage"', source)
        self.assertIn('id="settingsBarkBaseUrlCopyBtn"', source)
        self.assertIn('id="settingsBarkBaseUrlRecheckBtn"', source)

    def test_locale_keys_present_in_zh_cn_and_en(self) -> None:
        # PWA locales：static/locales/{en,zh-CN}.json
        for lang in ("en", "zh-CN"):
            data = json.loads(
                (
                    REPO_ROOT
                    / "src"
                    / "ai_intervention_agent"
                    / "static"
                    / "locales"
                    / f"{lang}.json"
                ).read_text(encoding="utf-8")
            )
            settings_section = data.get("settings", {})
            for key in (
                "baseUrlStatusTitle",
                "baseUrlStatusOk",
                "baseUrlStatusLoopback",
                "baseUrlStatusUnreachable",
                "baseUrlSuggestLan",
                "baseUrlSuggestNoLan",
                "baseUrlCopyLan",
                "baseUrlCopied",
                "baseUrlRecheck",
            ):
                self.assertIn(
                    key,
                    settings_section,
                    f"PWA {lang}.json settings.{key} 缺失",
                )

        # VS Code locales：packages/vscode/locales/{en,zh-CN}.json
        for lang in ("en", "zh-CN"):
            data = json.loads(
                (
                    REPO_ROOT / "packages" / "vscode" / "locales" / f"{lang}.json"
                ).read_text(encoding="utf-8")
            )
            bark_section = data.get("settings", {}).get("bark", {})
            for key in (
                "baseUrlStatusTitle",
                "baseUrlStatusOk",
                "baseUrlStatusLoopback",
                "baseUrlStatusUnreachable",
                "baseUrlSuggestLan",
                "baseUrlSuggestNoLan",
                "baseUrlCopyLan",
                "baseUrlCopied",
                "baseUrlRecheck",
            ):
                self.assertIn(
                    key,
                    bark_section,
                    f"VS Code {lang}.json settings.bark.{key} 缺失",
                )


# ---------------------------------------------------------------------------
# Section 11: i18n 占位符回归
# ---------------------------------------------------------------------------


class TestI18nKeysMatchTemplatePlaceholders(unittest.TestCase):
    """``{url}`` 占位符必须在所有 PWA / VS Code locale 的对应文案里都出现。"""

    def test_pwa_locale_url_placeholder(self) -> None:
        for lang in ("en", "zh-CN"):
            data = json.loads(
                (
                    REPO_ROOT
                    / "src"
                    / "ai_intervention_agent"
                    / "static"
                    / "locales"
                    / f"{lang}.json"
                ).read_text(encoding="utf-8")
            )
            for key in ("baseUrlStatusOk", "baseUrlStatusLoopback"):
                value = data["settings"][key]
                self.assertIn(
                    "{url}",
                    value,
                    f"static/locales/{lang}.json settings.{key} 缺少 {{url}} 占位符",
                )

    def test_vscode_locale_url_placeholder(self) -> None:
        for lang in ("en", "zh-CN"):
            data = json.loads(
                (
                    REPO_ROOT / "packages" / "vscode" / "locales" / f"{lang}.json"
                ).read_text(encoding="utf-8")
            )
            bark = data["settings"]["bark"]
            for key in ("baseUrlStatusOk", "baseUrlStatusLoopback"):
                value = bark[key]
                self.assertIn(
                    "{url}",
                    value,
                    f"packages/vscode/locales/{lang}.json settings.bark.{key} 缺少 {{url}} 占位符",
                )


# ---------------------------------------------------------------------------
# Section 12: i18n key naming alignment
# ---------------------------------------------------------------------------


class TestVSCodeUiUsesScopedI18nKeys(unittest.TestCase):
    """VS Code webview 的 i18n key 必须使用 ``settings.bark.`` 命名空间。"""

    def test_vscode_settings_ui_keys_align_with_locales(self) -> None:
        ui = (REPO_ROOT / "packages" / "vscode" / "webview-settings-ui.js").read_text(
            encoding="utf-8"
        )
        # 不可漏掉这些 i18n key
        for key in (
            "settings.bark.baseUrlStatusOk",
            "settings.bark.baseUrlStatusLoopback",
            "settings.bark.baseUrlStatusUnreachable",
            "settings.bark.baseUrlSuggestLan",
            "settings.bark.baseUrlSuggestNoLan",
            "settings.bark.baseUrlCopied",
        ):
            self.assertIn(key, ui)
        # 防御误用 PWA 的不带 bark.* 子命名空间的 key
        self.assertNotRegex(
            ui,
            r"['\"]settings\.baseUrl(Status|Suggest|Copy|Recheck)",
            "VS Code webview 不应直接复用 PWA 的 settings.baseUrl* key",
        )


if __name__ == "__main__":
    unittest.main()

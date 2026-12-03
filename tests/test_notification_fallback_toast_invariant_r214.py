"""通知降级时，content page 上必须能看到 toast。

``showFallbackNotification`` 应用 ``warning`` 调 ``showStatus``（不是 ``info``，否则在
content page 被过滤）。``app.js`` 须让 ``warning`` 走 toast，并为各 ``reason`` 映射
``status.notifFallback*`` i18n key。静态读源码/JSON，无 JS test runner。

The Rust cutover removed the Python code that this file tested. Only the locale parity of the fallback texts stays. The record is docs/rust-rewrite/cutover/tests-done-b.tsv.
"""

from __future__ import annotations

import json
import unittest
from pathlib import Path

REPO_ROOT = Path(__file__).resolve().parent.parent
LOCALE_EN = (
    REPO_ROOT / "src" / "ai_intervention_agent" / "static" / "locales" / "en.json"
)
LOCALE_ZH = (
    REPO_ROOT / "src" / "ai_intervention_agent" / "static" / "locales" / "zh-CN.json"
)


LOCALE_I18N_KEYS = (
    "notifFallbackPermDenied",
    "notifFallbackPermDefault",
    "notifFallbackPermDisabled",
    "notifFallbackUnsupported",
    "notifFallbackInsecure",
)


class TestNotificationFallbackI18nLocaleParity(unittest.TestCase):
    """守 en.json + zh-CN.json 的 5 个 notifFallback* key 双语 lockstep。"""

    def setUp(self) -> None:
        with LOCALE_EN.open(encoding="utf-8") as f:
            self.en = json.load(f)
        with LOCALE_ZH.open(encoding="utf-8") as f:
            self.zh = json.load(f)

    def test_all_keys_present_in_both_locales(self) -> None:
        """5 个 key 必须同时存在于 en.json + zh-CN.json 的 status.* 段。"""
        en_status = self.en.get("status", {})
        zh_status = self.zh.get("status", {})
        for i18n_key in LOCALE_I18N_KEYS:
            with self.subTest(i18n_key=i18n_key):
                self.assertIn(
                    i18n_key,
                    en_status,
                    f"en.json status.{i18n_key} missing, "
                    "会让 notification-manager.js 的 t() 返回原 key 字符串，fallback toast 显示丑陋。",
                )
                self.assertIn(
                    i18n_key,
                    zh_status,
                    f"zh-CN.json status.{i18n_key} missing, "
                    "会让中文用户的 fallback toast fall back 到英文 key。",
                )

    def test_en_values_have_actionable_words(self) -> None:
        """英文 value 必须包含 actionable 词汇之一 (enable / browser / settings / fallback / hint)。"""
        en_status = self.en.get("status", {})
        actionable_words = (
            "enable",
            "browser",
            "settings",
            "fallback",
            "hint",
            "permission",
        )
        for i18n_key in LOCALE_I18N_KEYS:
            with self.subTest(i18n_key=i18n_key):
                value = en_status.get(i18n_key, "")
                self.assertTrue(value, f"en.json status.{i18n_key} 不能为空")
                lower = value.lower()
                matched = [w for w in actionable_words if w in lower]
                self.assertTrue(
                    matched,
                    f"en.json status.{i18n_key} = {value!r} 应包含至少一个 actionable "
                    f"词汇 {actionable_words!r}, 让用户知道如何修复 (单纯 'permission "
                    "denied' 不 actionable)。",
                )

    def test_zh_values_have_actionable_words(self) -> None:
        """中文 value 必须包含 actionable 词汇之一（通知 / 降级 / 浏览器 / 设置 / 提示）。"""
        zh_status = self.zh.get("status", {})
        actionable_words = ("通知", "降级", "浏览器", "设置", "提示", "权限")
        for i18n_key in LOCALE_I18N_KEYS:
            with self.subTest(i18n_key=i18n_key):
                value = zh_status.get(i18n_key, "")
                self.assertTrue(value, f"zh-CN.json status.{i18n_key} 不能为空")
                matched = [w for w in actionable_words if w in value]
                self.assertTrue(
                    matched,
                    f"zh-CN.json status.{i18n_key} = {value!r} 应包含至少一个 actionable "
                    f"中文词汇 {actionable_words!r}, 让中文用户知道如何修复。",
                )

    def test_en_zh_lengths_in_reasonable_range(self) -> None:
        """en/zh 长度比例守：中文一般是英文 0.4x ~ 1.5x 长度（字符数），防止误删/截断。"""
        en_status = self.en.get("status", {})
        zh_status = self.zh.get("status", {})
        for i18n_key in LOCALE_I18N_KEYS:
            with self.subTest(i18n_key=i18n_key):
                en_len = len(en_status.get(i18n_key, ""))
                zh_len = len(zh_status.get(i18n_key, ""))
                self.assertGreater(
                    en_len, 30, f"en.json status.{i18n_key} 应至少 30 字符表达完整意思"
                )
                self.assertGreater(
                    zh_len,
                    15,
                    f"zh-CN.json status.{i18n_key} 应至少 15 字符表达完整意思",
                )
                ratio = zh_len / en_len if en_len else 0
                self.assertTrue(
                    0.3 <= ratio <= 2.0,
                    f"status.{i18n_key} 中英长度比 {ratio:.2f} 异常 "
                    f"(en={en_len}, zh={zh_len}), 可能其中一个被截断或翻译错位",
                )


if __name__ == "__main__":
    unittest.main()

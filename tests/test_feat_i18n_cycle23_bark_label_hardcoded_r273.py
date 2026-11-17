"""Bark URL 与 Device Key 设置项必须 ``data-i18n``，四语言文件有对应 key。

``web_ui.html`` 中这两个 ``setting-title`` 曾硬编码英文；现已接
``settings.barkUrl`` / ``settings.barkDeviceKey``。另要求所有
``setting-title`` 带 ``data-i18n``，防止新设置项漏翻。
"""

from __future__ import annotations

import json
import re
import unittest
from pathlib import Path

REPO_ROOT = Path(__file__).resolve().parent.parent
WEB_UI_HTML = REPO_ROOT / "src" / "ai_intervention_agent" / "templates" / "web_ui.html"
LOCALES_DIR = REPO_ROOT / "src" / "ai_intervention_agent" / "static" / "locales"
PSEUDO_LOCALE = LOCALES_DIR / "_pseudo" / "pseudo.json"

NEW_KEYS = ["barkUrl", "barkDeviceKey"]
EXPECTED_LOCALES = ["en", "zh-CN", "zh-TW"]


def _load_locale(locale_name: str) -> dict:
    path = LOCALES_DIR / f"{locale_name}.json"
    return json.loads(path.read_text(encoding="utf-8"))


def _load_pseudo_locale() -> dict:
    return json.loads(PSEUDO_LOCALE.read_text(encoding="utf-8"))


class TestNewKeysExistInAllLocales(unittest.TestCase):
    def test_en_locale_has_new_keys(self) -> None:
        en = _load_locale("en")
        settings = en.get("settings", {})
        for key in NEW_KEYS:
            self.assertIn(
                key,
                settings,
                f"en.json settings.{key} 缺失。新增 setting label 必须"
                "对所有 locale 加翻译。",
            )

    def test_zh_cn_locale_has_new_keys(self) -> None:
        zh = _load_locale("zh-CN")
        settings = zh.get("settings", {})
        for key in NEW_KEYS:
            self.assertIn(
                key,
                settings,
                f"zh-CN.json settings.{key} 缺失。中文用户会看到英文 fallback。",
            )

    def test_zh_tw_locale_has_new_keys(self) -> None:
        zh_tw = _load_locale("zh-TW")
        settings = zh_tw.get("settings", {})
        for key in NEW_KEYS:
            self.assertIn(
                key,
                settings,
                f"zh-TW.json settings.{key} 缺失。繁中用户会看到英文 fallback。",
            )

    def test_pseudo_locale_has_new_keys(self) -> None:
        pseudo = _load_pseudo_locale()
        settings = pseudo.get("settings", {})
        for key in NEW_KEYS:
            self.assertIn(
                key,
                settings,
                f"pseudo.json settings.{key} 缺失。pseudo locale 用于"
                "i18n 视觉测试 — 所有 key 都必须有 pseudo 翻译。",
            )


class TestWebUiHtmlReferencesNewKeys(unittest.TestCase):
    def test_html_has_data_i18n_for_bark_url(self) -> None:
        text = WEB_UI_HTML.read_text(encoding="utf-8")
        self.assertIn(
            'data-i18n="settings.barkUrl"',
            text,
            "web_ui.html 必须给 Bark URL label 加 "
            '``data-i18n="settings.barkUrl"``，否则中文用户看到英文。',
        )

    def test_html_has_data_i18n_for_bark_device_key(self) -> None:
        text = WEB_UI_HTML.read_text(encoding="utf-8")
        self.assertIn(
            'data-i18n="settings.barkDeviceKey"',
            text,
            "web_ui.html 必须给 Device Key label 加 "
            '``data-i18n="settings.barkDeviceKey"``，否则中文用户看到英文。',
        )


class TestAllSettingTitlesHaveDataI18nMetaLint(unittest.TestCase):
    """``setting-title`` 必须带 ``data-i18n``。"""

    def test_all_setting_title_spans_have_data_i18n(self) -> None:
        text = WEB_UI_HTML.read_text(encoding="utf-8")
        # 匹配 <span class="setting-title" ...> 开头标签（不挑次序）
        pattern = re.compile(
            r'<span\b(?P<attrs>[^>]*?\bclass="[^"]*\bsetting-title\b[^"]*"[^>]*)>',
            re.IGNORECASE,
        )
        offenders: list[str] = []
        for match in pattern.finditer(text):
            attrs = match.group("attrs")
            if "data-i18n" not in attrs:
                snippet = text[
                    max(0, match.start() - 60) : min(len(text), match.end() + 60)
                ]
                offenders.append(snippet.replace("\n", " "))
        self.assertEqual(
            len(offenders),
            0,
            'meta-lint: 所有 `<span class="setting-title">` 必须带 '
            "``data-i18n`` 属性，否则中文用户看到英文 label。发现以下硬编码 "
            "label:\n  - " + "\n  - ".join(offenders),
        )


class TestNewKeysAreNonEmpty(unittest.TestCase):
    def test_en_translations_are_non_empty(self) -> None:
        en = _load_locale("en")
        for key in NEW_KEYS:
            val = en.get("settings", {}).get(key, "")
            self.assertGreater(
                len(val.strip()),
                0,
                f"en.json settings.{key} 不能是空字符串。",
            )

    def test_zh_cn_translations_are_non_empty(self) -> None:
        zh = _load_locale("zh-CN")
        for key in NEW_KEYS:
            val = zh.get("settings", {}).get(key, "")
            self.assertGreater(
                len(val.strip()),
                0,
                f"zh-CN.json settings.{key} 不能是空字符串。",
            )


if __name__ == "__main__":
    unittest.main()

"""``resetFeedbackConfig`` 须与 ``resetSettings`` 一样先 ``window.confirm``。

服务端反馈配置重置写 ``config.toml`` 并 SSE 广播，破坏性高于本地设置重置。

锁住：confirm 在 fetch 前、取消时 return、四个 locale 有 confirm/cancel 文案；
``async reset*()`` 须引用 ``settings.reset*Confirm`` i18n key。

After the cutover the page script is gone. This file keeps the tests of the locale keys, which stay.
"""

from __future__ import annotations

import json
import unittest
from pathlib import Path

REPO_ROOT = Path(__file__).resolve().parent.parent
LOCALES_DIR = REPO_ROOT / "src" / "ai_intervention_agent" / "static" / "locales"

NEW_KEYS = ["resetFeedbackConfirm", "resetFeedbackCancelled"]


def _load_locale(locale_name: str) -> dict:
    path = LOCALES_DIR / f"{locale_name}.json"
    return json.loads(path.read_text(encoding="utf-8"))


def _load_pseudo_locale() -> dict:
    return json.loads(
        (LOCALES_DIR / "_pseudo" / "pseudo.json").read_text(encoding="utf-8")
    )


class TestNewKeysExistInAllLocales(unittest.TestCase):
    def test_en_locale_has_new_keys(self) -> None:
        en = _load_locale("en")
        settings = en.get("settings", {})
        for key in NEW_KEYS:
            self.assertIn(
                key,
                settings,
                f"en.json settings.{key} 缺失",
            )

    def test_zh_cn_locale_has_new_keys(self) -> None:
        zh = _load_locale("zh-CN")
        settings = zh.get("settings", {})
        for key in NEW_KEYS:
            self.assertIn(
                key,
                settings,
                f"zh-CN.json settings.{key} 缺失",
            )

    def test_zh_tw_locale_has_new_keys(self) -> None:
        zh_tw = _load_locale("zh-TW")
        settings = zh_tw.get("settings", {})
        for key in NEW_KEYS:
            self.assertIn(
                key,
                settings,
                f"zh-TW.json settings.{key} 缺失",
            )

    def test_pseudo_locale_has_new_keys(self) -> None:
        pseudo = _load_pseudo_locale()
        settings = pseudo.get("settings", {})
        for key in NEW_KEYS:
            self.assertIn(
                key,
                settings,
                f"pseudo.json settings.{key} 缺失",
            )


class TestNewKeyTranslationsNonEmpty(unittest.TestCase):
    def test_en_translations_non_empty(self) -> None:
        en = _load_locale("en")
        for key in NEW_KEYS:
            val = en.get("settings", {}).get(key, "")
            self.assertGreater(
                len(val.strip()),
                0,
                f"en.json settings.{key} 不能空",
            )

    def test_zh_cn_translations_non_empty(self) -> None:
        zh = _load_locale("zh-CN")
        for key in NEW_KEYS:
            val = zh.get("settings", {}).get(key, "")
            self.assertGreater(
                len(val.strip()),
                0,
                f"zh-CN.json settings.{key} 不能空",
            )


if __name__ == "__main__":
    unittest.main()

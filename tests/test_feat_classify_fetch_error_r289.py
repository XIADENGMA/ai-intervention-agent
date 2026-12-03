"""``_classifyFetchError`` 与四套新 i18n 键。

原先各 catch 一律显示「网络错误」，超时、离线、HTML 响应、UI 渲染失败无法区分。
``app.js`` 按 ``error.name`` / ``error.message`` 映射到：

| error.name      | message 特征           | i18n key                      |
|-----------------|------------------------|-------------------------------|
| ``AbortError``  | —                      | ``status.requestTimeout``     |
| ``TypeError``   | ``"Failed to fetch"``  | ``status.networkOffline``     |
| ``SyntaxError`` | —                      | ``status.serverResponseInvalid`` |
| ``TypeError``   | 其他                   | ``status.uiRenderingError``   |
| 其他            | —                      | ``status.networkError``       |

``submitFeedback()`` catch 须用此 helper；四套键在四份 locale 中非空且语言正确。

After the cutover the Python product and the page scripts are gone. This file keeps the tests that read files that stay: the page template, the stylesheets, the locales, the guides and the VS Code panel.
"""

from __future__ import annotations

import json
import unittest
from pathlib import Path

REPO_ROOT = Path(__file__).resolve().parent.parent
LOCALES_DIR = REPO_ROOT / "src" / "ai_intervention_agent" / "static" / "locales"

NEW_I18N_KEYS = [
    "requestTimeout",
    "networkOffline",
    "serverResponseInvalid",
    "uiRenderingError",
]


class TestNewI18nKeysPresent(unittest.TestCase):
    """4 个新 i18n keys 必须在 4 个 locale 文件中存在且非空。"""

    LOCALE_FILES = ["en.json", "zh-CN.json", "zh-TW.json", "_pseudo/pseudo.json"]

    def _load(self, name: str) -> dict:
        return json.loads((LOCALES_DIR / name).read_text(encoding="utf-8"))

    def test_all_4_keys_present_in_all_locales(self) -> None:
        for locale in self.LOCALE_FILES:
            data = self._load(locale)
            status = data.get("status", {})
            self.assertIsInstance(
                status,
                dict,
                f"{locale} must have a `status` section",
            )
            for key in NEW_I18N_KEYS:
                value = status.get(key)
                self.assertIsInstance(
                    value,
                    str,
                    f"{locale} must have `status.{key}` (str), got {type(value).__name__}",
                )
                assert isinstance(value, str)
                self.assertTrue(
                    value.strip(),
                    f"{locale} `status.{key}` must not be empty",
                )

    def test_zh_keys_actually_chinese(self) -> None:
        """zh-CN 的 4 个新 key 必须真是中文（防复制粘贴 en 文案）。"""
        zh = self._load("zh-CN.json")
        status = zh.get("status", {})
        assert isinstance(status, dict)
        for key in NEW_I18N_KEYS:
            value = status[key]
            cjk_chars = [c for c in value if "\u4e00" <= c <= "\u9fff"]
            self.assertGreaterEqual(
                len(cjk_chars),
                3,
                f"zh-CN status.{key} 应至少包含 3 个 CJK 字符；当前: {value!r}",
            )

    def test_en_keys_not_identical_to_zh(self) -> None:
        """en 和 zh-CN 文案必须不同（防直接复制）。"""
        en = self._load("en.json").get("status", {})
        zh = self._load("zh-CN.json").get("status", {})
        for key in NEW_I18N_KEYS:
            self.assertNotEqual(
                en.get(key),
                zh.get(key),
                f"status.{key} en 和 zh-CN 文案不应相同（应已翻译）",
            )

    def test_pseudo_keys_have_bang_markers(self) -> None:
        """_pseudo/pseudo.json 4 个新 key 必须带 ``[!! ... !!]`` 标记。"""
        pseudo = self._load("_pseudo/pseudo.json").get("status", {})
        for key in NEW_I18N_KEYS:
            value = pseudo.get(key, "")
            self.assertTrue(
                value.startswith("[!! ") and value.endswith(" !!]"),
                f"_pseudo status.{key} 必须被 ``[!! ... !!]`` 包裹"
                f"（pseudo-locale 标记格式）；当前：{value!r}",
            )


class TestExistingNetworkErrorPreserved(unittest.TestCase):
    """``status.networkError`` 仍然必须存在（fallback 路径仍用它）。"""

    def test_network_error_key_preserved(self) -> None:
        for locale in ["en.json", "zh-CN.json", "zh-TW.json"]:
            data = json.loads((LOCALES_DIR / locale).read_text(encoding="utf-8"))
            self.assertIn(
                "networkError",
                data.get("status", {}),
                f"{locale} status.networkError 必须保留",
            )


if __name__ == "__main__":
    unittest.main()

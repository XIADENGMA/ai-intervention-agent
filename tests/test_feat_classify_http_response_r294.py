"""``_classifyHttpResponse`` 按 HTTP status 选 i18n key；401/403 与 5xx 须有专用文案。

``fetch`` 对 4xx/5xx 不抛错，原先 ``submitFeedback`` 一律显示 backend message。
401/403 → ``status.unauthorized``；5xx → ``status.serviceUnavailable``；
其余 → null，走 ``result.message`` fallback。

须同步 locale 与豁免清单；``_classifyFetchError`` helper 仍须存在。

After the cutover the Python product and the page scripts are gone. This file keeps the tests that read files that stay: the page template, the stylesheets, the locales, the guides and the VS Code panel.
"""

from __future__ import annotations

import json
import re
import unittest
from pathlib import Path

REPO_ROOT = Path(__file__).resolve().parent.parent
LOCALES_DIR = REPO_ROOT / "src" / "ai_intervention_agent" / "static" / "locales"


def _load_json(p: Path) -> dict:
    return json.loads(p.read_text(encoding="utf-8"))


class TestNew2I18nKeysPresent(unittest.TestCase):
    """2 个新 i18n keys 必须在 4 个 locale 文件都存在且非空。"""

    NEW_KEYS = ("unauthorized", "serviceUnavailable")
    LOCALE_FILES = (
        "en.json",
        "zh-CN.json",
        "zh-TW.json",
        "_pseudo/pseudo.json",
    )

    def test_all_2_keys_present_in_all_locales(self) -> None:
        for fname in self.LOCALE_FILES:
            data = _load_json(LOCALES_DIR / fname)
            status = data.get("status", {})
            for key in self.NEW_KEYS:
                self.assertIn(key, status, f"{fname} status.{key} missing")
                self.assertTrue(
                    status[key],
                    f"{fname} status.{key} must be non-empty string",
                )

    def test_zh_cn_keys_actually_chinese(self) -> None:
        """zh-CN 翻译必须含至少 3 个 CJK 字符（防英文 placeholder 漏译）。"""
        data = _load_json(LOCALES_DIR / "zh-CN.json")
        status = data.get("status", {})
        cjk_re = re.compile(r"[\u4e00-\u9fff]")
        for key in self.NEW_KEYS:
            value = status.get(key, "")
            cjk_count = len(cjk_re.findall(value))
            self.assertGreaterEqual(
                cjk_count,
                3,
                f"zh-CN status.{key} = {value!r} 必须含 ≥3 CJK 字符 "
                "(防英文 placeholder 漏译)",
            )

    def test_en_keys_not_identical_to_zh(self) -> None:
        """en 和 zh-CN 翻译不能完全相同（防漏译 placeholder）。"""
        en = _load_json(LOCALES_DIR / "en.json").get("status", {})
        zh = _load_json(LOCALES_DIR / "zh-CN.json").get("status", {})
        for key in self.NEW_KEYS:
            self.assertNotEqual(
                en.get(key),
                zh.get(key),
                f"en 与 zh-CN status.{key} 不应完全相同（漏译）",
            )

    def test_pseudo_keys_have_bang_markers(self) -> None:
        """pseudo locale 必须含 ``[!! ... !!]`` 标记（i18n bootstrap 测试）。"""
        data = _load_json(LOCALES_DIR / "_pseudo/pseudo.json")
        status = data.get("status", {})
        for key in self.NEW_KEYS:
            value = status.get(key, "")
            self.assertIn(
                "[!!",
                value,
                f"pseudo locale status.{key} = {value!r} 必须含 [!! ... !!] 标记",
            )
            self.assertIn("!!]", value, "pseudo 必须含闭合 !!]")


if __name__ == "__main__":
    unittest.main()

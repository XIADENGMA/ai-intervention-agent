"""设置页"重置"须先 ``window.confirm``，取消则不改动状态。

``resetSettings`` 先 confirm，再改 ``this.settings`` / ``saveSettings`` / ``updateUI``；
cancel 时 ``return``。en / zh-CN / pseudo 均有 ``settings.resetConfirm`` 与
``settings.resetCancelled``；文案经 ``_tl`` 读取。

After the cutover the page script of this feature is gone. This file keeps the tests of the files that stay.
"""

from __future__ import annotations

import json
import unittest
from pathlib import Path

REPO_ROOT = Path(__file__).resolve().parent.parent
EN_LOCALE = (
    REPO_ROOT / "src" / "ai_intervention_agent" / "static" / "locales" / "en.json"
)
ZH_LOCALE = (
    REPO_ROOT / "src" / "ai_intervention_agent" / "static" / "locales" / "zh-CN.json"
)
PSEUDO_LOCALE = (
    REPO_ROOT
    / "src"
    / "ai_intervention_agent"
    / "static"
    / "locales"
    / "_pseudo"
    / "pseudo.json"
)


class TestLocalesRegistered(unittest.TestCase):
    """三个 locale 必须都注册 ``settings.resetConfirm`` 和 ``settings.resetCancelled``。"""

    KEYS = ("resetConfirm", "resetCancelled")

    def _load_settings(self, path: Path) -> dict[str, object]:
        with path.open(encoding="utf-8") as f:
            data = json.load(f)
        return data["settings"]

    def _assert_nonempty_string_value(
        self, s: dict[str, object], k: str, locale: str
    ) -> None:
        self.assertIn(k, s, f"{locale} settings.{k} 必须存在")
        value = s[k]
        self.assertIsInstance(value, str, f"{locale} settings.{k} 必须是字符串")
        assert isinstance(value, str)  # for ty
        self.assertTrue(
            value.strip(),
            f"{locale} settings.{k} 必须是非空字符串",
        )

    def test_en_locale_has_keys(self) -> None:
        s = self._load_settings(EN_LOCALE)
        for k in self.KEYS:
            self._assert_nonempty_string_value(s, k, "en.json")

    def test_zh_locale_has_keys(self) -> None:
        s = self._load_settings(ZH_LOCALE)
        for k in self.KEYS:
            self._assert_nonempty_string_value(s, k, "zh-CN.json")

    def test_pseudo_locale_has_keys(self) -> None:
        s = self._load_settings(PSEUDO_LOCALE)
        for k in self.KEYS:
            self.assertIn(
                k,
                s,
                f"pseudo.json settings.{k} 必须存在（rerun "
                f"scripts/gen_pseudo_locale.py 同步）",
            )

    def test_zh_locale_not_just_copied_from_en(self) -> None:
        """中文文案确实是中文（不退化为英文 fallback）。"""
        en = self._load_settings(EN_LOCALE)
        zh = self._load_settings(ZH_LOCALE)
        for k in self.KEYS:
            self.assertNotEqual(
                zh[k],
                en[k],
                f"zh-CN.json settings.{k} 不应等于英文文案（应翻译为中文）",
            )


if __name__ == "__main__":
    unittest.main()

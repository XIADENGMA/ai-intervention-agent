"""``_classifyHttpResponse`` 须把 502/503/504 映射到各自 i18n key，其余 5xx 仍走 ``serviceUnavailable``。

反代场景下三者语义不同（网关错误、过载、上游超时）。同时检查四 locale 新 key 与 reserved 表同步。

After the cutover the Python product and the page scripts are gone. This file keeps the tests that read files that stay: the page template, the stylesheets, the locales, the guides and the VS Code panel.
"""

from __future__ import annotations

import json
import unittest
from pathlib import Path

PROJECT_ROOT = Path(__file__).resolve().parent.parent
SRC = PROJECT_ROOT / "src" / "ai_intervention_agent"
LOCALES_DIR = SRC / "static" / "locales"


def _read(p: Path) -> str:
    return p.read_text(encoding="utf-8")


# #3: 3 个新 i18n key 在 4 locale 全部存在
class TestNewI18nKeysExistAllLocales(unittest.TestCase):
    """status.badGateway / serviceOverloaded / gatewayTimeout 必须在 4 locale 存在"""

    NEW_KEYS = ("badGateway", "serviceOverloaded", "gatewayTimeout")
    LOCALES = ("en.json", "zh-CN.json", "zh-TW.json", "_pseudo/pseudo.json")

    def test_en_has_all_3_keys(self) -> None:
        self._check_locale("en.json")

    def test_zh_cn_has_all_3_keys(self) -> None:
        self._check_locale("zh-CN.json")

    def test_zh_tw_has_all_3_keys(self) -> None:
        self._check_locale("zh-TW.json")

    def test_pseudo_has_all_3_keys(self) -> None:
        self._check_locale("_pseudo/pseudo.json")

    def _check_locale(self, fname: str) -> None:
        data = json.loads(_read(LOCALES_DIR / fname))
        status = data.get("status", {})
        for key in self.NEW_KEYS:
            self.assertIn(
                key,
                status,
                f"locale {fname} 缺少 status.{key} 翻译",
            )
            self.assertIsInstance(
                status[key],
                str,
                f"locale {fname} status.{key} 必须是 str, "
                f"got {type(status[key]).__name__}",
            )
            self.assertGreater(
                len(status[key]),
                0,
                f"locale {fname} status.{key} 不能为空字符串",
            )


if __name__ == "__main__":
    unittest.main()

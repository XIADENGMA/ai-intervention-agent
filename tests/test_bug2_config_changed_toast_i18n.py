"""SSE ``config_changed`` toast 必须用前端 i18n，不能只靠后端英文 hint。

后端 SSE detail 里的 hint 是 per-event 英文；各浏览器语言由前端 ``_t`` 决定。
扫描锁住：三个 locale 有非空的 ``status.configChangedReload``；zh-CN 含中文；
``multi_task.js`` 先查 i18n，再 ``detail.hint``，最后英文硬编码兜底。

After the cutover the page script of this feature is gone. This file keeps the tests of the files that stay.
"""

from __future__ import annotations

import json
import unittest
from pathlib import Path

REPO_ROOT = Path(__file__).resolve().parent.parent
LOCALES_DIR = REPO_ROOT / "src" / "ai_intervention_agent" / "static" / "locales"

I18N_KEY = "configChangedReload"


def _load_locale(name: str) -> dict:
    path = LOCALES_DIR / name
    return json.loads(path.read_text(encoding="utf-8"))


class TestLocaleKeysPresent(unittest.TestCase):
    """三个 locale 文件都必须有 ``status.configChangedReload`` 且非空。"""

    def _assert_key_present(self, locale_path: str) -> str:
        data = _load_locale(locale_path)
        status = data.get("status")
        self.assertIsInstance(status, dict, f"{locale_path} 应该有 status section")
        assert isinstance(status, dict)
        value = status.get(I18N_KEY)
        self.assertIsInstance(
            value,
            str,
            f"{locale_path} 必须有 status.{I18N_KEY} 键，类型为 str",
        )
        self.assertTrue(
            value.strip(),
            f"{locale_path} 的 status.{I18N_KEY} 不能为空",
        )
        return value

    def test_zh_cn_locale_has_key(self) -> None:
        self._assert_key_present("zh-CN.json")

    def test_en_locale_has_key(self) -> None:
        self._assert_key_present("en.json")

    def test_pseudo_locale_has_key(self) -> None:
        self._assert_key_present("_pseudo/pseudo.json")


class TestChineseLocaleActuallyChinese(unittest.TestCase):
    """``zh-CN.json`` 的 value 须含 CJK 字符，不能照抄英文。"""

    def test_zh_value_contains_chinese(self) -> None:
        value = _load_locale("zh-CN.json")["status"][I18N_KEY]
        cjk_chars = [c for c in value if "\u4e00" <= c <= "\u9fff"]
        self.assertGreaterEqual(
            len(cjk_chars),
            4,
            f"zh-CN status.{I18N_KEY} 应至少包含 4 个 CJK 字符；当前 value={value!r}",
        )

    def test_zh_value_not_equal_to_en(self) -> None:
        zh = _load_locale("zh-CN.json")["status"][I18N_KEY]
        en = _load_locale("en.json")["status"][I18N_KEY]
        self.assertNotEqual(
            zh,
            en,
            f"zh-CN status.{I18N_KEY} 不能与 en 完全相同；提示文案需翻译",
        )


if __name__ == "__main__":
    unittest.main()

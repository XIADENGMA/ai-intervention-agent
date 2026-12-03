"""任务标签 ``title`` 提示 Shift+双击复制深链。

复制绑在 ``Shift+dblclick`` 上；tooltip 须写出 modifier。

After the cutover the Python product and the page scripts are gone. This file keeps the tests that read files that stay: the page template, the stylesheets, the locales, the guides and the VS Code panel.
"""

from __future__ import annotations

import json
import unittest
from pathlib import Path

REPO_ROOT = Path(__file__).resolve().parent.parent
EN_JSON = REPO_ROOT / "src" / "ai_intervention_agent" / "static" / "locales" / "en.json"
ZH_CN_JSON = (
    REPO_ROOT / "src" / "ai_intervention_agent" / "static" / "locales" / "zh-CN.json"
)


class TestI18nKeys(unittest.TestCase):
    def test_en_has_copy_hint_key(self) -> None:
        data = json.loads(EN_JSON.read_text(encoding="utf-8"))
        page = data.get("page") or {}
        self.assertIn("taskTabCopyHint", page)
        s = page["taskTabCopyHint"]
        # 英文 hint 必须同时提到 "Double-click" 和 "Shift"
        self.assertIn("Double-click", s)
        self.assertIn("Shift", s)

    def test_zh_cn_has_copy_hint_key(self) -> None:
        data = json.loads(ZH_CN_JSON.read_text(encoding="utf-8"))
        page = data.get("page") or {}
        self.assertIn("taskTabCopyHint", page)
        s = page["taskTabCopyHint"]
        # 中文必须同时提到"双击"和 "Shift"
        self.assertIn("双击", s)
        self.assertIn("Shift", s)

    def test_zh_distinct_from_en(self) -> None:
        en = json.loads(EN_JSON.read_text(encoding="utf-8"))
        zh = json.loads(ZH_CN_JSON.read_text(encoding="utf-8"))
        self.assertNotEqual(
            en["page"]["taskTabCopyHint"],
            zh["page"]["taskTabCopyHint"],
            "zh-CN copy hint 不能与 en 相同（说明没翻译）",
        )


if __name__ == "__main__":
    unittest.main()

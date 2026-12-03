"""反馈输入框字节计数器：JS 模块、模板集成与 i18n。

按 ``data-max-bytes`` 与 80%/100% 阈值变色（运行时见
``test_the_answer_counter_counts_bytes_against_the_servers_limit_r1037.py``）。
覆盖模块体积、常量名、API 导出、fallback、HTML 挂载与三 locale 的 ``feedback.byteCounter``。

After the cutover the page script of this feature is gone. This file keeps the tests of the files that stay.
"""

from __future__ import annotations

import json
import unittest
from pathlib import Path

ROOT = Path(__file__).resolve().parents[1]
LOCALE_ZH = ROOT / "src/ai_intervention_agent/static/locales/zh-CN.json"
LOCALE_EN = ROOT / "src/ai_intervention_agent/static/locales/en.json"
LOCALE_PSEUDO = ROOT / "src/ai_intervention_agent/static/locales/_pseudo/pseudo.json"


def _read_locale(path: Path) -> dict:
    return json.loads(path.read_text(encoding="utf-8"))


# ----------------------------------------------------------------------
# Class 6: i18n 三 locale 全覆盖
# ----------------------------------------------------------------------


class TestI18nCoverage(unittest.TestCase):
    def test_zh_cn_has_feedback_byte_counter(self) -> None:
        data = _read_locale(LOCALE_ZH)
        self.assertIn("feedback", data, "zh-CN.json 缺 feedback namespace")
        self.assertIn(
            "byteCounter",
            data["feedback"],
            "zh-CN.json 缺 feedback.byteCounter",
        )
        self.assertIn("{{size}}", data["feedback"]["byteCounter"])
        self.assertIn("字节", data["feedback"]["byteCounter"])
        self.assertNotIn("charCounter", data["feedback"])

    def test_en_has_feedback_byte_counter(self) -> None:
        data = _read_locale(LOCALE_EN)
        self.assertIn("feedback", data, "en.json 缺 feedback namespace")
        self.assertIn(
            "byteCounter",
            data["feedback"],
            "en.json 缺 feedback.byteCounter",
        )
        self.assertIn("{{size}}", data["feedback"]["byteCounter"])
        self.assertIn("byte", data["feedback"]["byteCounter"].lower())
        self.assertNotIn("charCounter", data["feedback"])

    def test_pseudo_has_feedback_byte_counter(self) -> None:
        data = _read_locale(LOCALE_PSEUDO)
        self.assertIn("feedback", data, "_pseudo/pseudo.json 缺 feedback")
        self.assertIn(
            "byteCounter",
            data["feedback"],
            "_pseudo/pseudo.json 缺 feedback.byteCounter",
        )
        # pseudo locale 必须保留原占位
        self.assertIn("{{size}}", data["feedback"]["byteCounter"])
        self.assertNotIn("charCounter", data["feedback"])


if __name__ == "__main__":
    unittest.main()

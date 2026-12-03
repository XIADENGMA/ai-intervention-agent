"""未发送的文字在任务关闭时由 ``#unsent-text-bar`` 提供恢复。

``updateTasksList`` 在清理已关闭任务前保存输入框或任务草稿里的文字，优先屏幕上的内容。
提示条（``role="status"``）显示预览；“恢复”写回输入框并触发 ``input``，“忽略”丢弃。

测试在 Node 里跑真实的 ``multi_task.js`` 与 ``updateTasksList``，并检查模板与三种语言的文案。

The Rust cutover removed the Python code that this file tested. Only the markup and locale checks stay. The record is docs/rust-rewrite/cutover/tests-done-b.tsv.
"""

from __future__ import annotations

import json
import re
import unittest
from pathlib import Path

REPO_ROOT = Path(__file__).resolve().parents[1]
SRC = REPO_ROOT / "src" / "ai_intervention_agent"
WEB_UI_HTML = SRC / "templates" / "web_ui.html"
LOCALES = SRC / "static" / "locales"


class TestTheMarkupTextAndWiring(unittest.TestCase):
    def test_the_bar_is_a_hidden_status_above_the_answer_box(self) -> None:
        html = WEB_UI_HTML.read_text(encoding="utf-8")
        bar = re.search(r'<div id="unsent-text-bar"[^>]*>', html)
        assert bar is not None
        self.assertIn('role="status"', bar.group(0))
        self.assertIn(" hidden", bar.group(0))
        self.assertLess(
            html.index('id="unsent-text-bar"'),
            html.index('<div class="textarea-container">'),
        )
        for needle in (
            'id="unsent-text-preview"',
            'data-i18n="page.unsentText.message"',
            'id="unsent-text-restore-btn"',
            'data-i18n="page.unsentText.restore"',
            'id="unsent-text-dismiss-btn"',
            'data-i18n="page.unsentText.dismiss"',
        ):
            self.assertIn(needle, html)

    def test_the_text_exists_in_three_languages(self) -> None:
        texts = {}
        for language in ("en", "zh-CN", "zh-TW"):
            data = json.loads(
                (LOCALES / f"{language}.json").read_text(encoding="utf-8")
            )
            texts[language] = data["page"]["unsentText"]
            for key in ("message", "restore", "dismiss"):
                with self.subTest(language=language, key=key):
                    self.assertTrue(texts[language][key].strip())
        self.assertNotEqual(texts["en"]["message"], texts["zh-CN"]["message"])
        self.assertNotEqual(texts["zh-CN"]["message"], texts["zh-TW"]["message"])


if __name__ == "__main__":
    unittest.main()

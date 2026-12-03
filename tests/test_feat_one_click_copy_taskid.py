"""双击任务标签复制 task_id。

``multi_task.js`` 通过 ``DOMSecurity.writeTextToClipboard`` 写剪贴板；
``textSpan`` 挂 ``dblclick`` 与 ``data-copyable-task-id``；
使用 ``status.copied`` / ``status.copyFailed`` i18n 键。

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


class TestI18nKeysExist(unittest.TestCase):
    def test_en_has_status_copied_and_failed(self) -> None:
        data = json.loads(EN_JSON.read_text(encoding="utf-8"))
        status = data.get("status") or {}
        self.assertIn(
            "copied", status, "en.json::status.copied 必须存在（helper 复用此 key）"
        )
        self.assertIn(
            "copyFailed",
            status,
            "en.json::status.copyFailed 必须存在（helper 复用此 key）",
        )

    def test_zh_cn_has_status_copied_and_failed(self) -> None:
        data = json.loads(ZH_CN_JSON.read_text(encoding="utf-8"))
        status = data.get("status") or {}
        self.assertIn("copied", status, "zh-CN.json::status.copied 必须存在")
        self.assertIn("copyFailed", status, "zh-CN.json::status.copyFailed 必须存在")


if __name__ == "__main__":
    unittest.main()

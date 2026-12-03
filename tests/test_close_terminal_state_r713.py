"""「关闭 Web UI」成功后渲染终态卡片，不要刷新到错误页。

旧 ``closeInterface`` 在 ``/api/close`` 成功后 ``reload``，而服务端很快 shutdown，
用户常落到 offline 页或浏览器错误页，主动关闭却像故障。

契约：

1. ``/api/close`` 成功时调用 ``renderClosedTerminalState()`` 并 ``return``；失败仍可用 ``refreshPageSafely``。
2. ``renderClosedTerminalState`` 处理 Lottie、把 ``data-i18n`` 指向 closedTitle/closedHint
   （迟到的 translateDOM 和语言切换写的都是终态文案），并隐藏等待区控件；它不切断任务流——
   终态卡片是页面的一个状态而不是终点，页面要靠任务流得知服务回来。
   怎样离开这个状态见 ``test_closed_card_goes_away_when_the_service_is_back.py``。
3. 三语 locale 提供 ``status.closedTitle`` / ``status.closedHint``。

After the cutover the Python product and the page scripts are gone. This file keeps the tests that read files that stay: the page template, the stylesheets, the locales, the guides and the VS Code panel.
"""

from __future__ import annotations

import json
import unittest
from pathlib import Path

REPO_ROOT = Path(__file__).resolve().parent.parent
LOCALES_DIR = REPO_ROOT / "src" / "ai_intervention_agent" / "static" / "locales"


class TestLocaleKeys(unittest.TestCase):
    """三语 locale 必须提供终态文案键。"""

    def test_closed_keys_present_in_all_locales(self) -> None:
        for locale in ("en", "zh-CN", "zh-TW"):
            data = json.loads(
                (LOCALES_DIR / f"{locale}.json").read_text(encoding="utf-8")
            )
            status = data.get("status", {})
            self.assertIn("closedTitle", status, f"{locale} 缺 status.closedTitle")
            self.assertIn("closedHint", status, f"{locale} 缺 status.closedHint")
            self.assertNotIn(
                "closedRefreshing",
                status,
                f"{locale} 的 locale 不应再含已废弃的 closedRefreshing 键",
            )


if __name__ == "__main__":
    unittest.main()

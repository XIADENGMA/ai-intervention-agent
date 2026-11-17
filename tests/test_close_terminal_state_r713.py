"""「关闭 Web UI」成功后渲染终态卡片，不要刷新到错误页。

旧 ``closeInterface`` 在 ``/api/close`` 成功后 ``reload``，而服务端很快 shutdown，
用户常落到 offline 页或浏览器错误页，主动关闭却像故障。

契约：

1. ``/api/close`` 成功时调用 ``renderClosedTerminalState()`` 并 ``return``；失败仍可用 ``refreshPageSafely``。
2. ``renderClosedTerminalState`` 停 SSE（``_disconnectSSE``）、处理 Lottie、设置 closedTitle/closedHint、
   移除 data-i18n 防迟到翻译覆盖，并隐藏等待区控件。
3. 三语 locale 提供 ``status.closedTitle`` / ``status.closedHint``。
"""

from __future__ import annotations

import json
import re
import unittest
from pathlib import Path

REPO_ROOT = Path(__file__).resolve().parent.parent
APP_JS = REPO_ROOT / "src" / "ai_intervention_agent" / "static" / "js" / "app.js"
LOCALES_DIR = REPO_ROOT / "src" / "ai_intervention_agent" / "static" / "locales"


def _function_body(source: str, name: str) -> str:
    match = re.search(rf"function\s+{name}\s*\([^)]*\)\s*\{{", source)
    assert match is not None, f"missing function {name}"
    depth = 0
    for idx in range(match.end() - 1, len(source)):
        char = source[idx]
        if char == "{":
            depth += 1
        elif char == "}":
            depth -= 1
            if depth == 0:
                return source[match.end() : idx]
    raise AssertionError(f"could not parse body for {name}")


class TestCloseInterfaceContract(unittest.TestCase):
    """closeInterface：成功 → 终态渲染 + return；失败 → 刷新兜底。"""

    def setUp(self) -> None:
        self.body = _function_body(APP_JS.read_text(encoding="utf-8"), "closeInterface")

    def test_success_branch_renders_terminal_state(self) -> None:
        self.assertIn("renderClosedTerminalState()", self.body)

    def test_success_branch_returns_before_refresh(self) -> None:
        render_idx = self.body.find("renderClosedTerminalState()")
        refresh_idx = self.body.find("refreshPageSafely()")
        self.assertGreater(render_idx, 0)
        self.assertGreater(refresh_idx, 0, "失败路径必须保留刷新兜底")
        self.assertLess(
            render_idx,
            refresh_idx,
            "成功分支的终态渲染必须先于刷新兜底出现（return 短路）",
        )
        after_render = self.body[render_idx : render_idx + 200]
        self.assertIn(
            "return",
            after_render,
            "终态渲染后必须 return，绝不能落入 reload——"
            "服务已 shutdown，reload 只会把用户带到「无法连接」错误页",
        )

    def test_no_success_refresh_status_key(self) -> None:
        # 旧的「已关闭，正在刷新页面…」文案键随行为一起移除
        self.assertNotIn("closedRefreshing", self.body)


class TestTerminalStateRenderer(unittest.TestCase):
    """renderClosedTerminalState：终态卡片的最低完整性。"""

    def setUp(self) -> None:
        self.app = APP_JS.read_text(encoding="utf-8")
        self.body = _function_body(self.app, "renderClosedTerminalState")

    def test_stops_sse_with_full_disconnect(self) -> None:
        self.assertIn(
            "_disconnectSSE",
            self.body,
            "终态页必须走 _disconnectSSE（含全部重连定时器清理），"
            "否则角落 SSE 徽章转红报警 + 后台空转重连",
        )

    def test_retires_lottie_lifecycle(self) -> None:
        # 登记「已退役」，否则切标签再回来 visibilitychange 会重建 Lottie。
        self.assertIn("retireHourglassAnimation()", self.body)
        retire = _function_body(self.app, "retireHourglassAnimation")
        self.assertIn("_hourglassLifecycleRetired = true", retire)
        self.assertIn("disposeHourglassAnimationLifecycle()", retire)

    def test_swaps_copy_to_closed_keys(self) -> None:
        self.assertIn('t("status.closedTitle")', self.body)
        self.assertIn('t("status.closedHint")', self.body)

    def test_strips_data_i18n_before_writing_copy(self) -> None:
        # 须移除 data-i18n，否则迟到 translateDOM 会盖回默认空态文案。
        self.assertIn('removeAttribute("data-i18n")', self.body)

    def test_hides_waiting_affordances(self) -> None:
        self.assertIn("no-content-progress", self.body)
        self.assertIn('setElementDisplayById("no-content-buttons", "none")', self.body)
        self.assertIn("sse-status-indicator", self.body)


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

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

    def test_leaves_the_task_stream_alone(self) -> None:
        # 旧版在这里 _disconnectSSE()：终态卡片被当成页面的终点。可服务会被下一次 interactive_feedback
        # 重新拉起，还开着的标签页就是那个提问要出现的地方；后台标签页只能靠任务流得知服务回来。
        # 角落徽章在卡片期间是隐藏的，所以重连不会“转红报警”。
        self.assertNotIn("_disconnectSSE", self.body)
        self.assertIn("sse-status-indicator", self.body)

    def test_retires_lottie_lifecycle(self) -> None:
        # 登记「已退役」，否则切标签再回来 visibilitychange 会重建 Lottie。
        self.assertIn("retireHourglassAnimation()", self.body)
        retire = _function_body(self.app, "retireHourglassAnimation")
        self.assertIn("_hourglassLifecycleRetired = true", retire)
        self.assertIn("disposeHourglassAnimationLifecycle()", retire)

    def test_swaps_copy_to_closed_keys(self) -> None:
        # 文案以字面量 ``t("key")`` 传入：脚本扫描 i18n key 的用法只认这种写法，
        # 经过变量传进去的 key 会被当成没人引用。
        self.assertIn('"status.closedTitle"', self.body)
        self.assertIn('"status.closedHint"', self.body)
        self.assertIn('t("status.closedTitle")', self.body)
        self.assertIn('t("status.closedHint")', self.body)
        self.assertIn(
            "element.textContent = text", _function_body(self.app, "_setCardText")
        )

    def test_points_data_i18n_at_the_closed_copy(self) -> None:
        # data-i18n 要指向终态文案，而不是移除：移除后语言切换（translateDOM）碰不到这两个元素，
        # 卡片会一直停在旧语言；留着默认键则迟到的 translateDOM 会盖回空态文案。
        self.assertIn(
            'setAttribute("data-i18n", i18nKey)',
            _function_body(self.app, "_setCardText"),
        )
        self.assertNotIn('removeAttribute("data-i18n")', self.body)

    def test_leaving_the_card_puts_the_waiting_copy_back(self) -> None:
        # 终态卡片不是单向的：leaveClosedTerminalState 还原被换掉的一切。
        leave = _function_body(self.app, "leaveClosedTerminalState")
        for part in (
            "_restoreCardText(",
            "card.hidden",
            "_hourglassLifecycleRetired = false",
        ):
            self.assertIn(part, leave)
        self.assertIn("initHourglassAnimation()", leave)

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

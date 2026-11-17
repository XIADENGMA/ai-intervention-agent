r"""``debounceSaveFeedback`` 在 800ms 内合并多次字段更新，不能后一次覆盖前一次。

应用 ``Object.assign`` 写入 ``pendingUpdates``，触发时一次 POST。锁定 Web 与 VS Code 两份设置脚本：有 pending 变量、体内含 ``Object.assign``，且须同步维护。
"""

from __future__ import annotations

import re
import unittest
from pathlib import Path

REPO_ROOT = Path(__file__).resolve().parent.parent
WEB_FILE = (
    REPO_ROOT
    / "src"
    / "ai_intervention_agent"
    / "static"
    / "js"
    / "settings-manager.js"
)
VSCODE_FILE = REPO_ROOT / "packages" / "vscode" / "webview-settings-ui.js"


def _extract_debounce_block(text: str) -> str:
    """取 feedback-config debounce helper 函数体（最后一个匹配，避免注释里的旧片段）。

    参数 ``updates`` 或 ``(updates)`` 均可；只关心累积语义。
    """
    patterns = [
        r"const\s+debounceSaveFeedback\s*=\s*(?:updates|\(\s*updates\s*\))\s*=>",
        r"_queueFeedbackConfigSaveFromUi\s*\(\s*updates\s*\)\s*\{",
    ]
    matches = [match for pattern in patterns for match in re.finditer(pattern, text)]
    if not matches:
        return ""
    matches.sort(key=lambda match: match.start())
    start = matches[-1].end()
    return text[start : start + 600]


class TestDebounceSaveFeedbackAccumulates(unittest.TestCase):
    """两份 JS 必须用累积模式而不是丢弃模式。"""

    def _assert_accumulating_pattern(self, file_path: Path, label: str) -> None:
        text = file_path.read_text(encoding="utf-8")
        body = _extract_debounce_block(text)
        self.assertNotEqual(
            body,
            "",
            f"{label}: 找不到 feedback-config debounce helper "
            "声明——可能函数被重构，本测试正则需要更新",
        )

        self.assertRegex(
            body,
            r"Object\.assign\s*\(",
            f"{label}: debounceSaveFeedback 体内必须用 `Object.assign(...)` "
            f"累积 updates；旧的 `setTimeout(() => save(updates))` 形式会让 "
            f"800ms 窗口内的连续字段修改互相覆盖（详见模块 docstring 重现步骤）。"
            f"\n实际函数体（前 600 字符）:\n{body}",
        )

        self.assertRegex(
            body,
            r"[Pp]ending(?:Updates)?",
            f"{label}: 必须有一个名字带 `Pending` 的累积变量；旧实现没有任何"
            f"持久化 buffer，新实现的合约就是这个 buffer。"
            f"\n实际函数体（前 600 字符）:\n{body}",
        )

        self.assertNotRegex(
            body,
            r"setTimeout\s*\([^)]*saveFeedbackConfig\s*\(\s*updates\s*\)",
            f"{label}: 检测到 `setTimeout(... saveFeedbackConfig(updates))` 形式，"
            f"这会让闭包捕获最后一次调用的 `updates`，前面的字段修改全部丢弃。"
            f"必须改成 `saveFeedbackConfig(merged)` 或 "
            f"`saveFeedbackConfig(pendingUpdates)`。"
            f"\n实际函数体（前 600 字符）:\n{body}",
        )

    def test_web_settings_manager_accumulates(self) -> None:
        self._assert_accumulating_pattern(WEB_FILE, "static/js/settings-manager.js")

    def test_vscode_settings_ui_accumulates(self) -> None:
        self._assert_accumulating_pattern(
            VSCODE_FILE, "packages/vscode/webview-settings-ui.js"
        )

    def test_web_and_vscode_pattern_parity(self) -> None:
        """Web 与 VS Code 两份 debounce 实现须一致。"""
        web_body = _extract_debounce_block(WEB_FILE.read_text(encoding="utf-8"))
        vsc_body = _extract_debounce_block(VSCODE_FILE.read_text(encoding="utf-8"))

        web_has_assign = bool(re.search(r"Object\.assign\s*\(", web_body))
        vsc_has_assign = bool(re.search(r"Object\.assign\s*\(", vsc_body))
        self.assertEqual(
            web_has_assign,
            vsc_has_assign,
            "Web 与 VS Code 任一份的 debounceSaveFeedback 用了 Object.assign "
            "累积、另一份没有——这是 parity drift；必须同步修复，"
            "否则 web/vscode 行为分歧。",
        )


if __name__ == "__main__":
    unittest.main()

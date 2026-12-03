r"""前端 ``frontend_countdown`` 的 max 须等于服务端上限常量。

扫描 Web UI 模板与 VS Code webview 中的字面量，对比 ``AUTO_RESUBMIT_TIMEOUT_MAX``。
权威值在 ``crates/ai-intervention-agent/src/constants.rs``（原来是
``server_config.AUTO_RESUBMIT_TIMEOUT_MAX``）。

Web UI 的页面脚本（``settings-manager.js``、``multi_task.js``）已被 Rust 页面取代，
读它们的用例（两个 max/fallback 用例，两个 fallback 类）随它们移除；
模板和 VS Code 面板仍在，对它们的三个用例留在这里。
"""

from __future__ import annotations

import re
import unittest
from pathlib import Path

REPO_ROOT = Path(__file__).resolve().parent.parent
CONSTANTS_RS = REPO_ROOT / "crates" / "ai-intervention-agent" / "src" / "constants.rs"


def _constant(name: str) -> int:
    """The value of ``pub const NAME: i64 = N;`` in the Rust constants file."""
    text = CONSTANTS_RS.read_text(encoding="utf-8")
    m = re.search(rf"^pub const {name}: i64 = ([0-9_]+);", text, flags=re.MULTILINE)
    assert m is not None, f"cannot find ``pub const {name}: i64 = N;`` in constants.rs"
    return int(m.group(1).replace("_", ""))


AUTO_RESUBMIT_TIMEOUT_MAX = _constant("AUTO_RESUBMIT_TIMEOUT_MAX")


def _read(path: Path) -> str:
    """读文件并断言非空，避免静默 false-positive。"""
    text = path.read_text(encoding="utf-8")
    assert text.strip(), f"{path} 是空文件，测试无法运行"
    return text


class TestFrontendInputMaxParity(unittest.TestCase):
    """前端 2 处 frontend_countdown 输入控件的 ``max`` / 比较运算 = ``AUTO_RESUBMIT_TIMEOUT_MAX``。"""

    def setUp(self) -> None:
        self.expected = AUTO_RESUBMIT_TIMEOUT_MAX  # 当前 = 3600

    def test_web_ui_html_input_max(self) -> None:
        """``templates/web_ui.html``: ``<input id="feedback-countdown" ... max="N">`` 的 N。"""
        text = _read(
            REPO_ROOT / "src" / "ai_intervention_agent" / "templates" / "web_ui.html"
        )
        # 多行匹配 input 块，捕获 max="..." 中的数字
        m = re.search(r'id="feedback-countdown"[^>]*max="(\d+)"', text, flags=re.DOTALL)
        self.assertIsNotNone(
            m,
            'templates/web_ui.html 找不到 id="feedback-countdown" 的 max=... '
            "属性——HTML 结构变了，测试需要更新正则",
        )
        assert m is not None
        self.assertEqual(
            int(m.group(1)),
            self.expected,
            f"templates/web_ui.html: input max={m.group(1)} but "
            f"AUTO_RESUBMIT_TIMEOUT_MAX={self.expected}",
        )

    def test_vscode_webview_ts_input_max(self) -> None:
        """``packages/vscode/webview.ts``: ``<input id="feedbackCountdown" ... max="N">``。"""
        text = _read(REPO_ROOT / "packages" / "vscode" / "webview.ts")
        m = re.search(r'id="feedbackCountdown"[^>]*max="(\d+)"', text, flags=re.DOTALL)
        self.assertIsNotNone(m)
        assert m is not None
        self.assertEqual(
            int(m.group(1)),
            self.expected,
            f"packages/vscode/webview.ts: input max={m.group(1)} but "
            f"AUTO_RESUBMIT_TIMEOUT_MAX={self.expected}",
        )

    def test_vscode_settings_ui_js_max_check(self) -> None:
        """``webview-settings-ui.js`` 中 ``FEEDBACK_COUNTDOWN_MAX`` 须等于服务端上限。"""
        text = _read(REPO_ROOT / "packages" / "vscode" / "webview-settings-ui.js")
        m = re.search(r"FEEDBACK_COUNTDOWN_MAX\s*=\s*(\d+)", text)
        self.assertIsNotNone(m)
        assert m is not None
        self.assertEqual(
            int(m.group(1)),
            self.expected,
            f"packages/vscode/webview-settings-ui.js: FEEDBACK_COUNTDOWN_MAX = "
            f"{m.group(1)} but AUTO_RESUBMIT_TIMEOUT_MAX={self.expected}",
        )


if __name__ == "__main__":
    unittest.main()

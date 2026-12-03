"""``config_changed`` SSE 推送回归。

覆盖 emit 一次且 payload 无敏感字段、注册 helper idempotent、ConfigManager 端到端、
前端与 VS Code listener 源码扫描。用 fake bus，不启 web_ui 子进程；模块 flag 在 setUp/tearDown 恢复。

After the cutover the Python product and the page scripts are gone. This file keeps the tests that read files that stay: the page template, the stylesheets, the locales, the guides and the VS Code panel.
"""

from __future__ import annotations

import unittest
from pathlib import Path

REPO_ROOT = Path(__file__).resolve().parent.parent


# 4. 前端与 VS Code listener 静态扫描


class TestFrontendListenersExist(unittest.TestCase):
    """``static/js/multi_task.js`` 和 ``packages/vscode/extension.ts`` 必须监听 ``config_changed``。"""

    def test_vscode_extension_has_listener(self) -> None:
        source = (REPO_ROOT / "packages" / "vscode" / "extension.ts").read_text(
            encoding="utf-8"
        )
        self.assertIn(
            "config_changed",
            source,
            "extension.ts 必须识别 config_changed 事件，给状态栏提示",
        )

    def test_vscode_extension_uses_status_bar_message(self) -> None:
        source = (REPO_ROOT / "packages" / "vscode" / "extension.ts").read_text(
            encoding="utf-8"
        )
        # 锁定 "用 setStatusBarMessage 而不是 showInformationMessage"
        # showInformationMessage 会弹 modal 打断用户，不符合"提示但不打断"的设计
        # 用源码扫描的方式锁住 config_changed 事件处理体里一定调用 setStatusBarMessage
        if "config_changed" in source:
            # 找到 config_changed 处理块
            cc_idx = source.index("config_changed")
            window = source[cc_idx : cc_idx + 1500]
            self.assertIn(
                "setStatusBarMessage",
                window,
                "extension.ts 中 config_changed 块必须用 setStatusBarMessage（非阻塞）",
            )


if __name__ == "__main__":
    unittest.main()

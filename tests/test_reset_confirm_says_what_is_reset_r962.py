"""“重置设置”确认框文案必须与实际重置行为一致。

重置会通过 ``/api/update-notification-config`` 同步到服务端及其它客户端。确认框说明
Bark、设备 Key、推送地址、反馈配置与自定义提示音各自会怎样。测试在 Node 里运行
``settings-manager.js``。

The Rust cutover removed the Python code that this file tested. Only the locale text check stays. The record is docs/rust-rewrite/cutover/tests-done-b.tsv.
"""

from __future__ import annotations

import json
import unittest
from pathlib import Path

REPO_ROOT = Path(__file__).resolve().parents[1]
STATIC = REPO_ROOT / "src" / "ai_intervention_agent" / "static"

# locale -> (server, other windows, Bark key, feedback kept, custom sound, words that claim "local")
CLAIMS = {
    "en": (
        "server",
        "VS Code panel",
        "Device Key",
        ("Reply settings",),
        "custom sound",
        ("local",),
    ),
    "zh-CN": (
        "服务端",
        "VS Code 面板",
        "设备 Key",
        ("回复设置",),
        "自定义提示音",
        ("本地",),
    ),
    "zh-TW": (
        "伺服器",
        "VS Code 面板",
        "裝置 Key",
        ("回覆設定",),
        "自訂提示音",
        ("本機", "本地"),
    ),
}


def _confirm_text(locale: str) -> str:
    data = json.loads((STATIC / "locales" / f"{locale}.json").read_text("utf-8"))
    return data["settings"]["resetConfirm"]


class TestTheConfirmText(unittest.TestCase):
    def test_every_language_says_the_settings_live_on_the_server(self) -> None:
        for locale, (
            server,
            panel,
            key,
            feedback,
            sound,
            local_words,
        ) in CLAIMS.items():
            with self.subTest(locale=locale):
                text = _confirm_text(locale)
                self.assertIn(server, text)
                self.assertIn(panel, text)
                self.assertIn("Bark", text)
                self.assertIn(key, text)
                for label in feedback:
                    self.assertIn(label, text)
                self.assertIn(sound, text)
                for word in local_words:
                    self.assertNotIn(word, text)


if __name__ == "__main__":
    unittest.main()

"""“重置设置”须保留 Bark 设备 Key 和推送地址。

重置会把其余配置恢复默认；设备 Key 需从手机 App 重抄，推送地址也可能是自建实例，
故这两项保留。Bark 开关及其他 Bark 字段仍恢复默认；确认框文案一致。

在 Node 里运行真实的 ``settings-manager.js``。

The Rust cutover removed the Python code that this file tested. Only the locale text check stays. The record is docs/rust-rewrite/cutover/tests-done-b.tsv.
"""

from __future__ import annotations

import json
import unittest
from pathlib import Path

REPO_ROOT = Path(__file__).resolve().parents[1]
LOCALES = REPO_ROOT / "src" / "ai_intervention_agent" / "static" / "locales"


class TestTheConfirmationSaysSo(unittest.TestCase):
    def test_every_language_names_what_is_kept(self) -> None:
        for locale, key, url, kept in (
            ("en", "Device Key", "Server address", "kept"),
            ("zh-CN", "设备 Key", "服务器地址", "保留"),
            ("zh-TW", "裝置 Key", "伺服器位址", "保留"),
        ):
            data = json.loads((LOCALES / f"{locale}.json").read_text("utf-8"))
            text = data["settings"]["resetConfirm"]
            labels = data["settings"]
            with self.subTest(locale=locale):
                self.assertIn(key, text)
                self.assertIn(url.lower(), text.lower())
                self.assertIn(kept, text)
                self.assertNotIn("cleared" if locale == "en" else "清空", text)
                self.assertEqual(labels["barkDeviceKey"], key)
                self.assertEqual(labels["barkUrl"], url)


if __name__ == "__main__":
    unittest.main()

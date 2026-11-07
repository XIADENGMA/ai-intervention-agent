"""R976 回归护栏：页面设置里的“重置设置”保留 Bark 的设备 Key 和推送地址。

背景：重置把整份默认值写回服务端（R962），连 Bark 的设备 Key 一起清空——它要从手机上的 Bark
App 里重新抄，推送地址也可能是自建的服务器。按用户的决定（12），重置现在保留这两项；Bark 开关
和其他 Bark 字段（图标、点击行为、链接模板）照旧恢复默认。三种语言的确认框说的就是这个。
这个模块在 Node 里运行真实的 ``settings-manager.js``（沿用 R962 的环境）。
"""

from __future__ import annotations

import json
import unittest
from pathlib import Path
from typing import Any

from tests.test_settings_manager_backend_sync_queue_r452 import (
    _node_available,
    _run_node,
    _settings_manager_harness,
)

REPO_ROOT = Path(__file__).resolve().parents[1]
LOCALES = REPO_ROOT / "src" / "ai_intervention_agent" / "static" / "locales"

_PRELUDE = """
        const manager = new exported.SettingsManager();
        manager.settings = {
          ...manager.defaultSettings,
          barkEnabled: true,
          barkUrl: 'https://bark.example/push',
          barkDeviceKey: 'KEY-FROM-THE-PHONE',
          barkIcon: 'https://icons.example/me.png',
          barkAction: 'url',
          barkUrlTemplate: 'https://agent.example/?t={task_id}',
        };
        sandbox.confirm = () => true;
        manager.resetSettings();
        await sandbox.__flushMicrotasks(6);
        const posted = sandbox.__fetchCalls.map((call) => call.body)[0];
        const stored = JSON.parse(sandbox.__localStorageWrites.slice(-1)[0].value);
        const defaults = manager.defaultSettings;
"""


def _run(case_js: str) -> Any:
    return json.loads(_run_node(_settings_manager_harness(_PRELUDE + case_js)))


@unittest.skipUnless(_node_available(), "node runtime unavailable")
class TestTheResetKeepsTheBarkKeyAndUrl(unittest.TestCase):
    def test_the_key_and_the_url_are_posted_and_stored_as_they_were(self) -> None:
        out = _run(
            "process.stdout.write(JSON.stringify({"
            " posted: [posted.barkDeviceKey, posted.barkUrl],"
            " stored: [stored.barkDeviceKey, stored.barkUrl] }));"
        )
        kept = ["KEY-FROM-THE-PHONE", "https://bark.example/push"]
        self.assertEqual(out, {"posted": kept, "stored": kept})

    def test_the_rest_of_bark_goes_back_to_its_defaults(self) -> None:
        out = _run(
            "process.stdout.write(JSON.stringify({"
            " posted: [posted.barkEnabled, posted.barkIcon, posted.barkAction, posted.barkUrlTemplate],"
            " defaults: [defaults.barkEnabled, defaults.barkIcon, defaults.barkAction, defaults.barkUrlTemplate] }));"
        )
        self.assertEqual(out["posted"], out["defaults"])
        self.assertIs(out["posted"][0], False)


class TestTheConfirmationSaysSo(unittest.TestCase):
    def test_every_language_names_what_is_kept(self) -> None:
        for locale, key, url, kept in (
            ("en", "Device Key", "Push URL", "kept"),
            ("zh-CN", "设备 Key", "推送地址", "保留"),
            ("zh-TW", "裝置 Key", "推送地址", "保留"),
        ):
            data = json.loads((LOCALES / f"{locale}.json").read_text("utf-8"))
            text = data["settings"]["resetConfirm"]
            labels = data["settings"]
            with self.subTest(locale=locale):
                self.assertIn(key, text)
                self.assertIn(url, text)
                self.assertIn(kept, text)
                self.assertNotIn("cleared" if locale == "en" else "清空", text)
                self.assertEqual(labels["barkDeviceKey"], key)
                self.assertEqual(labels["barkUrl"], url)


if __name__ == "__main__":
    unittest.main()

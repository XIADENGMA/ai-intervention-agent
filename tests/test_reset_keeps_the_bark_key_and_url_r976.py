"""“重置设置”须保留 Bark 设备 Key 和推送地址。

重置会把其余配置恢复默认；设备 Key 需从手机 App 重抄，推送地址也可能是自建实例，
故这两项保留。Bark 开关及其他 Bark 字段仍恢复默认；确认框文案一致。

在 Node 里运行真实的 ``settings-manager.js``。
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

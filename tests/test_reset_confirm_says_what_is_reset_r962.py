"""“重置设置”确认框文案必须与实际重置行为一致。

重置会通过 ``/api/update-notification-config`` 同步到服务端及其它客户端。确认框说明
Bark、设备 Key、推送地址、反馈配置与自定义提示音各自会怎样。测试在 Node 里运行
``settings-manager.js``。
"""

from __future__ import annotations

import json
import re
import unittest
from pathlib import Path
from typing import Any

from tests.test_settings_manager_backend_sync_queue_r452 import (
    _node_available,
    _run_node,
    _settings_manager_harness,
)

REPO_ROOT = Path(__file__).resolve().parents[1]
STATIC = REPO_ROOT / "src" / "ai_intervention_agent" / "static"
SETTINGS_MANAGER_JS = STATIC / "js" / "settings-manager.js"

# locale -> (server, other windows, Bark key, feedback kept, custom sound, words that claim "local")
CLAIMS = {
    "en": (
        "server",
        "VS Code panel",
        "Device Key",
        ("auto-resubmit countdown", "resubmit prompt", "feedback suffix"),
        "custom sound",
        ("local",),
    ),
    "zh-CN": (
        "服务端",
        "VS Code 面板",
        "设备 Key",
        ("自动重调倒计时", "重调提示语", "反馈后缀"),
        "自定义提示音",
        ("本地",),
    ),
    "zh-TW": (
        "伺服器",
        "VS Code 面板",
        "裝置 Key",
        ("自動重新調用倒數計時", "重新調用提示語", "回饋後綴"),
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

    def test_the_fallback_in_the_script_is_the_english_text(self) -> None:
        source = SETTINGS_MANAGER_JS.read_text("utf-8")
        match = re.search(
            r'_tl\(\s*"settings\.resetConfirm",\s*"((?:[^"\\]|\\.)*)"', source
        )
        self.assertIsNotNone(match)
        assert match is not None
        self.assertEqual(json.loads(f'"{match.group(1)}"'), _confirm_text("en"))


_PRELUDE = """
        const manager = new exported.SettingsManager();
        manager.settings = {
          ...manager.defaultSettings,
          barkEnabled: true,
          barkDeviceKey: 'KEY-FROM-THE-PHONE',
          barkUrl: 'https://bark.example/push',
          soundVolume: 10,
        };
        let soundsCleared = 0;
        sandbox.notificationManager.clearCustomSound = () => {
          soundsCleared += 1;
          return Promise.resolve({ success: true });
        };
        function outcome() {
          return {
            posts: sandbox.__fetchCalls.map((call) => ({ url: call.url, body: call.body })),
            stored: sandbox.__localStorageWrites.map((write) => JSON.parse(write.value)),
            soundsCleared,
          };
        }
"""


def _run(case_js: str) -> Any:
    return json.loads(_run_node(_settings_manager_harness(_PRELUDE + case_js)))


@unittest.skipUnless(_node_available(), "node runtime unavailable")
class TestWhatTheButtonDoes(unittest.TestCase):
    def test_a_confirmed_reset_sends_the_defaults_to_the_server(self) -> None:
        out = _run(
            """
            const asked = [];
            sandbox.confirm = (message) => { asked.push(message); return true; };
            manager.resetSettings();
            await sandbox.__flushMicrotasks(6);
            process.stdout.write(JSON.stringify({ ...outcome(), asked }));
            """
        )
        self.assertEqual(out["asked"], [_confirm_text("en")])
        self.assertEqual(
            [post["url"] for post in out["posts"]], ["/api/update-notification-config"]
        )
        body = out["posts"][0]["body"]
        self.assertIs(body["barkEnabled"], False)
        # Reset keeps the Device Key and push URL
        self.assertEqual(body["barkDeviceKey"], "KEY-FROM-THE-PHONE")
        self.assertEqual(body["soundVolume"], 80)
        for feedback_key in ("frontend_countdown", "resubmit_prompt", "prompt_suffix"):
            self.assertNotIn(feedback_key, body)
        self.assertEqual(out["stored"][-1]["barkDeviceKey"], "KEY-FROM-THE-PHONE")
        self.assertEqual(out["soundsCleared"], 1)

    def test_a_cancelled_reset_changes_nothing(self) -> None:
        out = _run(
            """
            sandbox.confirm = () => false;
            manager.resetSettings();
            await sandbox.__flushMicrotasks(6);
            process.stdout.write(JSON.stringify({ ...outcome(), key: manager.settings.barkDeviceKey }));
            """
        )
        self.assertEqual(
            out,
            {
                "posts": [],
                "stored": [],
                "soundsCleared": 0,
                "key": "KEY-FROM-THE-PHONE",
            },
        )


if __name__ == "__main__":
    unittest.main()

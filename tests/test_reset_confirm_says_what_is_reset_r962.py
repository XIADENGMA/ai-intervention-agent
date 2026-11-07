"""R962 回归护栏：页面设置里“重置设置”的确认框说的就是这个按钮真正做的事。

背景：确认框写着“确定要把所有**本地**通知设置恢复为默认值吗？……（服务端保存的反馈配置
不受影响）”。可通知设置早就存在服务端了：页面打开时先读 ``/api/get-notification-config``，
``localStorage`` 只在读不到时兜底；``resetSettings`` 把默认值写进浏览器之后调用
``applySettings()``，默认 ``syncBackend = true``，于是把整份默认值 POST 到
``/api/update-notification-config``。服务端写进配置文件、通过 SSE 广播 ``config_changed``，
其它浏览器和 VS Code 面板都跟着变，Bark 被关掉，设备 Key 被清空（要从手机上重新拿）。
只有自定义提示音是真的存在本浏览器里的。

现在三种语言的确认框都说：这些设置保存在服务端，改动会同步到其他浏览器和 VS Code 面板；
R976（用户的决定 12）起重置保留 Bark 的设备 Key 和推送地址，确认框随之改说“Bark 会被关闭，
但设备 Key 和推送地址会保留”；反馈配置（自动重调倒计时、重调提示语、反馈后缀）保持不变；
这个浏览器的自定义提示音会被移除。``settings-manager.js`` 里的英文兜底文案相同。这个模块
把这些话和真实的 ``settings-manager.js`` 绑在一起（在 Node 里运行，只替换 fetch 等外部依赖）。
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
        # R976: the Device Key and the push URL survive the reset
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

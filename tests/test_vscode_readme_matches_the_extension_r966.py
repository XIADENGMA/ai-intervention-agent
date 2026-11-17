"""VS Code 扩展 README 必须与 ``package.json`` 贡献点和面板实际 UI 一致。

README 曾称 Web/声音/系统/Bark 都在面板设置里维护；面板只有总开关、macOS 原生与 Bark，
其余渠道在 Web UI 或 ``config.toml``。双语 README 应列出每个 ``contributes.configuration``
项，并说明各通知渠道在哪里配置。
"""

from __future__ import annotations

import json
import re
import unittest
from pathlib import Path

REPO_ROOT = Path(__file__).resolve().parents[1]
VSCODE = REPO_ROOT / "packages" / "vscode"
CASES = (("README.md", "en"), ("README.zh-CN.md", "zh-CN"))


def _settings_section(text: str) -> str:
    start = re.search(r"^## (Settings|设置|配置)\s*$", text, re.M)
    assert start is not None
    end = text.find("\n## ", start.end())
    return text[start.end() : end if end != -1 else len(text)]


def _declared_settings() -> list[str]:
    package = json.loads((VSCODE / "package.json").read_text("utf-8"))
    return list(package["contributes"]["configuration"]["properties"])


def _panel_labels(locale: str) -> dict[str, str]:
    settings = json.loads((VSCODE / "locales" / f"{locale}.json").read_text("utf-8"))[
        "settings"
    ]
    return {
        "enabled": settings["enabled"],
        "macosNative": settings["macosNative"],
    }


def _notification_note(section: str) -> str:
    return next(
        line
        for line in section.splitlines()
        if line.startswith("> ") and "settings.json" in line
    )


class TestTheReadmeListsWhatTheExtensionDeclares(unittest.TestCase):
    def test_every_declared_setting_is_listed(self) -> None:
        declared = _declared_settings()
        for name, _locale in CASES:
            section = _settings_section((VSCODE / name).read_text("utf-8"))
            listed = re.findall(r"^- `(ai-intervention-agent\.[^`]+)`", section, re.M)
            with self.subTest(readme=name):
                self.assertEqual(sorted(listed), sorted(declared))


class TestTheNotificationNoteNamesWhatThePanelHas(unittest.TestCase):
    def test_the_panel_switches_are_named_as_on_screen(self) -> None:
        for name, locale in CASES:
            note = _notification_note(
                _settings_section((VSCODE / name).read_text("utf-8"))
            )
            labels = _panel_labels(locale)
            with self.subTest(readme=name):
                self.assertIn(f"**{labels['enabled']}**", note)
                self.assertIn(f"**{labels['macosNative']}**", note)
                self.assertIn("Bark", note)
                self.assertIn("system_enabled", note)
                self.assertIn("config.toml", note)

    def test_the_panel_is_not_said_to_hold_the_web_sound_and_system_switches(
        self,
    ) -> None:
        for name, _locale in CASES:
            note = _notification_note(
                _settings_section((VSCODE / name).read_text("utf-8"))
            )
            with self.subTest(readme=name):
                self.assertNotIn("Web / sound / system", note)
                self.assertNotIn("Web / 声音 / 系统", note)

    def test_the_panel_really_has_no_web_or_sound_switch(self) -> None:
        markup = (VSCODE / "webview.ts").read_text("utf-8")
        self.assertIn('id="notifyEnabled"', markup)
        self.assertIn('id="notifyMacOSNativeEnabled"', markup)
        self.assertIn('id="notifyBarkEnabled"', markup)
        for missing in (
            "notifyWebEnabled",
            "notifySoundEnabled",
            "notifySystemEnabled",
        ):
            self.assertNotIn(missing, markup)


if __name__ == "__main__":
    unittest.main()

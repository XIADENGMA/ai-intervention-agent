"""扩展 README 写的 macOS 通知应用名须与 ``terminal-notifier.app`` 的 Info.plist 一致。

默认路径用捆绑的 notifier（无 ``-sender``），系统设置里显示 “AI Intervention Agent”。
仅当 notifier 不可用、退回 ``osascript`` 时才尝试把横幅归到编辑器。
"""

from __future__ import annotations

import plistlib
import re
import unittest
from pathlib import Path

REPO_ROOT = Path(__file__).resolve().parents[1]
VSCODE = REPO_ROOT / "packages" / "vscode"
INFO_PLIST = (
    VSCODE
    / "vendor"
    / "terminal-notifier"
    / "terminal-notifier.app"
    / "Contents"
    / "Info.plist"
)
PROVIDERS = VSCODE / "notification-providers.ts"
CASES = (
    ("README.md", "## macOS native notifications"),
    ("README.zh-CN.md", "## macOS 原生通知"),
)


def _notifier_name() -> str:
    with INFO_PLIST.open("rb") as fh:
        return str(plistlib.load(fh)["CFBundleName"])


def _section(name: str, heading: str) -> str:
    text = (VSCODE / name).read_text("utf-8")
    start = text.index(heading)
    end = text.find("\n## ", start + len(heading))
    return text[start : end if end != -1 else len(text)]


class TestTheReadmeNamesTheNotifier(unittest.TestCase):
    def test_the_section_names_the_bundled_notifier_by_its_bundle_name(self) -> None:
        name = _notifier_name()
        for readme, heading in CASES:
            section = _section(readme, heading)
            with self.subTest(readme=readme):
                self.assertGreaterEqual(section.count(f"**{name}**"), 2)

    def test_the_system_settings_step_looks_for_the_notifier_first(self) -> None:
        name = _notifier_name()
        for readme, heading in CASES:
            section = _section(readme, heading)
            step = next(line for line in section.splitlines() if line.startswith("2. "))
            with self.subTest(readme=readme):
                self.assertTrue(
                    step.startswith(("2. Find **", "2. 在应用列表中找到 **"))
                )
                self.assertLess(step.index(f"**{name}**"), step.index("**Cursor**"))
                self.assertIn("osascript", step)


class TestTheProviderTakesThatRoute(unittest.TestCase):
    @classmethod
    def setUpClass(cls) -> None:
        cls.source = PROVIDERS.read_text("utf-8")

    def test_the_notifier_runs_first_and_a_click_activates_the_editor(self) -> None:
        source = self.source
        self.assertIn("'-activate', bundleId", source)
        self.assertNotIn("'-sender'", source)
        notifier = source.index("execFileAsyncWithOutput(tnBin, args")
        fallback = source.index("this._appleScriptProvider.send(event)")
        self.assertLess(notifier, fallback)

    def test_the_fallback_tries_to_attribute_the_banner_to_the_editor(self) -> None:
        self.assertRegex(
            self.source, r"env:\s*\{\s*__CFBundleIdentifier:\s*bundleId\s*\}"
        )

    def test_the_bundle_is_the_notifier_of_this_project(self) -> None:
        with INFO_PLIST.open("rb") as fh:
            info = plistlib.load(fh)
        self.assertEqual(
            info["CFBundleIdentifier"], "com.xiadengma.aiinterventionagent.notifier"
        )
        self.assertTrue(re.fullmatch(r"[\w .-]+", info["CFBundleName"]))


if __name__ == "__main__":
    unittest.main()

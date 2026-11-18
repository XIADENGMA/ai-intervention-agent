"""Settings 面板「常用快捷键」下须有 ``settings.shortcutsFullHelpHint`` 提示。

提示引导用户按 ``Ctrl+/``（macOS 为 ``Cmd+/``）打开完整快捷键说明（cheatsheet）。

锁住：i18n 中英 key 存在且非空；``web_ui.html`` 用 ``data-i18n`` 引用；文案含快捷键
绑定；英文说 “all shortcuts” 而非 console，并说明 ``?`` 只在输入框外可用。
"""

from __future__ import annotations

import json
import re
import unittest
from pathlib import Path

REPO_ROOT = Path(__file__).resolve().parent.parent
LOCALES_DIR = REPO_ROOT / "src" / "ai_intervention_agent" / "static" / "locales"
WEB_UI_HTML = REPO_ROOT / "src" / "ai_intervention_agent" / "templates" / "web_ui.html"

I18N_KEY = "settings.shortcutsFullHelpHint"


def _load_locale(name: str) -> dict[str, object]:
    raw = (LOCALES_DIR / name).read_text(encoding="utf-8")
    obj = json.loads(raw)
    if not isinstance(obj, dict):
        raise AssertionError(f"{name}: locale root must be a JSON object")
    return obj


def _nested_get(obj: dict, dotted_key: str) -> object:
    parts = dotted_key.split(".")
    cur: object = obj
    for p in parts:
        if not isinstance(cur, dict) or p not in cur:
            return None
        cur = cur[p]
    return cur


class TestI18nKeyPresent(unittest.TestCase):
    """1. The hint key exists in both EN and zh-CN locales."""

    def test_en_locale_has_key_with_nonempty_value(self) -> None:
        en = _load_locale("en.json")
        value = _nested_get(en, I18N_KEY)
        self.assertIsInstance(
            value,
            str,
            f"en.json missing string value for `{I18N_KEY}`",
        )
        assert isinstance(value, str)
        self.assertGreater(
            len(value.strip()),
            10,
            f"en.json `{I18N_KEY}` is suspiciously short: {value!r}",
        )

    def test_zh_locale_has_key_with_nonempty_value(self) -> None:
        zh = _load_locale("zh-CN.json")
        value = _nested_get(zh, I18N_KEY)
        self.assertIsInstance(
            value,
            str,
            f"zh-CN.json missing string value for `{I18N_KEY}`",
        )
        assert isinstance(value, str)
        self.assertGreater(
            len(value.strip()),
            10,
            f"zh-CN.json `{I18N_KEY}` is suspiciously short: {value!r}",
        )


class TestHtmlReferencesKey(unittest.TestCase):
    """2. web_ui.html must render the hint via the i18n key."""

    def test_html_has_data_i18n_attribute(self) -> None:
        html = WEB_UI_HTML.read_text(encoding="utf-8")
        # Match data-i18n="settings.shortcutsFullHelpHint" anywhere
        # (quoting style flexibility: " or ' both OK).
        pattern = re.compile(
            r"""data-i18n\s*=\s*["']settings\.shortcutsFullHelpHint["']""",
        )
        self.assertRegex(
            html,
            pattern,
            (
                "web_ui.html missing data-i18n attribute referencing "
                f"`{I18N_KEY}`. The settings panel will not render the "
                "discoverability hint for keyboard shortcuts."
            ),
        )


class TestShortcutBindingMentioned(unittest.TestCase):
    """3. The hint must call out the actual shortcut binding (Ctrl+/)."""

    def test_en_hint_mentions_ctrl_slash(self) -> None:
        en = _load_locale("en.json")
        value = _nested_get(en, I18N_KEY)
        assert isinstance(value, str)
        self.assertIn(
            "Ctrl+/",
            value,
            (
                f"en.json `{I18N_KEY}` does not mention the actual "
                "shortcut binding `Ctrl+/`. The hint must tell users "
                "which keys to press."
            ),
        )

    def test_zh_hint_mentions_one_of_ctrl_or_cmd_slash(self) -> None:
        zh = _load_locale("zh-CN.json")
        value = _nested_get(zh, I18N_KEY)
        assert isinstance(value, str)
        self.assertTrue(
            "Ctrl+/" in value or "Cmd+/" in value,
            (
                f"zh-CN.json `{I18N_KEY}` mentions neither `Ctrl+/` "
                f"nor `Cmd+/`. Current value: {value!r}. The hint "
                "must tell users which keys to press."
            ),
        )


class TestOutputLocationMentioned(unittest.TestCase):
    """Hint text must describe opening the cheatsheet (not the browser console).

    Ctrl+/ works in text fields; ``?`` remains for outside fields.
    """

    def test_en_hint_names_the_cheatsheet_not_the_console(self) -> None:
        en = _load_locale("en.json")
        value = _nested_get(en, I18N_KEY)
        assert isinstance(value, str)
        self.assertIn("more shortcuts", value.lower())
        self.assertNotIn("console", value.lower())
        self.assertIn("text box", value.lower())

    def test_zh_hint_names_the_cheatsheet_not_the_console(self) -> None:
        for name in ("zh-CN.json", "zh-TW.json"):
            with self.subTest(locale=name):
                value = _nested_get(_load_locale(name), I18N_KEY)
                assert isinstance(value, str)
                self.assertIn(
                    "更多快捷鍵" if name == "zh-TW.json" else "更多快捷键", value
                )
                self.assertNotIn("控制台", value)
                self.assertIn("輸入框" if name == "zh-TW.json" else "输入框", value)


if __name__ == "__main__":
    unittest.main()

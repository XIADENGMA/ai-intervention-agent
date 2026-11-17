"""``shortcuts.notifyBody`` must list every binding shown in ``keyboard-shortcuts.js``.

``showHelp()`` (Ctrl+/ / Cmd+/) logs a full table and sends a notification; the body is
often the only visible hint. Locales must mention each binding, point at the console for
the full table, keep ``{{mod}}``, stay under ~250 chars, and ``showHelp`` must still call
``sendNotification`` with ``t('shortcuts.notifyBody', { mod })``.
"""

from __future__ import annotations

import json
import unittest
from pathlib import Path

REPO_ROOT = Path(__file__).resolve().parent.parent
LOCALES_DIR = REPO_ROOT / "src" / "ai_intervention_agent" / "static" / "locales"
KEYBOARD_JS = (
    REPO_ROOT
    / "src"
    / "ai_intervention_agent"
    / "static"
    / "js"
    / "keyboard-shortcuts.js"
)


def _load_locale(name: str) -> dict:
    return json.loads((LOCALES_DIR / name).read_text(encoding="utf-8"))


def _get_notify_body(locale: dict) -> str:
    shortcuts = locale.get("shortcuts") or {}
    value = shortcuts.get("notifyBody", "")
    return str(value) if isinstance(value, str) else ""


# All seven shortcut bindings registered in keyboard-shortcuts.js.
# Each tuple is (substring_to_check, friendly_name_for_error_message).
# The substring is a fragment the body MUST contain to count as
# "this binding is mentioned". Chosen to match both EN
# and zh-CN bodies (the bindings themselves are language-neutral).
_REQUIRED_BINDINGS = (
    ("Enter", "submit / Ctrl+Enter"),
    (",", "settings / Ctrl+,"),
    ("/", "help / Ctrl+/"),
    ("T", "toggle theme / T"),
    ("[", "previous task / ["),
    ("]", "next task / ]"),
    ("Esc", "close modal / Esc"),
)

# Reasonable upper bound for notification body length. Most modern
# notification widgets render up to ~250–500 chars but truncate
# anything longer. Keep well under to leave room for the `{{mod}}`
# substitution (≤ 4 chars for "Ctrl" / "⌘").
_MAX_BODY_LENGTH = 250


class TestBodyExists(unittest.TestCase):
    def test_en_body_non_empty(self) -> None:
        body = _get_notify_body(_load_locale("en.json"))
        self.assertTrue(
            body.strip(),
            "en.json shortcuts.notifyBody is empty; with notifications on and DevTools closed the body is the only visible cue.",
        )

    def test_zh_body_non_empty(self) -> None:
        body = _get_notify_body(_load_locale("zh-CN.json"))
        self.assertTrue(body.strip(), "zh-CN.json shortcuts.notifyBody is empty.")


class TestBodyMentionsEveryBinding(unittest.TestCase):
    def test_en_body_covers_all_bindings(self) -> None:
        body = _get_notify_body(_load_locale("en.json"))
        missing = [name for substr, name in _REQUIRED_BINDINGS if substr not in body]
        self.assertEqual(
            missing,
            [],
            (
                "en.json shortcuts.notifyBody does not mention "
                f"these registered bindings: {missing}. A shorter body "
                f"that omits bindings was the regression this test "
                f"guards against."
            ),
        )

    def test_zh_body_covers_all_bindings(self) -> None:
        body = _get_notify_body(_load_locale("zh-CN.json"))
        missing = [name for substr, name in _REQUIRED_BINDINGS if substr not in body]
        self.assertEqual(missing, [])


class TestBodyMentionsConsole(unittest.TestCase):
    def test_en_body_mentions_console(self) -> None:
        body = _get_notify_body(_load_locale("en.json")).lower()
        self.assertIn(
            "console",
            body,
            (
                "en.json shortcuts.notifyBody should mention "
                "'console' so users know where the full 8-line "
                "help table is — without this the notification "
                "feels like 'these are the only shortcuts'."
            ),
        )

    def test_zh_body_mentions_console_or_devtools(self) -> None:
        body = _get_notify_body(_load_locale("zh-CN.json"))
        self.assertTrue(
            "控制台" in body or "console" in body.lower(),
            (
                "zh-CN.json shortcuts.notifyBody should mention "
                "'控制台' or 'console' so users know where the full help "
                "table is."
            ),
        )


class TestBodyLengthSane(unittest.TestCase):
    def test_en_body_under_max_length(self) -> None:
        body = _get_notify_body(_load_locale("en.json"))
        self.assertLessEqual(
            len(body),
            _MAX_BODY_LENGTH,
            (
                f"en.json shortcuts.notifyBody length {len(body)} "
                f"exceeds {_MAX_BODY_LENGTH} chars — many OS "
                "notification widgets truncate beyond that point."
            ),
        )

    def test_zh_body_under_max_length(self) -> None:
        body = _get_notify_body(_load_locale("zh-CN.json"))
        self.assertLessEqual(len(body), _MAX_BODY_LENGTH)


class TestModPlaceholderPreserved(unittest.TestCase):
    def test_en_body_keeps_mod_placeholder(self) -> None:
        body = _get_notify_body(_load_locale("en.json"))
        self.assertIn(
            "{{mod}}",
            body,
            (
                "en.json shortcuts.notifyBody must keep the "
                "`{{mod}}` placeholder — keyboard-shortcuts.js "
                "passes `mod` ('Ctrl' / '⌘') as the substitution "
                "parameter, and a hardcoded 'Ctrl' would read "
                "weirdly on macOS."
            ),
        )

    def test_zh_body_keeps_mod_placeholder(self) -> None:
        body = _get_notify_body(_load_locale("zh-CN.json"))
        self.assertIn("{{mod}}", body)


class TestKeyboardJsStillCallsSendNotification(unittest.TestCase):
    """Without this, the body changes here would be invisible
    because showHelp() stopped invoking the notification path."""

    def test_show_help_invokes_send_notification_with_notify_body(self) -> None:
        source = KEYBOARD_JS.read_text(encoding="utf-8")
        self.assertIn(
            "sendNotification(",
            source,
            "keyboard-shortcuts.js showHelp() no longer calls sendNotification.",
        )
        self.assertIn(
            "shortcuts.notifyBody",
            source,
            "keyboard-shortcuts.js showHelp() no longer references shortcuts.notifyBody.",
        )
        self.assertIn(
            "showHelp",
            source,
            "keyboard-shortcuts.js no longer defines showHelp().",
        )


if __name__ == "__main__":
    unittest.main()

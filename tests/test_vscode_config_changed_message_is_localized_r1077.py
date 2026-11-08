"""R1077: the VS Code host tells its user, in the user's language, that the configuration file changed.

``config_changed`` is the event the Web UI puts on its event stream when ``config.toml`` changes.  The
browser page turns it into a toast and translates it (``status.configChangedReload``); the extension host
turns it into a message in the status bar for six seconds.  What the host showed was the ``hint`` the
server sends along, ``"Configuration file changed. Reload the page to see the latest values."``: English
whatever the language of the user, and written for the browser page, where there is a page to reload.
Every other text the host puts in front of its user goes through ``hostT`` (the status bar's own texts) or
``vscode.l10n.t`` (the rest); this one was the exception.

Now the host shows ``statusBar.configChanged`` from its locale files (``en``, ``zh-CN``, ``zh-TW``), in
the language it has once the language of the server is known: the file that changed may be the one that
sets the language, so the message waits for the language sync that the event starts, which the provider
bounds at one second and which never blocks the message when it fails.  The server's hint is not shown.

The behaviour is played in a real VS Code extension host by
``packages/vscode/test/host-config-changed-message.test.js``; this module pins what is not visible from
there: the source no longer carries an English sentence for it, no status bar message of the host is
written as a literal, and the text exists in every host locale.

Pattern: A (documentation of the behaviour in the locale files vs. the code) + extension-host runtime.
"""

from __future__ import annotations

import json
import re
from pathlib import Path

import pytest

REPO_ROOT = Path(__file__).resolve().parent.parent
EXTENSION_TS = REPO_ROOT / "packages" / "vscode" / "extension.ts"
LOCALES = REPO_ROOT / "packages" / "vscode" / "locales"
MOCHA_TEST = (
    REPO_ROOT / "packages" / "vscode" / "test" / "host-config-changed-message.test.js"
)

HOST_LOCALES = ("en", "zh-CN", "zh-TW")
CJK = re.compile(r"[\u4e00-\u9fff]")


def _source() -> str:
    return EXTENSION_TS.read_text(encoding="utf-8")


def _block_after(text: str, opener: str) -> str:
    """The text between the brace that ends ``opener`` and its matching closing brace."""
    start = text.index(opener)
    start = text.index("{", start + len(opener) - 1) + 1
    depth = 1
    for index in range(start, len(text)):
        char = text[index]
        if char == "{":
            depth += 1
        elif char == "}":
            depth -= 1
            if depth == 0:
                return text[start:index]
    raise AssertionError(f"the block of {opener!r} is not balanced")


def _config_changed_branch() -> str:
    """The code of the branch, without its comments (they explain why the hint is not used, and say so)."""
    branch = _block_after(_source(), 'if (evType === "config_changed") {')
    return "\n".join(
        line for line in branch.splitlines() if not line.lstrip().startswith("//")
    )


def _call_arguments(text: str, callee: str) -> list[str]:
    """The argument text of every ``callee(...)`` in ``text`` (balanced parentheses, templates included)."""
    found: list[str] = []
    for match in re.finditer(re.escape(callee) + r"\(", text):
        depth = 1
        start = match.end()
        for index in range(start, len(text)):
            if text[index] == "(":
                depth += 1
            elif text[index] == ")":
                depth -= 1
                if depth == 0:
                    found.append(text[start:index])
                    break
    return found


def _statusbar(name: str) -> dict[str, str]:
    data = json.loads((LOCALES / f"{name}.json").read_text(encoding="utf-8"))
    return data["statusBar"]


class TestTheHostSaysItInItsOwnLanguage:
    def test_the_message_is_the_locale_text_of_the_host(self) -> None:
        branch = _config_changed_branch()
        assert 'hostT("statusBar.configChanged")' in branch
        assert "setStatusBarMessage(" in branch

    def test_the_hint_of_the_server_is_not_read_any_more(self) -> None:
        branch = _config_changed_branch()
        assert "hint" not in branch
        assert "JSON.parse" not in branch

    def test_no_english_sentence_is_left_in_the_branch(self) -> None:
        branch = _config_changed_branch()
        assert not re.search(r"configuration file changed", branch, re.I)

    def test_every_status_bar_message_of_the_host_goes_through_a_locale(self) -> None:
        calls = _call_arguments(_source(), "setStatusBarMessage")
        assert calls, "the host no longer writes a status bar message"
        for arguments in calls:
            assert "hostT(" in arguments or "l10n.t(" in arguments, arguments

    def test_the_scan_sees_a_message_written_as_a_literal(self) -> None:
        sample = (
            'vscode.window.setStatusBarMessage(`$(sync) ${hostT("statusBar.x")}`, 6000);'
            'vscode.window.setStatusBarMessage("Saved", 3000);'
        )
        calls = _call_arguments(sample, "setStatusBarMessage")
        assert len(calls) == 2
        assert "hostT(" in calls[0]
        assert "hostT(" not in calls[1] and "l10n.t(" not in calls[1]


class TestTheTextIsInEveryHostLocale:
    @pytest.mark.parametrize("name", HOST_LOCALES)
    def test_the_locale_has_the_text(self, name: str) -> None:
        text = _statusbar(name).get("configChanged")
        assert isinstance(text, str) and text.strip(), name

    def test_the_english_text_names_the_product_and_does_not_send_anyone_to_a_page(
        self,
    ) -> None:
        text = _statusbar("en")["configChanged"]
        assert text.startswith("AI Intervention Agent")
        assert "reload" not in text.lower()
        assert "page" not in text.lower()

    @pytest.mark.parametrize("name", ["zh-CN", "zh-TW"])
    def test_the_chinese_texts_are_chinese(self, name: str) -> None:
        text = _statusbar(name)["configChanged"]
        assert CJK.search(text), text
        assert text.startswith("AI Intervention Agent"), text

    def test_the_three_texts_differ(self) -> None:
        texts = {_statusbar(name)["configChanged"] for name in HOST_LOCALES}
        assert len(texts) == 3, texts


class TestTheTestsThatPlayItInAnExtensionHost:
    TITLES = (
        "the status bar says in {name} that the configuration file changed, for six seconds",
        "the three languages say it in three different ways",
        "the hint the server sends is not what the status bar shows",
        "an event without a readable body is announced all the same",
        "the message is in the language the change left the host with, not the one it had before",
        "the message is shown when the language of the server cannot be found out",
        "every event is announced once",
    )

    def test_each_scenario_is_still_played(self) -> None:
        text = MOCHA_TEST.read_text(encoding="utf-8")
        for title in self.TITLES:
            if "{name}" in title:
                assert "test(`" + title.replace("{name}", "${name}") + "`" in text, (
                    title
                )
            else:
                assert f"test('{title}'" in text, title

    def test_each_language_of_the_host_is_played(self) -> None:
        text = MOCHA_TEST.read_text(encoding="utf-8")
        for pair in ("['en', 'en']", "['zh-CN', 'zh-cn']", "['zh-TW', 'zh-tw']"):
            assert pair in text, pair

"""R1078: the extension README says in which windows, and when, the extension announces a request.

``package.json`` lists three activation events: the first time the extension's view is shown
(``onView:aiInterventionAgent.feedbackView``) and the two commands (``onCommand:...openPanel``,
``onCommand:...openSettings``).  Nothing starts the extension by itself (no ``*``, no
``onStartupFinished``), so in a window where its view has not been shown and none of its commands has run,
nothing of the extension is running: no poll, no stream, no toast, no banner.  The README said that a new
request "is announced by a regular VS Code notification" and never said under which condition, and it did not
say what happens with several windows: each window whose extension is running announces by itself (the
status poll and the notification state live inside ``activate()``, per window), so a request gives one toast,
and on macOS one banner, per window.  It did not mention either that a request announced by a macOS banner
while the window is not in front opens the panel when the window comes back within 30 seconds
(``_armRevealPanelOnNextFocus``).

Both READMEs now have a paragraph, "Which windows announce, and when".  What this module pins is what that
paragraph states and can go stale:

* it says the extension starts only on demand exactly while the manifest has no activation event other than
  the view and commands (adding ``onStartupFinished`` has to change the paragraph, and the other way round);
* it names the view container and every command that starts the extension, by the titles the manifest gives
  them in that language;
* the 30 seconds it gives are the ones the code uses;
* it says every window announces on its own, and nothing in the extension's sources keeps state that windows
  share (``globalState``, ``globalStorageUri``), which is what would let one window hold another back.

Pattern: A (documentation vs. manifest and code).
"""

from __future__ import annotations

import json
import re
from pathlib import Path

import pytest

REPO_ROOT = Path(__file__).resolve().parent.parent
VSCODE = REPO_ROOT / "packages" / "vscode"
PAGES = {
    "en": VSCODE / "README.md",
    "zh-CN": VSCODE / "README.zh-CN.md",
}
NLS = {
    "en": VSCODE / "package.nls.json",
    "zh-CN": VSCODE / "package.nls.zh-cn.json",
}
LEAD_IN = {
    "en": "**Which windows announce, and when.**",
    "zh-CN": "**哪些窗口会提醒，何时提醒。**",
}
ON_DEMAND = {
    "en": "only when something asks for it",
    "zh-CN": "只在有东西要用到它时",
}
ON_ITS_OWN = {
    "en": "on its own",
    "zh-CN": "各自提醒",
}
LANGUAGES = ["en", "zh-CN"]
# What windows could share: the stores of VS Code that outlive one window.
SHARED_STORES = ("globalState", "globalStorageUri")


def _manifest() -> dict:
    return json.loads((VSCODE / "package.json").read_text(encoding="utf-8"))


def _title(language: str, placeholder: str) -> str:
    """The title the manifest gives (``%key%``) in ``language``."""
    nls = json.loads(NLS[language].read_text(encoding="utf-8"))
    return nls[placeholder.strip("%")]


def _paragraph(language: str) -> str:
    text = PAGES[language].read_text(encoding="utf-8")
    lead_in = LEAD_IN[language]
    assert lead_in in text, f"{PAGES[language].name} lost the paragraph {lead_in!r}"
    start = text.index(lead_in)
    end = text.find("\n\n", start)
    return text[start : end if end != -1 else len(text)]


def _other_activation_events(events: list[str]) -> list[str]:
    """What starts the extension besides its view and its commands."""
    return [e for e in events if not e.startswith(("onView:", "onCommand:"))]


def _command_titles(language: str) -> list[str]:
    manifest = _manifest()
    commands = {c["command"]: c["title"] for c in manifest["contributes"]["commands"]}
    return [
        _title(language, commands[event.removeprefix("onCommand:")])
        for event in manifest["activationEvents"]
        if event.startswith("onCommand:")
    ]


def _seconds_given_by(source: str) -> int:
    """The time ``_armRevealPanelOnNextFocus`` leaves for coming back to the window, in seconds."""
    # The first match of the name is a call; the definition is the one with a typed parameter.
    method = source[source.index("_armRevealPanelOnNextFocus(event: ") :]
    found = re.search(r"Date\.now\(\) \+ (\d+)", method)
    assert found, "the code no longer gives the panel a time to open"
    return int(found.group(1)) // 1000


def _seconds_the_code_gives() -> int:
    return _seconds_given_by((VSCODE / "webview.ts").read_text(encoding="utf-8"))


def _sources_that_name(stores: tuple[str, ...]) -> list[str]:
    """The extension's own TypeScript files (not the generated ``.d.ts``) that mention one of ``stores``."""
    return sorted(
        path.name
        for path in VSCODE.glob("*.ts")
        if not path.name.endswith(".d.ts")
        and any(store in path.read_text(encoding="utf-8") for store in stores)
    )


class TestTheScannersTellTheDifference:
    def test_a_startup_event_is_not_on_demand(self) -> None:
        events = ["onView:x", "onCommand:y", "onStartupFinished", "*", "onUri"]
        assert _other_activation_events(events) == ["onStartupFinished", "*", "onUri"]

    def test_a_view_and_commands_are_on_demand(self) -> None:
        assert _other_activation_events(["onView:x", "onCommand:y"]) == []

    def test_the_source_scanner_finds_the_files_and_what_is_in_them(self) -> None:
        names = {path.name for path in VSCODE.glob("*.ts")}
        assert {"extension.ts", "webview.ts"} <= names
        assert _sources_that_name(("activate(",)) == ["extension.ts"]
        assert _sources_that_name(("a string that is in no file",)) == []

    def test_the_number_of_seconds_is_read_from_the_definition_not_a_call(self) -> None:
        source = (
            "this._armRevealPanelOnNextFocus(event);\n"
            "const other = Date.now() + 1000;\n"
            "  _armRevealPanelOnNextFocus(event: Record<string, unknown>): void {\n"
            "    this._revealPanelUntilMs = Date.now() + 45000;\n"
            "  }\n"
        )
        assert _seconds_given_by(source) == 45


class TestTheReadmeSaysWhenTheExtensionRuns:
    @pytest.mark.parametrize("language", LANGUAGES)
    def test_it_says_on_demand_exactly_while_nothing_else_starts_it(
        self, language: str
    ) -> None:
        others = _other_activation_events(_manifest()["activationEvents"])
        says_on_demand = ON_DEMAND[language] in _paragraph(language)
        assert says_on_demand == (not others), (
            f"{PAGES[language].name} and package.json disagree about whether the extension "
            f"starts by itself (other activation events: {others})"
        )

    @pytest.mark.parametrize("language", LANGUAGES)
    def test_it_names_every_command_that_starts_the_extension(
        self, language: str
    ) -> None:
        titles = _command_titles(language)
        assert len(titles) >= 2
        paragraph = _paragraph(language)
        for title in titles:
            assert title in paragraph, (language, title)

    @pytest.mark.parametrize("language", LANGUAGES)
    def test_it_names_the_view_that_starts_the_extension(self, language: str) -> None:
        container = _manifest()["contributes"]["viewsContainers"]["activitybar"][0]
        view_title = _title(language, container["title"])
        # The titles of the commands start with the name of the product, which is also the title of the
        # view: the view has to be named on its own.
        rest = _paragraph(language)
        for title in _command_titles(language):
            rest = rest.replace(title, "")
        assert view_title in rest, (
            f"{PAGES[language].name} does not name the view {view_title!r}"
        )

    @pytest.mark.parametrize("language", LANGUAGES)
    def test_the_seconds_it_gives_are_the_seconds_the_code_uses(
        self, language: str
    ) -> None:
        given = re.search(r"(\d+)\s*(?:seconds|秒)", _paragraph(language))
        assert given, (
            f"{PAGES[language].name} no longer says for how long the panel opens"
        )
        assert int(given.group(1)) == _seconds_the_code_gives()


class TestEveryWindowAnnouncesOnItsOwn:
    @pytest.mark.parametrize("language", LANGUAGES)
    def test_the_readme_says_so(self, language: str) -> None:
        assert ON_ITS_OWN[language] in _paragraph(language)

    def test_nothing_in_the_extension_keeps_state_that_windows_share(self) -> None:
        assert _sources_that_name(SHARED_STORES) == [], (
            "the README says every window announces on its own: a store shared between windows "
            "is what would change that, so the paragraph has to change with it"
        )

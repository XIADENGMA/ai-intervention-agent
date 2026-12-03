"""VS Code settings panel: all eleven Bark push options (same "More options" fold as the Web UI).

Runs ``webview-helpers.js``, ``webview-notify-core.js``, and ``webview-settings-ui.js`` in Node; reads
``webview.ts``, CSS, and locales; checks ``bark_options.py`` against the Web UI page.

(A) Option readers match Python and the Web UI page tests.
(B) Load, fill, save, normalize, and test-push behaviour in the real scripts.
(C) Markup, i18n, styles, and README fold naming match the Web UI.

After the cutover the Python product and the page scripts are gone. This file keeps the tests that read files that stay: the page template, the stylesheets, the locales, the guides and the VS Code panel.
"""

from __future__ import annotations

import json
import re
from pathlib import Path
from typing import Any

import pytest

from tests.test_bark_options_page_r1097 import _lookup

REPO_ROOT = Path(__file__).resolve().parents[1]
VSCODE = REPO_ROOT / "packages" / "vscode"
WEBVIEW_CSS = VSCODE / "webview.css"
PANEL_LOCALES = VSCODE / "locales"
CONFIGURATION_DOCS = (
    REPO_ROOT / "docs" / "configuration.md",
    REPO_ROOT / "docs" / "configuration.zh-CN.md",
)
READMES = (VSCODE / "README.md", VSCODE / "README.zh-CN.md")
FOLD_BULLET = re.compile(r'of the VS Code panel has a "([^"]+)" fold')


def _locale(directory: Path, name: str) -> dict[str, Any]:
    return json.loads((directory / f"{name}.json").read_text(encoding="utf-8"))


def _rules(selector: str) -> list[str]:
    """The bodies of the rules of ``webview.css`` whose selector list holds exactly ``selector``."""
    css = WEBVIEW_CSS.read_text(encoding="utf-8")
    css = re.sub(r"/\*.*?\*/", "", css, flags=re.S)
    bodies = []
    for head, body in re.findall(r"([^{}]+)\{([^{}]*)\}", css):
        wanted = [" ".join(part.split()) for part in head.split(",")]
        if selector in wanted:
            bodies.append(body)
    return bodies


def _declarations(selector: str) -> dict[str, str]:
    merged: dict[str, str] = {}
    for body in _rules(selector):
        for line in body.split(";"):
            if ":" in line:
                name, _, value = line.partition(":")
                merged[name.strip()] = " ".join(value.split())
    return merged


class TestTheStyle:
    def test_the_summary_is_a_row_the_pointer_and_the_keyboard_can_use(self) -> None:
        rule = _declarations(".settings-bark-options-summary")
        assert rule["cursor"] == "pointer"
        assert rule["display"] == "flex"
        assert rule["list-style"] == "none"

    def test_the_browser_marker_is_taken_off_and_one_arrow_is_drawn(self) -> None:
        marker = _declarations(".settings-bark-options-summary::-webkit-details-marker")
        assert marker["display"] == "none"
        arrow = _declarations(".settings-bark-options-summary::before")
        assert arrow["transform"] == "rotate(-45deg)"
        assert arrow["content"] == '""'
        opened = _declarations(
            ".settings-bark-options[open] > .settings-bark-options-summary::before"
        )
        assert opened["transform"] == "rotate(45deg)"

    def test_the_turn_of_the_arrow_has_no_transition_so_reduced_motion_has_nothing_to_cut(
        self,
    ) -> None:
        for selector in (
            ".settings-bark-options",
            ".settings-bark-options-summary",
            ".settings-bark-options-summary::before",
            ".settings-bark-options[open] > .settings-bark-options-summary::before",
        ):
            assert "transition" not in _declarations(selector), selector
            assert "animation" not in _declarations(selector), selector

    def test_the_summary_shows_a_focus_ring(self) -> None:
        ring = _declarations(".settings-bark-options-summary:focus-visible")
        assert "var(--vscode-focusBorder)" in ring["outline"]

    def test_a_fieldset_looks_like_a_caption_and_its_rows(self) -> None:
        group = _declarations(".settings-bark-group")
        assert group["border"] == "0"
        assert group["padding"] == "0"
        assert group["min-width"] == "0"
        assert group["display"] == "flex"
        assert group["flex-direction"] == "column"

    def test_the_legend_is_a_row_of_the_group_not_a_notch_in_its_border(self) -> None:
        legend = _declarations(".settings-bark-legend")
        assert legend["float"] == "left"

    def test_a_line_runs_between_two_groups(self) -> None:
        line = _declarations(".settings-bark-group + .settings-bark-group")
        assert "var(--vscode-panel-border)" in line["border-top"]

    def test_the_fields_inside_the_fold_are_not_cards_in_a_card(self) -> None:
        for selector in (
            ".settings-bark-options .settings-field",
            ".settings-bark-options .settings-toggle",
        ):
            flat = _declarations(selector)
            assert flat["border"] == "0", selector
            assert flat["padding"] == "0", selector
            assert flat["background"] == "none", selector

    def test_the_two_number_boxes_are_narrow(self) -> None:
        for selector in (
            ".settings-field input#notifyBarkVolume",
            ".settings-field input#notifyBarkTtl",
        ):
            assert _declarations(selector)["max-width"] == "140px", selector

    def test_the_fold_has_the_look_of_the_other_cards(self) -> None:
        fold = _declarations(".settings-bark-options")
        card = _declarations(".settings-field")
        assert fold["border"] == "1px solid rgba(127, 127, 127, 0.18)"
        assert fold["border-radius"] == card["border-radius"] == "10px"


class TestTheDocuments:
    @pytest.mark.parametrize("path", CONFIGURATION_DOCS, ids=lambda p: p.name)
    def test_the_configuration_pages_say_that_the_panel_has_the_fold_too(
        self, path: Path
    ) -> None:
        text = path.read_text(encoding="utf-8")
        sentence = (
            "The settings panel of the VS Code extension has the same fold"
            if path.name == "configuration.md"
            else "VS Code 扩展的设置面板里有同样的折叠区"
        )
        assert text.count(sentence) == 1

    @pytest.mark.parametrize(
        ("path", "language", "label"),
        [
            (READMES[0], "en", "**More options**"),
            (READMES[1], "zh-CN", "**更多选项**"),
        ],
        ids=["en", "zh-CN"],
    )
    def test_the_readmes_name_the_fold_the_way_the_panel_does(
        self, path: Path, language: str, label: str
    ) -> None:
        text = path.read_text(encoding="utf-8")
        assert text.count(label) == 1
        shown = _lookup(
            _locale(PANEL_LOCALES, language), "settings.bark.optionsSummary"
        )
        assert f"**{shown}**" == label

    def test_the_changelog_names_the_panel(self) -> None:
        text = (REPO_ROOT / "CHANGELOG.md").read_text(encoding="utf-8")
        # The first section is [Unreleased]. The bullet moves into the section of
        # its release when the version ships. From then on it is history, and only
        # its existence is checked.
        sections = [" ".join(part.split()) for part in text.split("\n## [")[1:]]
        found = [FOLD_BULLET.search(section) for section in sections]
        newest = next((match for match in found if match), None)
        assert newest is not None, (
            "no section of the changelog has a bullet for the Bark fold of the panel"
        )
        if found[0]:
            shown = _lookup(
                _locale(PANEL_LOCALES, "en"), "settings.bark.optionsSummary"
            )
            assert newest.group(1) == shown, (
                "the unreleased bullet for the Bark fold of the panel does not use the "
                "name that the panel shows"
            )

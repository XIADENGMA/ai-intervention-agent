"""Header connection pill: visible text and colour match SSE state.

``#sse-status-indicator`` label text follows connected / reconnecting / offline.
Warning and error colours meet WCAG AA in both themes. Pill text stays on one line
at 390 px. Runtime: real ``_setSseStatus`` from ``multi_task.js`` in a Node ``vm``
with locales; colours from the ``main.css`` cascade on the real page.

After the cutover the Python product and the page scripts are gone. This file keeps the tests that read files that stay: the page template, the stylesheets, the locales, the guides and the VS Code panel.
"""

from __future__ import annotations

import json
import re
from pathlib import Path
from typing import Any

import pytest

from tests.test_effective_colours_reach_aa_r992 import (
    AA,
    THEMES,
    El,
    _backdrop,
    _colour,
    _contrast,
    _declared,
    _el,
    _env,
    _sheets,
)
from tests.test_white_on_orange_contrast_r979 import _over, _ratio

REPO_ROOT = Path(__file__).resolve().parent.parent
STATIC = REPO_ROOT / "src" / "ai_intervention_agent" / "static"
LOCALES = STATIC / "locales"
LANGUAGES = ("en", "zh-CN", "zh-TW")
SHOWN_STATES = ("reconnecting", "disconnected")
ALL_STATES = ("connected", *SHOWN_STATES)

# state -> (key of the words on the pill, key of the long description in the tooltip)
WORDS_KEY = {
    "connected": "label",
    "reconnecting": "reconnecting",
    "disconnected": "labelDisconnected",
}


def _locale(language: str) -> dict[str, Any]:
    return json.loads((LOCALES / f"{language}.json").read_text(encoding="utf-8"))


def _status_strings(language: str) -> dict[str, str]:
    return _locale(language)["page"]["sseStatus"]


class TestTheShortStringsExist:
    @pytest.mark.parametrize("language", LANGUAGES)
    @pytest.mark.parametrize("key", sorted(set(WORDS_KEY.values())))
    def test_each_language_has_the_short_string(self, language: str, key: str) -> None:
        text = _status_strings(language).get(key)
        assert isinstance(text, str) and text.strip(), (
            f"{language} lacks page.sseStatus.{key}"
        )

    @pytest.mark.parametrize("language", LANGUAGES)
    def test_the_short_strings_are_short_enough_for_a_pill(self, language: str) -> None:
        # The pill sits next to the title, the theme button and the settings button on a phone.
        limit = 14 if language == "en" else 8
        for key in WORDS_KEY.values():
            text = _status_strings(language)[key]
            assert len(text) <= limit, (
                f"{language} {key} is {len(text)} characters: {text!r}"
            )

    @pytest.mark.parametrize("language", LANGUAGES)
    def test_the_three_states_are_told_apart_by_their_words(
        self, language: str
    ) -> None:
        strings = _status_strings(language)
        shown = {strings[WORDS_KEY[state]] for state in ALL_STATES}
        assert len(shown) == 3


# --------------------------------------------------------------------------------------
# B. The colour of the pill reaches its dot and its words, and can be read


def _pill(part: str, state: str, theme: str) -> list[El]:
    """The chain of the real page: the part, the pill, then what the pill sits in."""
    return [
        _el(part),
        _el(
            "span#sse-status-indicator.sse-status-indicator",
            attrs={"data-sse-state": state},
        ),
        _el("div.header-actions"),
        _el("div.header"),
        _el("div.container"),
        _el("body"),
        _el("html", attrs={"data-theme": theme}),
    ]


WORDS = "span.sse-status-label"
DOT = "span.sse-status-dot"


def _colour_of(chain: list[El], theme: str) -> str:
    return _colour(_sheets(), chain, _env(theme)).lower()


class TestTheDotAndTheWordsTakeTheColourOfThePill:
    @pytest.mark.parametrize("theme", THEMES)
    @pytest.mark.parametrize("state", ALL_STATES)
    @pytest.mark.parametrize("part", [WORDS, DOT])
    def test_the_part_is_drawn_in_the_colour_of_the_pill(
        self, theme: str, state: str, part: str
    ) -> None:
        chain = _pill(part, state, theme)
        assert _colour_of(chain, theme) == _colour_of(chain[1:], theme)

    @pytest.mark.parametrize("theme", THEMES)
    @pytest.mark.parametrize("state", SHOWN_STATES)
    def test_that_colour_is_not_the_plain_text_colour(
        self, theme: str, state: str
    ) -> None:
        plain = _env(theme)["--text-primary"].lower()
        assert _colour_of(_pill(WORDS, state, theme), theme) != plain

    @pytest.mark.parametrize("theme", THEMES)
    def test_amber_and_red_are_told_apart(self, theme: str) -> None:
        amber = _colour_of(_pill(WORDS, "reconnecting", theme), theme)
        red = _colour_of(_pill(WORDS, "disconnected", theme), theme)
        assert amber != red


class TestTheWordsCanBeRead:
    @pytest.mark.parametrize("theme", THEMES)
    @pytest.mark.parametrize("state", SHOWN_STATES)
    def test_the_words_reach_aa_on_the_pill(self, theme: str, state: str) -> None:
        ratio = _contrast(_sheets(), _pill(WORDS, state, theme), theme)
        assert ratio >= AA, f"{state} words are {ratio:.2f}:1 on the {theme} pill"

    @pytest.mark.parametrize("theme", THEMES)
    @pytest.mark.parametrize("state", SHOWN_STATES)
    def test_the_dot_reaches_the_contrast_asked_of_a_graphic(
        self, theme: str, state: str
    ) -> None:
        # The dot is painted with its own colour (``background-color: currentColor``) on the pill,
        # so what it stands on is the backdrop of the pill, not its own paint.  A graphic needs 3:1.
        rules, env = _sheets(), _env(theme)
        chain = _pill(DOT, state, theme)
        backdrop = _backdrop(rules, chain[1:], env)
        ratio = _ratio(_over(_colour(rules, chain, env), backdrop), backdrop)
        assert ratio >= 3.0, f"{state} dot is {ratio:.2f}:1 on the {theme} pill"


# --------------------------------------------------------------------------------------
# C. The pill keeps its size and its words stay on one line


def _css() -> str:
    return re.sub(
        r"/\*.*?\*/",
        "",
        (STATIC / "css" / "main.css").read_text(encoding="utf-8"),
        flags=re.S,
    )


PHONE = "@media (max-width: 480px)"


def _phone_rules() -> list[tuple[str, dict[str, str]]]:
    """The rules inside every ``@media (max-width: 480px)`` block of the stylesheet."""
    css = _css()
    found: list[tuple[str, dict[str, str]]] = []
    at = css.find(PHONE)
    while at >= 0:
        start = css.index("{", at)
        depth, end = 0, start
        for end in range(start, len(css)):
            depth += css[end] == "{"
            depth -= css[end] == "}"
            if depth == 0:
                break
        inner = css[start + 1 : end]
        for match in re.finditer(r"([^{}]+)\{([^{}]*)\}", inner):
            selector = " ".join(match.group(1).split())
            decls = {
                name.strip(): value.strip()
                for name, _, value in (
                    part.partition(":")
                    for part in match.group(2).split(";")
                    if ":" in part
                )
            }
            found.append((selector, decls))
        at = css.find(PHONE, end)
    return found


def _phone(selector: str) -> dict[str, str]:
    merged: dict[str, str] = {}
    for found, decls in _phone_rules():
        if selector in [part.strip() for part in found.split(",")]:
            merged.update(decls)
    return merged


RECONNECTING_WORDS = (
    '.sse-status-indicator[data-sse-state="reconnecting"] .sse-status-label'
)


class TestOnAPhoneTheReconnectingPillIsJustItsDot:
    """The header of a phone has no room for words beside the title: a pill with
    "Reconnecting…" next to it made the title wrap onto a third line (header 64 -> 103 px at
    390 px).  Reconnecting lasts a few seconds, so there the pill keeps its pulsing dot and the
    words stay for the screen reader; the words of "Offline" are short and stay."""

    def test_the_words_of_the_reconnecting_pill_are_taken_out_of_the_flow(self) -> None:
        rule = _phone(RECONNECTING_WORDS)
        assert rule.get("position") == "absolute", rule

    def test_but_they_are_not_removed_for_the_screen_reader(self) -> None:
        rule = _phone(RECONNECTING_WORDS)
        assert rule, "no phone rule for the reconnecting words"
        assert rule.get("display") != "none"
        assert rule.get("visibility") != "hidden"
        assert "clip" in rule or "clip-path" in rule, rule

    def test_the_dot_alone_is_a_round_pill(self) -> None:
        rule = _phone('.sse-status-indicator[data-sse-state="reconnecting"]')
        assert rule.get("min-width") == "24px", rule
        assert rule.get("justify-content") == "center", rule

    def test_the_words_of_offline_stay_on_a_phone(self) -> None:
        for selector, decls in _phone_rules():
            if "disconnected" in selector and "sse-status-label" in selector:
                assert decls.get("position") != "absolute", (selector, decls)
                assert decls.get("display") != "none", (selector, decls)

    def test_the_pill_is_a_little_tighter_on_a_phone(self) -> None:
        rule = _phone(".sse-status-indicator")
        padding = rule.get("padding", "")
        assert padding.split()[-1:] in (["8px"], ["6px"], ["7px"]), padding


class TestThePillDoesNotBreak:
    @pytest.mark.parametrize("state", SHOWN_STATES)
    def test_the_words_stay_on_one_line(self, state: str) -> None:
        rules = _sheets()
        chain = _pill(WORDS, state, "light")
        held = [_declared(rules, chain, index, ("white-space",)) for index in (0, 1)]
        assert "nowrap" in held, f"white-space of the words and of the pill: {held}"

    @pytest.mark.parametrize("state", SHOWN_STATES)
    def test_the_pill_is_not_squeezed_by_its_neighbours(self, state: str) -> None:
        rules = _sheets()
        chain = _pill(WORDS, state, "light")
        shrink = _declared(rules, chain, 1, ("flex-shrink",))
        shorthand = (_declared(rules, chain, 1, ("flex",)) or "").split()
        assert shrink == "0" or shorthand == ["none"] or shorthand[:2] == ["0", "0"], (
            f"flex-shrink={shrink!r} flex={shorthand!r}"
        )
